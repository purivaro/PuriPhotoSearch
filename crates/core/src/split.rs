//! แยกใบหน้าที่ผิดออกจากบุคคล (Blueprint S17 ส่วน Split · DECISIONS ข้อ 57) และย้อนการแยก
//!
//! ผู้ใช้เลือกรูปในหน้าบุคคล → แอปหาใบหน้าของบุคคลนั้นในรูปที่เลือก (ทั้งที่ยืนยันแล้วและที่ AI จัดให้) → ผู้ใช้ตัดใบที่ไม่ได้ตั้งใจออก
//! แล้วเลือกปลายทาง: คนในรายชื่อ บุคคลใหม่ หรือ "ยังไม่ทราบชื่อ" (กลับไปรอในหน้าตรวจสอบใบหน้า)
//! ทุกปลายทางจำไว้ว่าใบหน้านั้นไม่ใช่บุคคลเดิม (`face_rejections`) ไม่อย่างนั้น AI จะจัดใบที่เพิ่งย้ายออกกลับคืนให้คนเดิมทันที
//!
//! ทั้งหมดอยู่ใน transaction เดียวและบันทึกเป็นรายการเดียวใน `operations` (`split_faces`) พร้อมข้อมูลที่ต้องใช้ย้อน
//! ย้อนได้ด้วย [`undo`] เมื่อยังไม่มีใครแก้ใบหน้าเหล่านั้นต่อ — ถ้ามีให้บอกว่าขัดกันและไม่เปลี่ยนอะไรเลย (ไม่ย้อนครึ่งชุด)
//! ไม่แตะไฟล์ต้นฉบับ ใบหน้าที่ไม่ได้เลือกอยู่กับบุคคลเดิมตามเดิม

use crate::catalog::PersonRef;
use crate::error::{AppError, Result};
use crate::import::{remember, replay};
use crate::{db, edit, faces, people, review, util, App};
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// ใบหน้าที่ย้ายได้ต่อครั้ง และรูปที่ส่งมาดูตัวอย่างได้ต่อครั้ง
const MAX_FACES: usize = 500;
const KIND: &str = "split_faces";
pub(crate) const UNDO_KIND: &str = "undo_operation";

