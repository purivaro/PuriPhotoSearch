//! ประวัติการแก้ข้อมูล (Blueprint S19 แท็บ "การแก้ข้อมูล" · DECISIONS ข้อ 59)
//!
//! อ่านตาราง `operations` ที่ทุกคำสั่งแก้ข้อมูลบุคคล/ใบหน้าเขียนไว้ตั้งแต่ v1 เป็นรายการใหม่ไปเก่า พร้อมบอกว่ารายการไหนย้อนได้
//! (การย้อนเองอยู่ที่ [`crate::split::undo`]) · ไม่แก้อะไร ไม่เปลี่ยน schema
//!
//! การแก้ใบหน้า (ยืนยัน · เอาชื่อออก · ไม่ใช่ใบหน้า — ข้อ 60) และการย้ายใบหน้า บอกว่าย้อนได้เฉพาะเมื่อใบหน้าที่รายการนั้นเปลี่ยนยังอยู่ในสภาพที่รายการทิ้งไว้:
//! ตรวจจากรายชื่อใบหน้าใน `summary` ด้วยดัชนีตามใบหน้า (`ux_assignment_active`) — ตาราง `face_assignments` ไม่มีดัชนีตามรายการ
//!
//! `summary` ของการรวมบุคคลใหญ่ตามจำนวนรูป (ข้อมูลย้อน): รายการนี้จึงเรียงและแบ่งหน้าด้วย `id` (UUIDv7 เรียงตามเวลา มีดัชนี)
//! และดึงเฉพาะช่องชั้นบนด้วยฟังก์ชัน JSON ของ SQLite — ไม่อ่านทั้งก้อนเข้ามา

