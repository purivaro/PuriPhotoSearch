//! ชื่อคนตามไปกับรูปที่ส่งออก (DECISIONS ข้อ 104): สำเนาที่แอปสร้างจากรูปในคลัง เมื่อเข้ามาเป็นรูปของกิจกรรม
//! ได้ชื่อที่ผู้ใช้ยืนยันไว้กับรูปต้นทาง โดยแปลงตำแหน่งใบหน้าตามการหมุน/ตัดที่ใช้ตอนส่งออก
//!
//! ทำครั้งเดียวต่อสำเนา (จดใน `photo_origins`) หลังเตรียมข้อมูลรูปเสร็จ: แก้ชื่อหรือเอากรอบออกทีหลังจึงไม่ถูกใส่กลับ
//! และใบหน้าของสำเนาที่ผู้ใช้ตัดสินไว้แล้วไม่ถูกแตะ

use crate::ai::pair_boxes;
use crate::edit::{self, EditSettings, Geometry};
use crate::error::Result;
use crate::faces::{self, BBox};
use crate::{db, util};
use rusqlite::{params, Connection};
use serde_json::json;
use std::collections::HashMap;

/// ชนิดของรายการในประวัติ และ `decision_origin` ของชื่อที่ตามมา
pub(crate) const KIND: &str = "carry_names";
const ORIGIN: &str = "carried";
/// สัดส่วนภาพของสำเนาต่างจากที่ควรได้เกินนี้ = ไม่ใช่ภาพที่แอปส่งออก ตำแหน่งใบหน้าเชื่อไม่ได้
const SAME_ASPECT: f64 = 0.02;

struct Copied {
    photo_id: String,
    revision_id: String,
    size: (u32, u32),
    analyzed: bool,
    source_photo: String,
    source_revision: String,
    source_size: (u32, u32),
    edit: Option<String>,
    at: String,
}

struct SourceFace {
    id: String,
    origin: String,
    score: Option<f64>,
    bbox: BBox,
    ignored: bool,
    person_id: Option<String>,
    not_these: Vec<String>,
}

struct TargetFace {
    id: String,
    bbox: BBox,
    /// ผู้ใช้เคยตัดสินใบหน้านี้แล้ว (ใส่ชื่อ เอาชื่อออก แจ้งว่าไม่ใช่ หรือเอากรอบออก)
    decided: bool,
}

/// พาชื่อไปกับสำเนาของกิจกรรมนี้ที่ยังไม่เคยทำ — คืนจำนวนใบหน้าที่ได้ชื่อ · เรียกซ้ำได้
pub(crate) fn reconcile(conn: &Connection, event_id: &str) -> Result<usize> {
    let copies = new_copies(conn, event_id)?;
    if copies.is_empty() {
        return Ok(0);
    }
    let tx = conn.unchecked_transaction()?;
    let operation_id = util::new_id();
    let mut named = vec![];
    let mut changed = false;
    for copy in &copies {
        changed |= carry(&tx, copy, &operation_id, &mut named)?;
        tx.execute(
            "INSERT INTO photo_origins(photo_id, source_photo_id, source_revision_id, edit, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![copy.photo_id, copy.source_photo, copy.source_revision, copy.edit, copy.at],
        )?;
    }
    if !named.is_empty() {
        let title: String = tx.query_row("SELECT title FROM events WHERE id = ?1", [event_id], |r| r.get(0))?;
        tx.execute(
            "INSERT INTO operations(id, kind, summary, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![operation_id, KIND, json!({ "faceIds": named, "eventTitle": title }).to_string(), util::now()],
        )?;
    }
    if changed {
        db::bump_decision(&tx)?;
    }
    db::bump_revision(&tx)?;
    tx.commit()?;
    Ok(named.len())
}

