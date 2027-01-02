//! ใบหน้าและการยืนยันตัวตน (Blueprint หมวด 6.2, 10.5)
//! - คำยืนยันของผู้ใช้เป็นข้อมูลหลัก: หนึ่งใบหน้ามีบุคคลที่ยืนยันได้ไม่เกินหนึ่งคน
//! - เปลี่ยนคน = เพิกถอนของเดิมแล้วสร้างใหม่ใน transaction เดียว พร้อม operation ID
//! - "ไม่ใช่บุคคลนี้" ไม่ลบกรอบใบหน้า; "ไม่ใช่ใบหน้า" เป็นคำสั่งแยก

use crate::catalog::{PersonRef, PERSON_COVER_SQL};
use crate::error::{AppError, Result};
use crate::import::{remember, replay};
use crate::split::{self, UndoResult};
use crate::{db, people, util, App};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct BBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// ใบหน้าเห็นชัดพอจะบอกได้ว่าเป็นใคร (DECISIONS ข้อ 91) — ใช้กับ alias `f` ของ faces และ `r` ของ photo_revisions
///
/// ตัดสินจากสิ่งที่คลังเก็บอยู่แล้ว: คะแนนของตัวตรวจต่ำเมื่อหน้าเบลอ หันไปทางอื่น หรือถูกบัง · กรอบแคบ = หันข้างจนเกือบเห็นหลังหัว ·
/// หน้าใหญ่ (สูงตั้งแต่ 8% ของด้านยาว = คนที่เป็นตัวเอกของรูป) ใช้เกณฑ์ผ่อนกว่าและไม่ดูความแคบ · กรอบที่ผู้ใช้วาดเองไม่มีคะแนน = ชัดเสมอ
///
/// ใช้ตัดสินแค่ว่า "ต้องชวนให้ตั้งชื่อไหม" เท่านั้น ไม่เกี่ยวกับการจับคู่ของ AI: ใบที่ไม่ชัดแต่ AI จับคู่ได้ ยังเป็นรูปของคนนั้นเหมือนเดิม
pub(crate) const CLEAR_FACE: &str = "(f.score IS NULL OR CASE \
     WHEN f.bbox_h * r.height >= 0.08 * MAX(r.width, r.height) THEN f.score >= 0.65 \
     ELSE f.score >= 0.70 AND f.score + (f.bbox_w * r.width) / (f.bbox_h * r.height) >= 1.43 END)";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceBox {
    pub id: String,
    /// กรอบบนภาพที่แสดง (รูปที่แต่งแล้ว = บนภาพที่แต่ง)
    pub bbox: BBox,
    /// กรอบที่เก็บไว้บนภาพเดิม (หน้าแต่งภาพใช้คำนวณว่าใบหน้าไหนจะอยู่นอกกรอบตัด)
    pub source_bbox: BBox,
    pub origin: String,
    pub person: Option<PersonRef>,
    pub suggestion: Option<Suggestion>,
    /// เห็นชัดพอจะบอกได้ว่าเป็นใคร ([`CLEAR_FACE`]) — ใบที่ไม่ชัดและยังไม่มีชื่อ หน้าจอไม่ชวนให้ตั้งชื่อ
    pub clear: bool,
    pub record_version: i64,
    /// อยู่นอกกรอบที่ตัดไว้ (รูปที่แต่งแล้ว) — ไม่วาดบนภาพ แต่ใบหน้าและชื่อยังอยู่ครบ
    pub outside_crop: bool,
}

/// ข้อเสนอของ AI สำหรับใบหน้าที่ยังไม่มีคนที่ยืนยัน — ไม่ใช่คำยืนยัน
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub person: PersonRef,
    pub level: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceMutationResult {
    pub operation_id: String,
    /// รายการนี้เปลี่ยนอะไรจริงและย้อนได้ด้วย `undo_operation` (false = เช่นยืนยันเป็นคนเดิมซ้ำ หรือชนิดที่ยังย้อนไม่ได้)
    pub undoable: bool,
    pub faces: Vec<FaceBox>,
    pub created_person: Option<PersonRef>,
    pub data_revision: i64,
}