use crate::auto_edit::KIND as AUTO_EDIT_KIND;
use crate::error::Result;
use crate::faces::{undoable_kind as face_edit, ASSIGN_KIND, IGNORE_KIND, UNASSIGN_KIND};
use crate::people::MERGE_KIND;
use rusqlite::types::Value;
use rusqlite::{params_from_iter, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashSet;

const SPLIT_KIND: &str = "split_faces";
const UNDO_KIND: &str = "undo_operation";

/// บุคคลที่รายการพูดถึง: `name` ว่างเมื่อไม่รู้ชื่อ (คนนั้นไม่อยู่แล้วและรายการไม่ได้จดชื่อไว้) · `exists` = ยังเปิดหน้าบุคคลได้
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NamedPerson {
    pub id: String,
    pub name: Option<String>,
    pub exists: bool,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum UndoState {
    /// ย้อนได้จากรายการนี้ (อาจถูกปฏิเสธตอนกดถ้าข้อมูลถูกแก้ต่อ)
    Available,
    /// ย้อนไปแล้ว
    Undone,
    /// ชนิดที่ย้อนได้ แต่รายการนี้ย้อนไม่ได้ — เหตุผลอยู่ที่ [`OperationEntry::undo_blocked`]
    Unavailable,
    /// ชนิดที่ไม่มีการย้อนจากที่นี่
    None,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationEntry {
    pub id: String,
    pub kind: String,
    pub created_at: String,
    /// จำนวนสิ่งที่แตะ: ใบหน้า (กิจกรรม สำหรับ `relink`) · 0 เมื่อชนิดนั้นไม่นับ
    pub count: i64,
    /// ใบหน้าที่รายการเปลี่ยนจริง = ที่การย้อนจะคืน (การแก้ใบหน้าที่มีข้อมูลย้อน: ไม่นับใบที่เป็นของคนนั้นอยู่แล้ว) · ชนิดอื่นเท่ากับ `count`
    pub changed: i64,
    /// บุคคลหลัก: คนที่ถูกยืนยัน/ถูกแจ้งว่าไม่ใช่ · คนเดิมของการย้ายใบหน้า · คนที่เก็บไว้ของการรวม
    pub person: Option<NamedPerson>,
    /// คนที่ถูกรวมเข้ามา หรือปลายทางของการย้ายใบหน้า (ว่าง = ย้ายไปรอตั้งชื่อ)
    pub others: Vec<NamedPerson>,
    /// กิจกรรมและ preset ของ “แต่งให้เลย” (ชนิดอื่นไม่มี)
    pub event_title: Option<String>,
    pub preset_name: Option<String>,
    /// รายการนี้สร้างบุคคลใหม่ (ปลายทางของการย้าย หรือชื่อใหม่ตอนวาดกรอบเอง)
    pub created_person: bool,
    pub undo: UndoState,
    /// เหตุที่ย้อนไม่ได้ เมื่อ `undo` = `unavailable`:
    /// `old` บันทึกก่อนรุ่นที่เก็บข้อมูลย้อน · `gone` บุคคลในรายการไม่อยู่ในรายชื่อแล้ว (กลับมาย้อนได้ถ้าคนนั้นถูกแยกกลับมา) ·
    /// `edited` ใบหน้าถูกแก้ต่อหลังรายการนี้ (กลับมาย้อนได้ถ้าการแก้ครั้งหลังถูกย้อน)
    pub undo_blocked: Option<&'static str>,
    /// รายการที่ถูกย้อน เมื่อรายการนี้คือการเลิกทำ
    pub original: Option<Box<OperationEntry>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationPage {
    pub items: Vec<OperationEntry>,
    /// ส่งกลับมาเป็น `before` เพื่อดูรายการที่เก่ากว่า (ไม่มี = หมดแล้ว)
    pub next_before: Option<String>,
}

/// ใบหน้าที่รายการ `o` (การแก้ใบหน้า หรือการย้ายใบหน้า) เปลี่ยน ยังอยู่ในสภาพที่รายการนั้นทิ้งไว้ทุกใบ
/// (เงื่อนไขเดียวกับ `faces::undo_edit` และ `split::undo_split`) · แต่งให้เลย: ยังมีรูปที่เป็นอย่างที่แต่งไว้อย่างน้อยหนึ่งรูป
const FACES_INTACT: &str = "CASE o.kind
    WHEN 'split_faces' THEN NOT EXISTS(
        SELECT 1 FROM json_each(o.summary, '$.faceIds') j
        WHERE CASE WHEN json_extract(o.summary, '$.destinationId') IS NULL
              THEN EXISTS(SELECT 1 FROM face_assignments a WHERE a.face_id = j.value AND a.revoked_at IS NULL)
                   OR NOT EXISTS(SELECT 1 FROM faces f WHERE f.id = j.value AND f.status = 'active')
              ELSE NOT EXISTS(SELECT 1 FROM face_assignments a JOIN faces f ON f.id = a.face_id
                              WHERE a.face_id = j.value AND a.revoked_at IS NULL AND a.operation_id = o.id AND f.status = 'active')
              END)
    WHEN 'assign_faces' THEN NOT EXISTS(
        SELECT 1 FROM json_each(o.summary, '$.undo.faces') j
        WHERE NOT EXISTS(SELECT 1 FROM face_assignments a JOIN faces f ON f.id = a.face_id
                         WHERE a.face_id = j.value AND a.revoked_at IS NULL AND a.operation_id = o.id AND f.status = 'active'))
    WHEN 'unassign_faces' THEN NOT EXISTS(
        SELECT 1 FROM json_each(o.summary, '$.undo.faces') j
        WHERE EXISTS(SELECT 1 FROM face_assignments a WHERE a.face_id = j.value AND a.revoked_at IS NULL)
           OR NOT EXISTS(SELECT 1 FROM faces f WHERE f.id = j.value AND f.status = 'active'))
    WHEN 'ignore_faces' THEN NOT EXISTS(
        SELECT 1 FROM json_each(o.summary, '$.undo.faces') j
        WHERE NOT EXISTS(SELECT 1 FROM faces f WHERE f.id = j.value AND f.status = 'ignored'))
    WHEN 'auto_edit' THEN EXISTS(
        SELECT 1 FROM json_each(o.summary, '$.edits') j
        JOIN photo_edits pe ON pe.photo_id = json_extract(j.value, '$[0]') AND pe.edit_id = json_extract(j.value, '$[1]'))
    ELSE 1 END";

/// ช่องชั้นบนของ `summary` ที่ใช้แสดง — ทุกชนิดอ่านด้วยคำสั่งเดียว ช่องที่ชนิดนั้นไม่มีได้ NULL
fn cols() -> String {
    format!("{COLS}, COALESCE(json_array_length(o.summary, '$.undo.faces'), 0), {FACES_INTACT}")
}

const COLS: &str = "o.id, o.kind, o.created_at,
    CASE WHEN o.kind = 'relink' THEN json_array_length(o.summary)
         WHEN o.kind = 'create_manual_face' THEN 1
         WHEN o.kind = 'auto_edit' THEN json_array_length(o.summary, '$.edits')
         ELSE COALESCE(json_array_length(o.summary, '$.faceIds'), 0) END,
    json_extract(o.summary, '$.personId'), json_extract(o.summary, '$.destinationId'),
    COALESCE(json_extract(o.summary, '$.createdPerson'), 0),
    json_extract(o.summary, '$.target'), json_extract(o.summary, '$.targetName'),
    json_extract(o.summary, '$.sources'), json_extract(o.summary, '$.sourceNames'),
    json_type(o.summary, '$.undo') IS NOT NULL,
    json_extract(o.summary, '$.operationId'),
    json_extract(o.summary, '$.personName'), json_extract(o.summary, '$.destinationName'),
    json_extract(o.summary, '$.eventTitle'), json_extract(o.summary, '$.presetName')";

struct Raw {
    id: String,
    kind: String,
    created_at: String,
    count: i64,
    person_id: Option<String>,
    destination_id: Option<String>,
    created_person: bool,
    target: Option<String>,
    target_name: Option<String>,
    sources: Option<String>,
    source_names: Option<String>,
    has_undo_data: bool,
    undoes: Option<String>,
    /// ชื่อที่รายการจดไว้ตอนทำ (รายการของรุ่นก่อนไม่มี)
    person_name: Option<String>,
    destination_name: Option<String>,
    event_title: Option<String>,
    preset_name: Option<String>,
    /// ใบหน้าที่การแก้ใบหน้าเปลี่ยนจริง
    changed_faces: i64,
    faces_intact: bool,
}

fn raw(r: &rusqlite::Row) -> rusqlite::Result<Raw> {
    Ok(Raw {
        id: r.get(0)?,
        kind: r.get(1)?,
        created_at: r.get(2)?,
        count: r.get(3)?,
        person_id: r.get(4)?,
        destination_id: r.get(5)?,
        created_person: r.get(6)?,
        target: r.get(7)?,
        target_name: r.get(8)?,
        sources: r.get(9)?,
        source_names: r.get(10)?,
        has_undo_data: r.get(11)?,
        undoes: r.get(12)?,
        person_name: r.get(13)?,
        destination_name: r.get(14)?,
        event_title: r.get(15)?,
        preset_name: r.get(16)?,
        changed_faces: r.get(17)?,
        faces_intact: r.get(18)?,
    })
}

/// ชื่อปัจจุบันถ้าคนนั้นยังอยู่ ไม่อย่างนั้นใช้ชื่อที่รายการจดไว้ (ถ้ามี)
fn named(conn: &Connection, id: String, recorded: Option<String>) -> Result<NamedPerson> {
    let current: Option<String> =
        conn.query_row("SELECT display_name FROM persons WHERE id = ?1", [&id], |r| r.get(0)).optional()?;
    Ok(NamedPerson { id, exists: current.is_some(), name: current.or(recorded.filter(|n| !n.is_empty())) })
}

fn entry(conn: &Connection, row: Raw, undone: &HashSet<String>) -> Result<OperationEntry> {
    let list = |json: &Option<String>| -> Vec<String> {
        json.as_deref().and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default()
    };
    let (person, others) = if row.kind == MERGE_KIND {
        let names = list(&row.source_names);
        let others = list(&row.sources)
            .into_iter()
            .enumerate()
            .map(|(i, id)| named(conn, id, names.get(i).cloned()))
            .collect::<Result<Vec<_>>>()?;
        (row.target.map(|id| named(conn, id, row.target_name)).transpose()?, others)
    } else {
        let others =
            row.destination_id.map(|id| named(conn, id, row.destination_name)).transpose()?.into_iter().collect();
        (row.person_id.map(|id| named(conn, id, row.person_name)).transpose()?, others)
    };
    let blocked = |reason| (UndoState::Unavailable, Some(reason));
    let gone = person.iter().chain(&others).any(|p| !p.exists);
    let (undo, undo_blocked) = match row.kind.as_str() {
        kind if (kind == SPLIT_KIND || kind == MERGE_KIND || kind == AUTO_EDIT_KIND || face_edit(kind))
            && undone.contains(&row.id) =>
        {
            (UndoState::Undone, None)
        }
        MERGE_KIND if !row.has_undo_data => blocked("old"),
        SPLIT_KIND if gone => blocked("gone"),
        SPLIT_KIND if !row.faces_intact => blocked("edited"),
        AUTO_EDIT_KIND if !row.faces_intact => blocked("edited"),
        SPLIT_KIND | MERGE_KIND | AUTO_EDIT_KIND => (UndoState::Available, None),
        kind if face_edit(kind) && !row.has_undo_data => blocked("old"),
        // ไม่ได้เปลี่ยนใบหน้าใด (ยืนยันเป็นคนเดิมซ้ำ · เอาชื่อออกจากใบที่ไม่มีชื่อ): ไม่มีอะไรให้ย้อน
        kind if face_edit(kind) && row.changed_faces == 0 => (UndoState::None, None),
        ASSIGN_KIND if gone => blocked("gone"),
        kind if face_edit(kind) && !row.faces_intact => blocked("edited"),
        kind if face_edit(kind) => (UndoState::Available, None),
        _ => (UndoState::None, None),
    };
    let original = match (&row.kind, row.undoes) {
        (kind, Some(id)) if kind == UNDO_KIND => conn
            .query_row(&format!("SELECT {} FROM operations o WHERE o.id = ?1", cols()), [id], raw)
            .optional()?
            // รายการที่ถูกย้อนไม่ใช่การเลิกทำเอง: ไม่วนซ้ำ
            .filter(|o| o.kind != UNDO_KIND)
            .map(|o| entry(conn, o, undone).map(Box::new))
            .transpose()?,
        _ => None,
    };
    let changed = if face_edit(&row.kind) && row.has_undo_data { row.changed_faces } else { row.count };
    Ok(OperationEntry {
        id: row.id,
        kind: row.kind,
        created_at: row.created_at,
        changed,
        count: row.count,
        person,
        others,
        event_title: row.event_title,
        preset_name: row.preset_name,
        created_person: row.created_person,
        undo,
        undo_blocked,
        original,
    })
}

/// รายการแก้ข้อมูล ใหม่ไปเก่า ทีละหน้า · `undoable_only` = เฉพาะรายการที่ยังย้อนได้
pub fn list(conn: &Connection, limit: i64, before: Option<&str>, undoable_only: bool) -> Result<OperationPage> {
    let limit = limit.clamp(1, 100);
    // รายการที่ถูกย้อนแล้ว: อ่านรอบเดียว (ตารางไม่มีดัชนีตามชนิด — ไม่ถามซ้ำทีละแถว)
    let undone: HashSet<String> = conn
        .prepare("SELECT json_extract(summary, '$.operationId') FROM operations WHERE kind = ?1")?
        .query_map([UNDO_KIND], |r| r.get::<_, Option<String>>(0))?
        .filter_map(|id| id.transpose())
        .collect::<rusqlite::Result<_>>()?;
    let mut filter = vec![];
    let mut args: Vec<Value> = vec![];
    if let Some(before) = before {
        args.push(Value::Text(before.to_string()));
        filter.push(format!("o.id < ?{}", args.len()));
    }
    if undoable_only {
        filter.push(format!(
            "((o.kind = '{SPLIT_KIND}'
                AND EXISTS(SELECT 1 FROM persons p WHERE p.id = json_extract(o.summary, '$.personId'))
                AND (json_extract(o.summary, '$.destinationId') IS NULL
                     OR EXISTS(SELECT 1 FROM persons p WHERE p.id = json_extract(o.summary, '$.destinationId')))
                AND {FACES_INTACT})
               OR (o.kind = '{AUTO_EDIT_KIND}' AND {FACES_INTACT})
               OR (o.kind = '{MERGE_KIND}' AND json_type(o.summary, '$.undo') IS NOT NULL)
               OR (o.kind IN ('{ASSIGN_KIND}', '{UNASSIGN_KIND}', '{IGNORE_KIND}')
                   AND json_array_length(o.summary, '$.undo.faces') > 0
                   AND (o.kind <> '{ASSIGN_KIND}'
                        OR EXISTS(SELECT 1 FROM persons p WHERE p.id = json_extract(o.summary, '$.personId')))
                   AND {FACES_INTACT}))
             AND o.id NOT IN (SELECT json_extract(u.summary, '$.operationId') FROM operations u
                              WHERE u.kind = '{UNDO_KIND}' AND json_extract(u.summary, '$.operationId') IS NOT NULL)"
        ));
    }
    let filter = if filter.is_empty() { String::new() } else { format!("WHERE {}", filter.join(" AND ")) };
    args.push(Value::Integer(limit + 1));
    let sql = format!("SELECT {} FROM operations o {filter} ORDER BY o.id DESC LIMIT ?{}", cols(), args.len());
    let mut rows: Vec<Raw> =
        conn.prepare(&sql)?.query_map(params_from_iter(args), raw)?.collect::<rusqlite::Result<_>>()?;
    let more = rows.len() as i64 > limit;
    rows.truncate(limit as usize);
    let next_before = if more { rows.last().map(|r| r.id.clone()) } else { None };
    let items = rows.into_iter().map(|row| entry(conn, row, &undone)).collect::<Result<Vec<_>>>()?;
    Ok(OperationPage { items, next_before })
}