/// ปลายทางของใบหน้าที่แยกออก
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Destination {
    /// คนที่มีอยู่ในรายชื่อ
    #[serde(rename_all = "camelCase")]
    Person { person_id: String },
    /// สร้างบุคคลใหม่จากชื่อนี้
    #[serde(rename_all = "camelCase")]
    NewPerson { name: String },
    /// ยังไม่ทราบชื่อ: ไม่มีคำยืนยัน ใบหน้ากลับไปรอในหน้าตรวจสอบใบหน้า
    Unnamed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitFace {
    pub face_id: String,
    pub photo_id: String,
    pub filename: String,
    pub event_title: String,
    /// ผู้ใช้ยืนยันใบหน้านี้ไว้แล้ว (false = AI จัดให้)
    pub confirmed: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitPreview {
    pub person: PersonRef,
    /// ใบหน้าของบุคคลนี้ในรูปที่เลือก เรียงตามชื่อไฟล์
    pub faces: Vec<SplitFace>,
    /// รูปที่เลือกแต่ไม่พบใบหน้าของบุคคลนี้แล้ว (เช่นเพิ่งถูกแก้จากที่อื่น)
    pub missing_photo_count: usize,
    /// รูปที่บุคคลปลายทางมีใบหน้าอื่นอยู่แล้ว (ยืนยันหรือ AI จัดให้): คนเดียวกันไม่น่าอยู่สองที่ในรูปเดียว จึงอาจไม่ใช่คนนี้
    pub destination_present_photo_ids: Vec<String>,
}

fn unique(ids: &[String], what: &str) -> Result<Vec<String>> {
    let mut ids: Vec<String> = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Err(AppError::invalid(format!("ยังไม่ได้เลือก{what}")));
    }
    if ids.len() > MAX_FACES {
        return Err(AppError::invalid(format!("เลือก{what}ได้ไม่เกิน {MAX_FACES} ต่อครั้ง")));
    }
    Ok(ids)
}

/// ใบหน้าของ `person_id` บนรูปปัจจุบันของ `photo_ids`: ที่ยืนยันแล้ว และที่ AI จัดให้ (ต้องเรียก `review::ensure_matches` ก่อน)
fn person_faces(conn: &Connection, person_id: &str, photo_ids: &[String]) -> Result<Vec<SplitFace>> {
    let mut out = vec![];
    for chunk in photo_ids.chunks(400) {
        // ?1 = บุคคล · รูปเริ่มที่ ?2 (ตั้งเลขเอง: `?` ที่อยู่ก่อน `?1` ในข้อความจะได้เลข 1 ไปก่อน)
        let marks = (0..chunk.len()).map(|i| format!("?{}", i + 2)).collect::<Vec<_>>().join(", ");
        let sql = format!(
            "SELECT f.id, p.id, l.filename, e.title, a.id IS NOT NULL
             FROM photos p
             JOIN faces f ON f.photo_revision_id = p.current_revision_id AND f.status = 'active'
             JOIN photo_locations l ON l.photo_id = p.id
             JOIN event_photos ep ON ep.photo_id = p.id JOIN events e ON e.id = ep.event_id
             LEFT JOIN face_assignments a ON a.face_id = f.id AND a.revoked_at IS NULL
             LEFT JOIN temp.ai_matches m ON m.face_id = f.id
             WHERE p.catalog_state = 'active' AND e.catalog_state = 'active' AND p.id IN ({marks})
               AND (a.person_id = ?1 OR (a.id IS NULL AND m.person_id = ?1))"
        );
        let args = std::iter::once(person_id).chain(chunk.iter().map(String::as_str));
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), |r| {
            Ok(SplitFace {
                face_id: r.get(0)?,
                photo_id: r.get(1)?,
                filename: r.get(2)?,
                event_title: r.get(3)?,
                confirmed: r.get(4)?,
            })
        })?;
        for row in rows {
            out.push(row?);
        }
    }
    out.sort_by(|a, b| a.filename.cmp(&b.filename).then_with(|| a.face_id.cmp(&b.face_id)));
    Ok(out)
}