/// รูปของกิจกรรมที่เป็นไฟล์ที่แอปส่งออก และยังไม่เคยพาชื่อมา: ขนาดไฟล์ตรงกับประวัติส่งออก และอยู่ตำแหน่งเดิม
/// หรือผู้ใช้ย้ายไปโฟลเดอร์อื่นเอง (ชื่อไฟล์กับเวลาถ่ายยังตรง)
fn new_copies(conn: &Connection, event_id: &str) -> Result<Vec<Copied>> {
    let mut stmt = conn.prepare(
        "SELECT p.id, r.id, r.width, r.height, r.face_status = 'done', i.photo_id, i.revision_id, sr.width, sr.height, i.edit, x.created_at
         FROM event_photos ep
         JOIN photos p ON p.id = ep.photo_id AND p.catalog_state = 'active'
         JOIN photo_revisions r ON r.id = p.current_revision_id AND r.width > 0
         JOIN photo_locations l ON l.photo_id = p.id
         JOIN export_items i ON i.status = 'copied' AND COALESCE(i.output_bytes, i.source_bytes) = r.size AND i.photo_id <> p.id
         JOIN export_runs x ON x.id = i.run_id
         JOIN photo_revisions sr ON sr.id = i.revision_id AND sr.width > 0
           AND (i.output_path = l.os_path OR (sr.taken_at_local IS r.taken_at_local
             AND substr(i.output_path, -length(l.filename) - 1) = ?2 || l.filename))
         WHERE ep.event_id = ?1 AND NOT EXISTS (SELECT 1 FROM photo_origins o WHERE o.photo_id = p.id)
         ORDER BY i.output_path = l.os_path, x.created_at",
    )?;
    let rows = stmt.query_map([event_id, std::path::MAIN_SEPARATOR_STR], |r| {
        Ok(Copied {
            photo_id: r.get(0)?,
            revision_id: r.get(1)?,
            size: (r.get(2)?, r.get(3)?),
            analyzed: r.get(4)?,
            source_photo: r.get(5)?,
            source_revision: r.get(6)?,
            source_size: (r.get(7)?, r.get(8)?),
            edit: r.get(9)?,
            at: r.get(10)?,
        })
    })?;
    // ไฟล์เดียวกันถูกส่งออกหลายครั้ง (ลบแล้วส่งออกใหม่): ตำแหน่งตรงมาก่อน แล้วจึงครั้งล่าสุด
    let mut latest: HashMap<String, Copied> = HashMap::new();
    for row in rows {
        let row = row?;
        latest.insert(row.photo_id.clone(), row);
    }
    let mut out: Vec<Copied> = latest.into_values().collect();
    out.sort_by(|a, b| a.photo_id.cmp(&b.photo_id));
    Ok(out)
}

/// คืน true เมื่อใบหน้าหรือคำตัดสินของสำเนาเปลี่ยน
fn carry(conn: &Connection, copy: &Copied, operation_id: &str, named: &mut Vec<String>) -> Result<bool> {
    // ส่งออกก่อนแอปจำการแต่งไว้: ใช้ของปัจจุบัน ถ้าแต่งเปลี่ยนรูปทรงไปแล้ว สัดส่วนไม่ตรงและถูกข้าม
    let settings: EditSettings = match &copy.edit {
        Some(json) => serde_json::from_str(json).unwrap_or_default(),
        None => edit::load(conn, &copy.source_photo)?.map(|e| e.settings).unwrap_or_default(),
    };
    let geometry = Geometry::new(copy.source_size.0, copy.source_size.1, &settings);
    let aspect = |(w, h): (u32, u32)| w as f64 / h.max(1) as f64;
    if (aspect(geometry.output_size()) / aspect(copy.size) - 1.0).abs() > SAME_ASPECT {
        return Ok(false);
    }
    // ใบที่ถูกตัดออกจากภาพไปแล้วไม่มีที่ให้ไป
    let sources: Vec<(SourceFace, BBox)> = source_faces(conn, &copy.source_revision)?
        .into_iter()
        .filter_map(|f| geometry.map_box(f.bbox).map(|b| (f, b)))
        .collect();
    let targets = target_faces(conn, &copy.revision_id)?;
    let boxes: Vec<BBox> = sources.iter().map(|(_, b)| *b).collect();
    let pairs = pair_boxes(&boxes, &targets.iter().map(|t| t.bbox).collect::<Vec<_>>());

    let mut changed = false;
    for ((face, bbox), pair) in sources.iter().zip(pairs) {
        if face.person_id.is_none() && !face.ignored && face.not_these.is_empty() {
            continue;
        }
        let id = match pair.map(|i| &targets[i]) {
            Some(target) if target.decided => continue,
            Some(target) => target.id.clone(),
            // ตัวตรวจหาไม่เจอบนสำเนา แต่ผู้ใช้ยืนยันไว้แล้วว่ามีคนตรงนี้ · ใบที่เอากรอบออกไว้จำไว้ให้เฉพาะเมื่อยังไม่ได้สแกน
            None if face.person_id.is_some() || (face.ignored && !copy.analyzed) => {
                create(conn, face, *bbox, &copy.revision_id)?
            }
            None => continue,
        };
        changed = true;
        if face.ignored {
            conn.execute(
                "UPDATE faces SET status = 'ignored', record_version = record_version + 1 WHERE id = ?1",
                [&id],
            )?;
            continue;
        }
        for person in &face.not_these {
            conn.execute(
                "INSERT OR IGNORE INTO face_rejections(face_id, person_id, created_at) VALUES (?1, ?2, ?3)",
                params![id, person, util::now()],
            )?;
        }
        if let Some(person) = &face.person_id {
            faces::assign_one(conn, &id, person, ORIGIN, operation_id)?;
            named.push(id.clone());
        }
        // ภาพตัวแทนของบุคคลที่อยู่ในงานแต่งภาพ: ย้ายมาใช้ของกิจกรรม เพราะโฟลเดอร์ต้นทางมักถูกลบเมื่อแต่งเสร็จ
        conn.execute(
            "UPDATE persons SET cover_face_id = ?2 WHERE cover_face_id = ?1 AND EXISTS (
               SELECT 1 FROM event_photos ep JOIN events e ON e.id = ep.event_id AND e.kind = 'edit' WHERE ep.photo_id = ?3)",
            params![face.id, id, copy.source_photo],
        )?;
    }
    Ok(changed)
}