/// ใบหน้าที่ยังมีผลของ revision หนึ่ง พร้อมบุคคลที่ยืนยันแล้ว (ถ้ามี)
pub fn for_revision(conn: &Connection, revision_id: &str) -> Result<Vec<FaceBox>> {
    let sql = format!(
        "SELECT f.id, f.bbox_x, f.bbox_y, f.bbox_w, f.bbox_h, f.origin, f.record_version, pe.id, pe.display_name, {PERSON_COVER_SQL},
                {CLEAR_FACE}
         FROM faces f
         JOIN photo_revisions r ON r.id = f.photo_revision_id
         LEFT JOIN face_assignments a ON a.face_id = f.id AND a.revoked_at IS NULL
         LEFT JOIN persons pe ON pe.id = a.person_id
         WHERE f.photo_revision_id = ?1 AND f.status = 'active' ORDER BY f.bbox_x, f.id"
    );
    Ok(conn
        .prepare(&sql)?
        .query_map([revision_id], |r| {
            let person_id: Option<String> = r.get(7)?;
            let bbox = BBox { x: r.get(1)?, y: r.get(2)?, w: r.get(3)?, h: r.get(4)? };
            Ok(FaceBox {
                id: r.get(0)?,
                bbox,
                source_bbox: bbox,
                origin: r.get(5)?,
                suggestion: None,
                clear: r.get(10)?,
                record_version: r.get(6)?,
                outside_crop: false,
                person: match person_id {
                    Some(id) => Some(PersonRef::new(id, r.get(8)?, r.get(9)?)),
                    None => None,
                },
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// ใบหน้าของ revision พร้อมข้อเสนอ "อาจเป็น …" สำหรับใบที่ยังไม่มีชื่อ
pub fn for_revision_with_suggestions(app: &App, conn: &Connection, revision_id: &str) -> Result<Vec<FaceBox>> {
    let mut faces = for_revision(conn, revision_id)?;
    if faces.iter().any(|f| f.person.is_none()) {
        let suggestions = crate::review::suggestions_for_revision(app, conn, revision_id)?;
        for face in faces.iter_mut().filter(|f| f.person.is_none()) {
            if let Some((person_id, level)) = suggestions.get(&face.id) {
                face.suggestion = Some(Suggestion { person: crate::review::person_ref(conn, person_id)?, level });
            }
        }
    }
    // รูปที่แต่งแล้ว: กรอบเก็บบนภาพเดิม แปลงไปยังภาพที่แต่งเพื่อแสดง
    if let Some(g) = crate::edit::geometry_for_revision(conn, revision_id)? {
        for face in &mut faces {
            match g.map_box(face.bbox) {
                Some(b) => face.bbox = b,
                None => face.outside_crop = true,
            }
        }
    }
    Ok(faces)
}

/// ตรวจและหนีบกรอบให้อยู่ในภาพ: พิกัดเป็นสัดส่วน [0,1] บนภาพที่หมุนตาม EXIF แล้ว
fn clean_bbox(b: BBox) -> Result<BBox> {
    if ![b.x, b.y, b.w, b.h].iter().all(|v| v.is_finite()) {
        return Err(AppError::invalid("กรอบใบหน้าไม่ถูกต้อง"));
    }
    // หนีบเฉพาะส่วนที่ล้นขอบ ค่าที่อยู่ในภาพอยู่แล้วเก็บตามที่ผู้ใช้วาดทุกหลัก
    let x = b.x.clamp(0.0, 1.0);
    let y = b.y.clamp(0.0, 1.0);
    let w = (b.w - (x - b.x)).min(1.0 - x);
    let h = (b.h - (y - b.y)).min(1.0 - y);
    if w < 0.005 || h < 0.005 {
        return Err(AppError::invalid("กรอบใบหน้าเล็กเกินไป ลากกรอบให้ครอบใบหน้าอีกครั้ง"));
    }
    Ok(BBox { x, y, w, h })
}

pub(crate) const ASSIGN_KIND: &str = "assign_faces";
pub(crate) const UNASSIGN_KIND: &str = "unassign_faces";
pub(crate) const IGNORE_KIND: &str = "ignore_faces";

/// ชนิดที่ย้อนได้ด้วย [`undo_edit`]
pub(crate) fn undoable_kind(kind: &str) -> bool {
    matches!(kind, ASSIGN_KIND | UNASSIGN_KIND | IGNORE_KIND)
}

/// สิ่งที่ต้องใช้ย้อนการแก้ใบหน้าหนึ่งรายการ เก็บใน `operations.summary` ช่อง `undo` (DECISIONS ข้อ 60)
/// รายการที่บันทึกก่อนมีช่องนี้ย้อนไม่ได้
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FaceUndo {
    /// ใบหน้าที่รายการนี้เปลี่ยนจริง (ไม่รวมใบที่เป็นของคนนั้นอยู่แล้ว หรือใบที่ไม่มีชื่อให้เอาออก)
    faces: Vec<String>,
    /// ใบหน้าที่คำแจ้ง "ไม่ใช่คนนี้" ของคนที่ยืนยันถูกลบล้าง
    #[serde(default)]
    rejections: Vec<String>,
    /// ภาพตัวแทนที่ถูกล้าง: (บุคคล, ใบหน้า)
    #[serde(default)]
    covers: Vec<(String, String)>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FaceRecord {
    #[serde(default)]
    person_id: Option<String>,
    #[serde(default)]
    created_person: bool,
    #[serde(default)]
    undo: Option<FaceUndo>,
}

/// ชื่อของบุคคลตอนทำรายการ — จดไว้ใน `summary` (`personName`) ให้ประวัติการแก้ยังบอกชื่อได้เมื่อคนนั้นไม่อยู่ในรายชื่อแล้ว
/// (ถูกรวมเข้าคนอื่น หรือเป็นคนใหม่ที่ถูกนำออกเมื่อเลิกทำ) · "ลืมข้อมูลบุคคล" ในอนาคตต้องล้างช่องนี้ด้วย (DECISIONS ข้อ 58)
pub(crate) fn person_name(conn: &Connection, person_id: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT display_name FROM persons WHERE id = ?1", [person_id], |r| r.get(0)).optional()?)
}

fn record_operation(conn: &Connection, id: &str, kind: &str, summary: serde_json::Value) -> Result<()> {
    conn.execute(
        "INSERT INTO operations(id, kind, summary, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![id, kind, summary.to_string(), util::now()],
    )?;
    Ok(())
}

/// เลือกบุคคลปลายทาง: คนเดิมตาม ID หรือสร้างคนใหม่จากชื่อ (อย่างใดอย่างหนึ่ง)
fn resolve_person(
    conn: &Connection,
    person_id: Option<&str>,
    new_name: Option<&str>,
) -> Result<(String, Option<PersonRef>)> {
    match (person_id, new_name) {
        (Some(id), None) => {
            if !conn.query_row("SELECT EXISTS(SELECT 1 FROM persons WHERE id = ?1)", [id], |r| r.get::<_, bool>(0))? {
                return Err(AppError::not_found("บุคคล"));
            }
            Ok((id.to_string(), None))
        }
        (None, Some(name)) => {
            let id = people::insert_person(conn, name)?;
            let created = PersonRef::new(id.clone(), people::clean_name(name)?, None);
            Ok((id, Some(created)))
        }
        _ => Err(AppError::invalid("เลือกบุคคลเดิม หรือพิมพ์ชื่อเพื่อสร้างบุคคลใหม่ อย่างใดอย่างหนึ่ง")),
    }
}

/// สิ่งที่ [`assign_one`] เปลี่ยน — ผู้เรียกที่ย้อนได้จดไว้
#[derive(Debug, Default)]
pub(crate) struct Assigned {
    /// สร้างคำยืนยันใหม่ (false = ใบหน้านี้เป็นของคนนั้นอยู่แล้ว)
    pub changed: bool,
    /// ลบคำแจ้ง "ไม่ใช่คนนี้" ของคู่นี้
    pub removed_rejection: bool,
    /// บุคคลอื่นที่ใช้ใบหน้านี้เป็นภาพตัวแทน ถูกล้างเป็นค่าอัตโนมัติ
    pub cleared_covers: Vec<String>,
}

/// ผูกใบหน้ากับบุคคล; ถ้ามีคำยืนยันเดิมของคนอื่นให้เพิกถอนก่อน (ทำภายใน transaction ของผู้เรียก)
pub(crate) fn assign_one(
    conn: &Connection,
    face_id: &str,
    person_id: &str,
    origin: &str,
    operation_id: &str,
) -> Result<Assigned> {
    let current: Option<(String, String)> = conn
        .query_row(
            "SELECT id, person_id FROM face_assignments WHERE face_id = ?1 AND revoked_at IS NULL",
            [face_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let now = util::now();
    // "ใช่คนนี้" ลบล้าง "ไม่ใช่คนนี้" ที่เคยแจ้งไว้กับคู่เดียวกัน: ใบหน้าเดียวไม่เป็นทั้งที่ยืนยันแล้วและที่แจ้งว่าไม่ใช่ของคนเดียวกัน
    let removed_rejection = conn
        .execute("DELETE FROM face_rejections WHERE face_id = ?1 AND person_id = ?2", params![face_id, person_id])?
        > 0;
    match current {
        Some((_, existing)) if existing == person_id => {
            return Ok(Assigned { removed_rejection, ..Assigned::default() })
        }
        Some((assignment_id, _)) => {
            conn.execute(
                "UPDATE face_assignments SET revoked_at = ?2, revoked_operation_id = ?3 WHERE id = ?1",
                params![assignment_id, now, operation_id],
            )?;
        }
        None => {}
    }
    conn.execute(
        "INSERT INTO face_assignments(id, face_id, person_id, decision_origin, operation_id, confirmed_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![util::new_id(), face_id, person_id, origin, operation_id, now],
    )?;
    conn.execute("UPDATE faces SET record_version = record_version + 1 WHERE id = ?1", [face_id])?;
    // ภาพตัวแทนเดิมที่ไม่ใช่ของคนนั้นแล้วให้กลับไปใช้ค่าอัตโนมัติ
    let cleared_covers = conn
        .prepare("SELECT id FROM persons WHERE cover_face_id = ?1 AND id <> ?2")?
        .query_map(params![face_id, person_id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    conn.execute(
        "UPDATE persons SET cover_face_id = NULL WHERE cover_face_id = ?1 AND id <> ?2",
        params![face_id, person_id],
    )?;
    Ok(Assigned { changed: true, removed_rejection, cleared_covers })
}

fn result_for(
    app: &App,
    conn: &Connection,
    operation_id: String,
    revision_ids: &[String],
    created: Option<PersonRef>,
) -> Result<FaceMutationResult> {
    let mut faces = vec![];
    for rev in revision_ids {
        faces.extend(for_revision_with_suggestions(app, conn, rev)?);
    }
    // อ่านจากรายการที่บันทึก: คำสั่งที่ถูกส่งซ้ำ (request เดิม) ได้คำตอบเดียวกัน
    let undoable: bool = conn
        .query_row(
            "SELECT COALESCE(json_array_length(summary, '$.undo.faces'), 0) > 0 FROM operations WHERE id = ?1",
            [&operation_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(false);
    Ok(FaceMutationResult {
        operation_id,
        undoable,
        faces,
        created_person: created,
        data_revision: db::data_revision(conn)?,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateManualArgs {
    pub request_id: String,
    pub photo_id: String,
    pub bbox: BBox,
    pub person_id: Option<String>,
    pub new_person_name: Option<String>,
}

/// "ระบุใบหน้าเอง": วาดกรอบบนภาพแล้วตั้งชื่อ — บันทึกเป็น origin = manual และยืนยันทันที
pub fn create_manual(app: &App, a: CreateManualArgs) -> Result<FaceMutationResult> {
    let result = {
        let mut conn = app.db();
        if let Some((op, rev)) = replay::<(String, String)>(&conn, &a.request_id)? {
            return result_for(app, &conn, op, &[rev], None);
        }
        let bbox = clean_bbox(a.bbox)?;
        let tx = conn.transaction()?;
        let revision_id: String = tx
            .query_row(
                &format!(
                    "SELECT p.current_revision_id FROM photos p WHERE p.id = ?1 AND {}",
                    crate::catalog::PHOTO_IN_LIBRARY
                ),
                [&a.photo_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| AppError::not_found("รูป"))?;
        // วาดบนภาพที่แต่ง: เก็บเป็นพิกัดบนภาพเดิม
        let bbox = match crate::edit::geometry_for_revision(&tx, &revision_id)? {
            Some(g) => clean_bbox(g.unmap_box(bbox))?,
            None => bbox,
        };
        let (person_id, created) = resolve_person(&tx, a.person_id.as_deref(), a.new_person_name.as_deref())?;
        // ทับใบที่ตัวตรวจพบไว้แล้วและยังไม่มีชื่อ (เช่นใบที่ไม่ชัด หน้าจอจึงไม่ได้แสดงกรอบ): ตั้งชื่อใบนั้น ไม่สร้างกรอบซ้อน
        let detected = for_revision(&tx, &revision_id)?
            .into_iter()
            .filter(|f| f.person.is_none())
            .map(|f| (crate::ai::iou(&f.source_bbox, &bbox), f.id))
            .filter(|(overlap, _)| *overlap >= crate::ai::SAME_FACE_IOU)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id);
        let drawn = detected.is_none();
        let face_id = detected.unwrap_or_else(util::new_id);
        let op = util::new_id();
        record_operation(
            &tx,
            &op,
            "create_manual_face",
            serde_json::json!({ "faceId": face_id, "photoId": a.photo_id, "personId": person_id, "personName": person_name(&tx, &person_id)?, "createdPerson": created.is_some() }),
        )?;
        if drawn {
            tx.execute(
                "INSERT INTO faces(id, photo_revision_id, origin, bbox_x, bbox_y, bbox_w, bbox_h, created_at)
                 VALUES (?1, ?2, 'manual', ?3, ?4, ?5, ?6, ?7)",
                params![face_id, revision_id, bbox.x, bbox.y, bbox.w, bbox.h, util::now()],
            )?;
        }
        assign_one(&tx, &face_id, &person_id, "user_manual", &op)?;
        remember(&tx, &a.request_id, "create_manual_face", &(op.clone(), revision_id.clone()))?;
        db::bump_decision(&tx)?;
        db::bump_revision(&tx)?;
        tx.commit()?;
        result_for(app, &conn, op, &[revision_id], created)?
    };
    app.notify(&["people", "photos"]);
    Ok(result)
}

fn revisions_of(conn: &Connection, face_ids: &[String]) -> Result<Vec<String>> {
    if face_ids.is_empty() {
        return Err(AppError::invalid("ยังไม่ได้เลือกใบหน้า"));
    }
    if face_ids.len() > 500 {
        return Err(AppError::invalid("เลือกใบหน้าได้ไม่เกิน 500 ใบต่อครั้ง"));
    }
    let mut revs: Vec<String> = vec![];
    for id in face_ids {
        let rev: String = conn
            .query_row("SELECT photo_revision_id FROM faces WHERE id = ?1 AND status = 'active'", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| AppError::not_found("ใบหน้า").ids(vec![id.clone()]))?;
        if !revs.contains(&rev) {
            revs.push(rev);
        }
    }
    Ok(revs)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignArgs {
    pub request_id: String,
    pub face_ids: Vec<String>,
    pub person_id: Option<String>,
    pub new_person_name: Option<String>,
}

/// ยืนยันเฉพาะใบหน้าที่ส่งมาในคำสั่งนี้เท่านั้น
pub fn assign(app: &App, a: AssignArgs) -> Result<FaceMutationResult> {
    let result = {
        let mut conn = app.db();
        if let Some((op, revs)) = replay::<(String, Vec<String>)>(&conn, &a.request_id)? {
            return result_for(app, &conn, op, &revs, None);
        }
        let tx = conn.transaction()?;
        let revs = revisions_of(&tx, &a.face_ids)?;
        let (person_id, created) = resolve_person(&tx, a.person_id.as_deref(), a.new_person_name.as_deref())?;
        let op = util::new_id();
        let mut undo = FaceUndo::default();
        for face_id in &a.face_ids {
            let done = assign_one(&tx, face_id, &person_id, "user_confirmed", &op)?;
            if done.changed {
                undo.faces.push(face_id.clone());
            }
            // ใบที่เป็นของคนนั้นอยู่แล้วไม่ถูกย้อน: คำแจ้งของใบนั้นจึงไม่ใส่คืน (ใบเดียวไม่เป็นทั้งที่ยืนยันแล้วและที่แจ้งว่าไม่ใช่)
            if done.changed && done.removed_rejection {
                undo.rejections.push(face_id.clone());
            }
            undo.covers.extend(done.cleared_covers.into_iter().map(|person| (person, face_id.clone())));
        }
        record_operation(
            &tx,
            &op,
            ASSIGN_KIND,
            serde_json::json!({ "faceIds": a.face_ids, "personId": person_id, "personName": person_name(&tx, &person_id)?, "createdPerson": created.is_some(), "undo": undo }),
        )?;
        remember(&tx, &a.request_id, ASSIGN_KIND, &(op.clone(), revs.clone()))?;
        db::bump_decision(&tx)?;
        db::bump_revision(&tx)?;
        tx.commit()?;
        result_for(app, &conn, op, &revs, created)?
    };
    app.notify(&["people", "photos"]);
    Ok(result)
}

fn revoke(app: &App, face_ids: &[String], kind: &str, ignore: bool) -> Result<FaceMutationResult> {
    let result = {
        let mut conn = app.db();
        let tx = conn.transaction()?;
        let revs = revisions_of(&tx, face_ids)?;
        let op = util::new_id();
        let mut undo = FaceUndo::default();
        let now = util::now();
        for face_id in face_ids {
            let named = tx.execute(
                "UPDATE face_assignments SET revoked_at = ?2, revoked_operation_id = ?3 WHERE face_id = ?1 AND revoked_at IS NULL",
                params![face_id, now, op],
            )? > 0;
            // "ไม่ใช่ใบหน้า" เปลี่ยนทุกใบ (สถานะ) · "เอาชื่อออก" เปลี่ยนเฉพาะใบที่มีชื่อ
            if (ignore || named) && !undo.faces.contains(face_id) {
                undo.faces.push(face_id.clone());
            }
            let covers = tx
                .prepare("SELECT id FROM persons WHERE cover_face_id = ?1")?
                .query_map([face_id], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            undo.covers.extend(covers.into_iter().map(|person| (person, face_id.clone())));
            tx.execute("UPDATE persons SET cover_face_id = NULL WHERE cover_face_id = ?1", [face_id])?;
            let status = if ignore { "ignored" } else { "active" };
            tx.execute(
                "UPDATE faces SET status = ?2, record_version = record_version + 1 WHERE id = ?1",
                params![face_id, status],
            )?;
        }
        record_operation(&tx, &op, kind, serde_json::json!({ "faceIds": face_ids, "undo": undo }))?;
        db::bump_decision(&tx)?;
        db::bump_revision(&tx)?;
        tx.commit()?;
        result_for(app, &conn, op, &revs, None)?
    };
    app.notify(&["people", "photos"]);
    Ok(result)
}

/// "ไม่ใช่บุคคลนี้": เพิกถอนชื่อของใบหน้านั้น ไม่กระทบคนอื่นในภาพเดียวกัน และกรอบยังอยู่
pub fn unassign(app: &App, face_ids: &[String]) -> Result<FaceMutationResult> {
    revoke(app, face_ids, UNASSIGN_KIND, false)
}

/// เอากรอบออก (ไม่ใช่ใบหน้า หรือคนที่ผู้ใช้ไม่ได้สนใจ): เก็บการตัดสินไว้ (status = ignored) แทนการลบแถว
pub fn ignore(app: &App, face_ids: &[String]) -> Result<FaceMutationResult> {
    revoke(app, face_ids, IGNORE_KIND, true)
}

/// ย้อนการแก้ใบหน้าหนึ่งรายการ (`assign_faces` `unassign_faces` `ignore_faces`) — ทั้งชุดหรือไม่ย้อนเลย เหมือนการย้ายใบหน้า (ข้อ 57)
///
/// ใบหน้าทุกใบที่รายการนั้นเปลี่ยนต้องยังอยู่ในสภาพที่รายการทิ้งไว้ ไม่อย่างนั้นตอบ `VERSION_CONFLICT` พร้อมใบที่ขัด และไม่เปลี่ยนอะไร
/// คำยืนยันก่อนหน้ากลับมาด้วยแถวเดิม (ที่มา วันที่ยืนยันเดิม) · ผู้เรียกเปิด transaction บันทึกรายการย้อน และแจ้งหน้าจอ ([`split::undo`])
pub(crate) fn undo_edit(
    tx: &Connection,
    kind: &str,
    operation_id: &str,
    summary: &str,
    undo_op: &str,
    now: &str,
) -> Result<UndoResult> {
    let record: FaceRecord = serde_json::from_str(summary).map_err(AppError::internal)?;
    let Some(undo) = record.undo else {
        return Err(AppError::invalid("รายการนี้ทำก่อนที่แอปจะเก็บข้อมูลสำหรับย้อน จึงย้อนไม่ได้ แก้ที่รูปในตัวดูภาพแทน"));
    };
    if undo.faces.is_empty() {
        return Err(AppError::invalid("รายการนี้ไม่ได้เปลี่ยนใบหน้าใด จึงไม่มีอะไรให้ย้อน"));
    }
    let person = record.person_id.as_deref().filter(|_| kind == ASSIGN_KIND);
    if let Some(person) = person {
        // คนที่ยืนยันถูกรวมเข้าคนอื่นไปแล้ว: คำแจ้งและคนใหม่ที่รายการนี้สร้างอ้างถึงคนที่ไม่มี — ย้อนการรวมก่อน แล้วรายการนี้ย้อนได้อีก
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM persons WHERE id = ?1)", [person], |r| r.get::<_, bool>(0))? {
            return Err(AppError::new(
                "VERSION_CONFLICT",
                "บุคคลในรายการนี้ถูกรวมเข้ากับคนอื่นหรือนำออกไปแล้ว จึงย้อนไม่ได้ ถ้าถูกรวม ย้อนการรวมก่อน",
            ));
        }
    }
    let mut changed = vec![];
    for face_id in &undo.faces {
        let state: Option<(String, Option<String>)> = tx
            .query_row(
                "SELECT f.status, a.operation_id FROM faces f
                 LEFT JOIN face_assignments a ON a.face_id = f.id AND a.revoked_at IS NULL
                 WHERE f.id = ?1",
                [face_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let intact = match (kind, state) {
            (ASSIGN_KIND, Some((status, Some(op)))) => status == "active" && op == operation_id,
            (UNASSIGN_KIND, Some((status, None))) => status == "active",
            (IGNORE_KIND, Some((status, None))) => status == "ignored",
            _ => false,
        };
        if !intact {
            changed.push(face_id.clone());
        }
    }
    // คำยืนยันที่จะคืนต้องไม่ขัดกับ "ไม่ใช่คนนี้" ที่แจ้งหลังรายการนี้ (ใบหน้าเดียวไม่เป็นทั้งสองอย่างของคนเดียวกัน — ข้อ 57)
    let rejected = tx
        .prepare(
            "SELECT a.face_id FROM face_assignments a
             JOIN face_rejections x ON x.face_id = a.face_id AND x.person_id = a.person_id
             WHERE a.revoked_operation_id = ?1",
        )?
        .query_map([operation_id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    for face_id in rejected {
        if !changed.contains(&face_id) {
            changed.push(face_id);
        }
    }
    if !changed.is_empty() {
        let n = changed.len();
        return Err(AppError::new(
            "VERSION_CONFLICT",
            format!("ใบหน้า {n} ใบถูกแก้ต่อหลังรายการนี้ จึงย้อนทั้งชุดไม่ได้ แก้ที่รูปในตัวดูภาพแทน"),
        )
        .ids(changed));
    }

    // ถอนคำยืนยันที่รายการนี้สร้างก่อน แล้วคืนคำยืนยันเดิม (ใบหน้าหนึ่งมีคำยืนยันที่มีผลได้ใบเดียว)
    tx.execute(
        "UPDATE face_assignments SET revoked_at = ?2, revoked_operation_id = ?3
         WHERE operation_id = ?1 AND revoked_at IS NULL",
        params![operation_id, now, undo_op],
    )?;
    if kind == IGNORE_KIND {
        for face_id in &undo.faces {
            tx.execute("UPDATE faces SET status = 'active' WHERE id = ?1 AND status = 'ignored'", [face_id])?;
        }
    }
    tx.execute(
        "UPDATE face_assignments SET revoked_at = NULL, revoked_operation_id = NULL WHERE revoked_operation_id = ?1",
        [operation_id],
    )?;
    if let Some(person) = person {
        // ไม่ใส่คำแจ้งคืนให้ใบที่ยังเป็นของคนนั้น: เจ้าของเดิมถูกรวมเข้าคนนั้นหลังรายการนี้ คำยืนยันเดิมที่คืนมาจึงเป็นของเขา
        for face_id in &undo.rejections {
            tx.execute(
                "INSERT OR IGNORE INTO face_rejections(face_id, person_id, created_at) SELECT ?1, ?2, ?3
                 WHERE NOT EXISTS(SELECT 1 FROM face_assignments a
                                  WHERE a.face_id = ?1 AND a.person_id = ?2 AND a.revoked_at IS NULL)",
                params![face_id, person, now],
            )?;
        }
    }
    for face_id in &undo.faces {
        tx.execute("UPDATE faces SET record_version = record_version + 1 WHERE id = ?1", [face_id])?;
        // ภาพตัวแทนที่ตั้งเป็นใบนี้หลังรายการนั้น ของคนที่ไม่ได้เป็นเจ้าของใบหน้านี้แล้ว
        tx.execute(
            "UPDATE persons SET cover_face_id = NULL WHERE cover_face_id = ?1
               AND NOT EXISTS(SELECT 1 FROM face_assignments a
                              WHERE a.face_id = ?1 AND a.person_id = persons.id AND a.revoked_at IS NULL)",
            [face_id],
        )?;
    }
    // ภาพตัวแทนที่ถูกล้าง กลับมาเมื่อใบหน้านั้นเป็นของคนนั้นอีกครั้งและเขายังไม่ได้เลือกภาพอื่น
    for (owner, face_id) in &undo.covers {
        tx.execute(
            "UPDATE persons SET cover_face_id = ?2 WHERE id = ?1 AND cover_face_id IS NULL
               AND EXISTS(SELECT 1 FROM face_assignments a
                          WHERE a.face_id = ?2 AND a.person_id = ?1 AND a.revoked_at IS NULL)",
            params![owner, face_id],
        )?;
    }
    let removed_person = match person {
        Some(person) if record.created_person => split::remove_untouched_person(tx, person, operation_id)?,
        _ => false,
    };
    Ok(UndoResult {
        operation_id: operation_id.to_string(),
        restored: undo.faces.len(),
        removed_person,
        restored_people: 0,
        kept: 0,
    })
}