/// ดูก่อนย้าย: ใบหน้าที่จะย้าย และรูปที่บุคคลปลายทางอยู่แล้ว (`destination_id` = คนในรายชื่อที่เลือก)
pub fn preview(app: &App, person_id: &str, photo_ids: &[String], destination_id: Option<&str>) -> Result<SplitPreview> {
    let photo_ids = unique(photo_ids, "รูป")?;
    review::ensure_matches(app)?;
    let conn = app.db();
    let person = people::summary(&conn, person_id)?.person;
    let faces = person_faces(&conn, person_id, &photo_ids)?;
    let found: Vec<String> =
        faces.iter().map(|f| f.photo_id.clone()).collect::<HashSet<_>>().into_iter().collect::<Vec<_>>();
    let destination_present_photo_ids = match destination_id {
        Some(dest) if dest != person_id && !found.is_empty() => {
            people::summary(&conn, dest)?;
            let mut ids: Vec<String> = person_faces(&conn, dest, &found)?
                .into_iter()
                .map(|f| f.photo_id)
                .collect::<HashSet<_>>()
                .into_iter()
                .collect();
            ids.sort_unstable();
            ids
        }
        _ => vec![],
    };
    Ok(SplitPreview {
        person,
        missing_photo_count: photo_ids.len() - found.len(),
        faces,
        destination_present_photo_ids,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitArgs {
    pub request_id: String,
    /// บุคคลที่ใบหน้าเหล่านี้ถูกจัดให้ผิด
    pub person_id: String,
    pub face_ids: Vec<String>,
    pub destination: Destination,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitResult {
    /// ใช้กับ `undo_operation`
    pub operation_id: String,
    pub moved: usize,
    pub photo_count: usize,
    /// บุคคลปลายทาง (ไม่มีเมื่อย้ายไป "ยังไม่ทราบชื่อ")
    pub destination: Option<PersonRef>,
    pub created_person: bool,
}

/// ผลที่เก็บไว้ตอบคำขอซ้ำ (บุคคลปลายทางอ่านใหม่ตอนตอบ)
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    operation_id: String,
    moved: usize,
    photo_count: usize,
    destination_id: Option<String>,
    created_person: bool,
}

impl Stored {
    fn result(self, conn: &Connection) -> Result<SplitResult> {
        let destination = match &self.destination_id {
            Some(id) => people::summary(conn, id).map(|s| Some(s.person)).or_else(|e| match e.code {
                // ถูกรวมหรือย้อนไปแล้วหลังคำขอเดิม
                "NOT_FOUND" => Ok(None),
                _ => Err(e),
            })?,
            None => None,
        };
        Ok(SplitResult {
            operation_id: self.operation_id,
            moved: self.moved,
            photo_count: self.photo_count,
            destination,
            created_person: self.created_person,
        })
    }
}

/// สิ่งที่ต้องรู้เพื่อย้อน เก็บเป็น `operations.summary`
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SplitRecord {
    person_id: String,
    destination_id: Option<String>,
    /// ชื่อตอนย้าย ให้ประวัติการแก้บอกชื่อได้เมื่อคนนั้นไม่อยู่ในรายชื่อแล้ว (รายการก่อนหน้านี้ไม่มี)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    person_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    destination_name: Option<String>,
    created_person: bool,
    face_ids: Vec<String>,
    /// ใบหน้าที่คำยืนยันของบุคคลเดิมถูกเพิกถอนในรายการนี้ (ที่เหลือเป็นใบที่ AI จัดให้)
    confirmed_face_ids: Vec<String>,
    /// คำปฏิเสธ (ใบหน้า, บุคคลเดิม) ที่รายการนี้เพิ่ม — ใบที่เคยปฏิเสธไว้ก่อนแล้วไม่นับ ย้อนแล้วยังปฏิเสธเหมือนเดิม
    new_rejections: Vec<String>,
    /// ภาพตัวแทนของบุคคลเดิม เมื่อเป็นใบหน้าที่ย้ายออก (ถูกล้างกลับไปเป็นค่าอัตโนมัติ)
    cleared_cover: Option<String>,
    /// คำปฏิเสธ (ใบหน้า, ปลายทาง) ที่มีอยู่ก่อนและถูกลบล้างเพราะรายการนี้ยืนยันใบหน้าเป็นปลายทาง — ย้อนแล้วใส่คืน
    #[serde(default)]
    restored_rejections: Vec<String>,
}

/// ย้ายใบหน้าที่เลือกออกจากบุคคลเดิมไปยังปลายทาง ในขั้นเดียว
pub fn split(app: &App, a: SplitArgs) -> Result<SplitResult> {
    {
        let conn = app.db();
        if let Some(prev) = replay::<Stored>(&conn, &a.request_id)? {
            return prev.result(&conn);
        }
    }
    let face_ids = unique(&a.face_ids, "ใบหน้า")?;
    let result = {
        let mut conn = app.db();
        let tx = conn.transaction()?;
        let from = people::summary(&tx, &a.person_id)?;
        let (destination_id, created_person) = match &a.destination {
            Destination::Person { person_id } if *person_id == a.person_id => {
                return Err(AppError::invalid(format!("เลือกบุคคลอื่นที่ไม่ใช่ {}", from.person.display_name)));
            }
            Destination::Person { person_id } => {
                people::summary(&tx, person_id)?;
                (Some(person_id.clone()), false)
            }
            Destination::NewPerson { name } => (Some(people::insert_person(&tx, name)?), true),
            Destination::Unnamed => (None, false),
        };
        let op = util::new_id();
        let now = util::now();
        // ภาพตัวแทนที่ผู้ใช้เลือกไว้ (คอลัมน์จริง ไม่ใช่ภาพที่ระบบเลือกให้อัตโนมัติ) — อ่านก่อนย้าย เพราะการย้ายล้างค่านี้เอง
        let cover: Option<String> =
            tx.query_row("SELECT cover_face_id FROM persons WHERE id = ?1", [&a.person_id], |r| r.get(0))?;
        let cleared_cover = cover.filter(|c| face_ids.contains(c));
        let mut confirmed_face_ids = vec![];
        let mut new_rejections = vec![];
        let mut restored_rejections = vec![];
        let mut photos: HashSet<String> = HashSet::new();
        for face_id in &face_ids {
            let row: Option<(String, Option<String>)> = tx
                .query_row(
                    "SELECT p.id, a.person_id FROM faces f
                     JOIN photos p ON p.current_revision_id = f.photo_revision_id AND p.catalog_state = 'active'
                     LEFT JOIN face_assignments a ON a.face_id = f.id AND a.revoked_at IS NULL
                     WHERE f.id = ?1 AND f.status = 'active'",
                    [face_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((photo_id, owner)) = row else {
                return Err(AppError::not_found("ใบหน้า").ids(vec![face_id.clone()]));
            };
            match owner.as_deref() {
                Some(owner) if owner == a.person_id => confirmed_face_ids.push(face_id.clone()),
                // ใบที่ AI จัดให้ไม่มีคำยืนยัน
                None => {}
                // มีคนยืนยันใบนี้เป็นคนอื่นไปแล้วหลังจากเปิดหน้าต่าง
                Some(_) => return Err(AppError::version_conflict().ids(vec![face_id.clone()])),
            }
            photos.insert(photo_id);
            match &destination_id {
                Some(dest) => {
                    // `assign_one` ลบคำปฏิเสธของคู่นี้เอง — ลบตรงนี้ก่อนเพื่อรู้ว่ามีอยู่จริงและย้อนได้
                    let had = tx.execute(
                        "DELETE FROM face_rejections WHERE face_id = ?1 AND person_id = ?2",
                        params![face_id, dest],
                    )?;
                    if had == 1 {
                        restored_rejections.push(face_id.clone());
                    }
                    faces::assign_one(&tx, face_id, dest, "user_split", &op)?;
                }
                None => {
                    tx.execute(
                        "UPDATE face_assignments SET revoked_at = ?2, revoked_operation_id = ?3
                         WHERE face_id = ?1 AND revoked_at IS NULL",
                        params![face_id, now, op],
                    )?;
                    tx.execute("UPDATE faces SET record_version = record_version + 1 WHERE id = ?1", [face_id])?;
                }
            }
            let added = tx.execute(
                "INSERT OR IGNORE INTO face_rejections(face_id, person_id, created_at) VALUES (?1, ?2, ?3)",
                params![face_id, a.person_id, now],
            )?;
            if added == 1 {
                new_rejections.push(face_id.clone());
            }
        }
        if cleared_cover.is_some() {
            tx.execute("UPDATE persons SET cover_face_id = NULL WHERE id = ?1", [&a.person_id])?;
        }
        let record = SplitRecord {
            person_name: faces::person_name(&tx, &a.person_id)?,
            destination_name: match &destination_id {
                Some(dest) => faces::person_name(&tx, dest)?,
                None => None,
            },
            person_id: a.person_id.clone(),
            destination_id: destination_id.clone(),
            created_person,
            face_ids: face_ids.clone(),
            confirmed_face_ids,
            new_rejections,
            cleared_cover,
            restored_rejections,
        };
        tx.execute(
            "INSERT INTO operations(id, kind, summary, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![op, KIND, serde_json::to_string(&record).map_err(AppError::internal)?, now],
        )?;
        db::bump_decision(&tx)?;
        db::bump_revision(&tx)?;
        let stored = Stored {
            operation_id: op,
            moved: face_ids.len(),
            photo_count: photos.len(),
            destination_id,
            created_person,
        };
        remember(&tx, &a.request_id, KIND, &stored)?;
        let result = stored.result(&tx)?;
        tx.commit()?;
        result
    };
    app.notify(&["people", "photos"]);
    Ok(result)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoResult {
    /// รายการที่ถูกย้อน
    pub operation_id: String,
    pub restored: usize,
    /// บุคคลใหม่ที่รายการนั้นสร้างถูกนำออกด้วย (ยังไม่มีอะไรอื่นผูกกับคนนั้น)
    pub removed_person: bool,
    /// คนที่กลับมาอยู่ในรายชื่อเมื่อย้อนการรวมบุคคล (0 สำหรับรายการชนิดอื่น)
    #[serde(default)]
    pub restored_people: usize,
    /// รูปของ “แต่งให้เลย” ที่คงไว้เพราะผู้ใช้แต่งต่อหลังจากนั้น (0 สำหรับรายการชนิดอื่น)
    #[serde(default)]
    pub kept: usize,
}

fn person_exists(conn: &Connection, id: &str) -> Result<bool> {
    Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM persons WHERE id = ?1)", [id], |r| r.get(0))?)
}

/// ย้อนรายการที่บันทึกไว้: การแยกใบหน้า (`split_faces`) · การรวมบุคคล (`merge_persons` — กติกาอยู่ที่ [`people::undo_merge`]) ·
/// การแก้ใบหน้า (`assign_faces` `unassign_faces` `ignore_faces` — [`faces::undo_edit`]) ·
/// แต่งให้เลย (`auto_edit` — [`crate::auto_edit::undo`] รูปที่แต่งต่อแล้วคงไว้)
///
/// ย้อนไม่ได้ตอบ `VERSION_CONFLICT` และไม่เปลี่ยนอะไร (ไม่ย้อนครึ่งชุด) · ย้อนซ้ำได้ผลเดิม
pub fn undo(app: &App, operation_id: &str) -> Result<UndoResult> {
    let (result, merge, edits) = {
        let mut conn = app.db();
        let tx = conn.transaction()?;
        let (kind, summary): (String, String) = tx
            .query_row("SELECT kind, summary FROM operations WHERE id = ?1", [operation_id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?
            .ok_or_else(|| AppError::not_found("รายการที่จะย้อน"))?;
        let merge = kind == people::MERGE_KIND;
        let face_edit = faces::undoable_kind(&kind);
        let auto_edit = kind == crate::auto_edit::KIND;
        if kind != KIND && !merge && !face_edit && !auto_edit {
            return Err(AppError::invalid("รายการนี้ย้อนจากที่นี่ไม่ได้"));
        }
        let done: Option<String> = tx
            .query_row(
                "SELECT summary FROM operations WHERE kind = ?1 AND json_extract(summary, '$.operationId') = ?2",
                params![UNDO_KIND, operation_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(done) = done {
            return serde_json::from_str(&done).map_err(AppError::internal);
        }
        let undo_op = util::new_id();
        let now = util::now();
        let mut edits = vec![];
        let result = if auto_edit {
            let kept;
            (edits, kept) = crate::auto_edit::undo(&tx, &summary)?;
            UndoResult {
                operation_id: operation_id.to_string(),
                restored: edits.len(),
                removed_person: false,
                restored_people: 0,
                kept,
            }
        } else if merge {
            UndoResult {
                operation_id: operation_id.to_string(),
                restored: 0,
                removed_person: false,
                restored_people: people::undo_merge(&tx, operation_id, &summary)?,
                kept: 0,
            }
        } else if face_edit {
            faces::undo_edit(&tx, &kind, operation_id, &summary, &undo_op, &now)?
        } else {
            undo_split(&tx, operation_id, &summary, &undo_op, &now)?
        };
        tx.execute(
            "INSERT INTO operations(id, kind, summary, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![undo_op, UNDO_KIND, serde_json::to_string(&result).map_err(AppError::internal)?, now],
        )?;
        if !auto_edit {
            db::bump_decision(&tx)?;
        }
        db::bump_revision(&tx)?;
        tx.commit()?;
        (result, merge, edits)
    };
    edit::forget_cached(app, &edits);
    if merge {
        // ใบหน้าตัวอย่างกลับไปหาเจ้าของเดิม: ผลจับคู่ต้องคิดใหม่
        app.worker.wake();
    }
    app.notify(&["people", "photos"]);
    Ok(result)
}

/// นำบุคคลที่รายการหนึ่งสร้างขึ้นออก เมื่อยังไม่ถูกใช้ทำอย่างอื่น (แก้ข้อมูล ใบหน้าอื่น ใบหน้าตัวอย่าง กลุ่ม หมุด) — ไม่ต้องค้างไว้ในรายชื่อ
/// เรียกหลังถอนคำยืนยันของรายการนั้นแล้ว · คืน true เมื่อนำออก
pub(crate) fn remove_untouched_person(tx: &Connection, person_id: &str, operation_id: &str) -> Result<bool> {
    let untouched: bool = tx.query_row(
        "SELECT pe.record_version = 1
           AND NOT EXISTS(SELECT 1 FROM face_assignments a WHERE a.person_id = pe.id AND a.operation_id IS NOT ?2)
           AND NOT EXISTS(SELECT 1 FROM person_reference_samples s WHERE s.person_id = pe.id)
           AND NOT EXISTS(SELECT 1 FROM person_groups g WHERE g.person_id = pe.id)
           AND NOT EXISTS(SELECT 1 FROM pinned_persons p WHERE p.person_id = pe.id)
         FROM persons pe WHERE pe.id = ?1",
        params![person_id, operation_id],
        |r| r.get(0),
    )?;
    if untouched {
        tx.execute("DELETE FROM face_assignments WHERE person_id = ?1", [person_id])?;
        tx.execute("DELETE FROM persons WHERE id = ?1", [person_id])?;
    }
    Ok(untouched)
}

/// ย้อนการแยกใบหน้า — ทั้งชุดหรือไม่ย้อนเลย: ถ้าใบหน้าใดถูกแก้ต่อหลังรายการนั้น (ยืนยันเป็นคนอื่น เอาชื่อออก ไม่ใช่ใบหน้า)
/// หรือบุคคลเดิม/ปลายทางถูกรวมหรือลบไปแล้ว ตอบ `VERSION_CONFLICT` พร้อมใบหน้าที่ขัดกัน
fn undo_split(tx: &Connection, operation_id: &str, summary: &str, undo_op: &str, now: &str) -> Result<UndoResult> {
    let record: SplitRecord = serde_json::from_str(summary).map_err(AppError::internal)?;
    let gone = |what: &str| AppError::new("VERSION_CONFLICT", format!("{what}ถูกรวมหรือนำออกไปแล้วหลังการย้ายนี้ จึงย้อนไม่ได้"));
    if !person_exists(tx, &record.person_id)? {
        return Err(gone("บุคคลเดิม"));
    }
    if let Some(dest) = &record.destination_id {
        if !person_exists(tx, dest)? {
            return Err(gone("บุคคลปลายทาง"));
        }
    }
    // ใบหน้าต้องยังอยู่ในสภาพที่รายการนี้ทิ้งไว้ทุกใบ
    let mut changed = vec![];
    for face_id in &record.face_ids {
        let active: Option<(String, String)> = tx
            .query_row(
                "SELECT a.operation_id, a.person_id FROM faces f
                 LEFT JOIN face_assignments a ON a.face_id = f.id AND a.revoked_at IS NULL
                 WHERE f.id = ?1 AND f.status = 'active'",
                [face_id],
                |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?)),
            )
            .optional()?
            .map(|(op, person)| (op.unwrap_or_default(), person.unwrap_or_default()));
        let intact = match (&active, &record.destination_id) {
            (None, _) => false,
            (Some((op, person)), Some(dest)) => op == operation_id && person == dest,
            (Some((op, _)), None) => op.is_empty(),
        };
        if !intact {
            changed.push(face_id.clone());
        }
    }
    if !changed.is_empty() {
        let n = changed.len();
        return Err(AppError::new(
            "VERSION_CONFLICT",
            format!("ใบหน้า {n} ใบถูกแก้ต่อหลังการย้ายนี้ จึงย้อนทั้งชุดไม่ได้ แก้ทีละรูปในตัวดูภาพแทน"),
        )
        .ids(changed));
    }

    // คำยืนยันเดิมที่จะคืนต้องยังเป็นของบุคคลเดิม: การย้อนการรวมบุคคลหลังการย้ายนี้พาแถวเหล่านั้นกลับไปหาคนที่ถูกแยกออก
    // (ย้อนต่อไปจะคืนใบหน้าให้ผิดคน และบอกผู้ใช้ผิดว่าคืนให้ใคร)
    let moved: i64 = tx.query_row(
        "SELECT COUNT(*) FROM face_assignments WHERE revoked_operation_id = ?1 AND person_id <> ?2",
        params![operation_id, record.person_id],
        |r| r.get(0),
    )?;
    if moved > 0 {
        return Err(AppError::new(
            "VERSION_CONFLICT",
            "ใบหน้าที่ย้ายออกกลับไปเป็นของคนอื่นแล้ว (มีการย้อนการรวมบุคคลหลังการย้ายนี้) จึงย้อนไม่ได้ แก้ทีละรูปในตัวดูภาพแทน",
        ));
    }

    // ถอนคำยืนยันที่รายการนี้สร้างก่อน แล้วคืนคำยืนยันเดิม (ใบหน้าหนึ่งมีคำยืนยันที่มีผลได้ใบเดียว)
    tx.execute(
        "UPDATE face_assignments SET revoked_at = ?2, revoked_operation_id = ?3
         WHERE operation_id = ?1 AND revoked_at IS NULL",
        params![operation_id, now, undo_op],
    )?;
    tx.execute(
        "UPDATE face_assignments SET revoked_at = NULL, revoked_operation_id = NULL WHERE revoked_operation_id = ?1",
        [operation_id],
    )?;
    for face_id in &record.new_rejections {
        tx.execute(
            "DELETE FROM face_rejections WHERE face_id = ?1 AND person_id = ?2",
            params![face_id, record.person_id],
        )?;
    }
    if let Some(dest) = &record.destination_id {
        for face_id in &record.restored_rejections {
            tx.execute(
                "INSERT OR IGNORE INTO face_rejections(face_id, person_id, created_at) VALUES (?1, ?2, ?3)",
                params![face_id, dest, now],
            )?;
        }
    }
    for face_id in &record.face_ids {
        tx.execute("UPDATE faces SET record_version = record_version + 1 WHERE id = ?1", [face_id])?;
        // ภาพตัวแทนของคนอื่นที่ถูกตั้งเป็นใบนี้หลังการย้าย ไม่ใช่ใบหน้าของเขาแล้ว
        tx.execute(
            "UPDATE persons SET cover_face_id = NULL WHERE cover_face_id = ?1 AND id <> ?2",
            params![face_id, record.person_id],
        )?;
    }
    if let Some(cover) = &record.cleared_cover {
        tx.execute(
            "UPDATE persons SET cover_face_id = ?2 WHERE id = ?1 AND cover_face_id IS NULL",
            params![record.person_id, cover],
        )?;
    }
    let removed_person = match (record.created_person, &record.destination_id) {
        (true, Some(dest)) => remove_untouched_person(tx, dest, operation_id)?,
        _ => false,
    };
    Ok(UndoResult {
        operation_id: operation_id.to_string(),
        restored: record.face_ids.len(),
        removed_person,
        restored_people: 0,
        kept: 0,
    })
}