fn source_faces(conn: &Connection, revision_id: &str) -> Result<Vec<SourceFace>> {
    let mut faces: Vec<SourceFace> = conn
        .prepare_cached(
            "SELECT f.id, f.origin, f.score, f.bbox_x, f.bbox_y, f.bbox_w, f.bbox_h, f.status = 'ignored', a.person_id
             FROM faces f LEFT JOIN face_assignments a ON a.face_id = f.id AND a.revoked_at IS NULL
             WHERE f.photo_revision_id = ?1 AND f.status <> 'superseded' ORDER BY f.id",
        )?
        .query_map([revision_id], |r| {
            Ok(SourceFace {
                id: r.get(0)?,
                origin: r.get(1)?,
                score: r.get(2)?,
                bbox: BBox { x: r.get(3)?, y: r.get(4)?, w: r.get(5)?, h: r.get(6)? },
                ignored: r.get(7)?,
                person_id: r.get(8)?,
                not_these: vec![],
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut rejected = conn.prepare_cached("SELECT person_id FROM face_rejections WHERE face_id = ?1")?;
    for face in &mut faces {
        face.not_these = rejected.query_map([&face.id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    }
    Ok(faces)
}

fn target_faces(conn: &Connection, revision_id: &str) -> Result<Vec<TargetFace>> {
    let faces = conn
        .prepare_cached(
            "SELECT f.id, f.bbox_x, f.bbox_y, f.bbox_w, f.bbox_h, f.status = 'ignored'
                OR EXISTS (SELECT 1 FROM face_assignments a WHERE a.face_id = f.id)
                OR EXISTS (SELECT 1 FROM face_rejections x WHERE x.face_id = f.id)
             FROM faces f WHERE f.photo_revision_id = ?1 AND f.status <> 'superseded' ORDER BY f.id",
        )?
        .query_map([revision_id], |r| {
            Ok(TargetFace {
                id: r.get(0)?,
                bbox: BBox { x: r.get(1)?, y: r.get(2)?, w: r.get(3)?, h: r.get(4)? },
                decided: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(faces)
}

/// ใบหน้าใหม่บนสำเนาที่ตำแหน่งเดียวกับต้นทาง พร้อมเวกเตอร์ของต้นทาง (ใบหน้าเดียวกัน จับคู่ต่อได้โดยไม่ต้องสแกนใหม่)
fn create(conn: &Connection, face: &SourceFace, b: BBox, revision_id: &str) -> Result<String> {
    let id = util::new_id();
    conn.execute(
        "INSERT INTO faces(id, photo_revision_id, origin, bbox_x, bbox_y, bbox_w, bbox_h, score, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![id, revision_id, face.origin, b.x, b.y, b.w, b.h, face.score, util::now()],
    )?;
    conn.execute(
        "INSERT INTO face_embeddings(face_id, space, vector) SELECT ?2, space, vector FROM face_embeddings WHERE face_id = ?1",
        params![face.id, id],
    )?;
    Ok(id)
}
