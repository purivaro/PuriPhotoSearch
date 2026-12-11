//! ประวัติการแก้ข้อมูล (Blueprint S19 แท็บ "การแก้ข้อมูล" · DECISIONS ข้อ 59)
//!
//! อ่านตาราง `operations` ที่ทุกคำสั่งแก้ข้อมูลบุคคล/ใบหน้าเขียนไว้ตั้งแต่ v1 เป็นรายการใหม่ไปเก่า พร้อมบอกว่ารายการไหนย้อนได้
//! (การย้อนเองอยู่ที่ [`crate::split::undo`]) · ไม่แก้อะไร ไม่เปลี่ยน schema
//!
//! `summary` ของการรวมบุคคลใหญ่ตามจำนวนรูป (ข้อมูลย้อน): รายการนี้จึงเรียงและแบ่งหน้าด้วย `id` (UUIDv7 เรียงตามเวลา มีดัชนี)
//! และดึงเฉพาะช่องชั้นบนด้วยฟังก์ชัน JSON ของ SQLite — ไม่อ่านทั้งก้อนเข้ามา

use crate::error::Result;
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
    /// ชนิดที่ย้อนได้ แต่รายการนี้ย้อนไม่ได้: การรวมก่อนรุ่นที่เก็บข้อมูลย้อน
    /// หรือการย้ายใบหน้าที่บุคคลเดิม/ปลายทางไม่อยู่ในรายชื่อแล้ว (กลับมาย้อนได้ถ้าคนนั้นถูกแยกกลับมา)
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
    /// บุคคลหลัก: คนที่ถูกยืนยัน/ถูกแจ้งว่าไม่ใช่ · คนเดิมของการย้ายใบหน้า · คนที่เก็บไว้ของการรวม
    pub person: Option<NamedPerson>,
    /// คนที่ถูกรวมเข้ามา หรือปลายทางของการย้ายใบหน้า (ว่าง = ย้ายไปรอตั้งชื่อ)
    pub others: Vec<NamedPerson>,
    /// รายการนี้สร้างบุคคลใหม่ (ปลายทางของการย้าย หรือชื่อใหม่ตอนวาดกรอบเอง)
    pub created_person: bool,
    pub undo: UndoState,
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

/// ช่องชั้นบนของ `summary` ที่ใช้แสดง — ทุกชนิดอ่านด้วยคำสั่งเดียว ช่องที่ชนิดนั้นไม่มีได้ NULL
const COLS: &str = "o.id, o.kind, o.created_at,
    CASE WHEN o.kind = 'relink' THEN json_array_length(o.summary)
         WHEN o.kind = 'create_manual_face' THEN 1
         ELSE COALESCE(json_array_length(o.summary, '$.faceIds'), 0) END,
    json_extract(o.summary, '$.personId'), json_extract(o.summary, '$.destinationId'),
    COALESCE(json_extract(o.summary, '$.createdPerson'), 0),
    json_extract(o.summary, '$.target'), json_extract(o.summary, '$.targetName'),
    json_extract(o.summary, '$.sources'), json_extract(o.summary, '$.sourceNames'),
    json_type(o.summary, '$.undo') IS NOT NULL,
    json_extract(o.summary, '$.operationId')";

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
        let others = row.destination_id.map(|id| named(conn, id, None)).transpose()?.into_iter().collect();
        (row.person_id.map(|id| named(conn, id, None)).transpose()?, others)
    };
    let undo = match row.kind.as_str() {
        SPLIT_KIND | MERGE_KIND if undone.contains(&row.id) => UndoState::Undone,
        MERGE_KIND if !row.has_undo_data => UndoState::Unavailable,
        SPLIT_KIND if person.iter().chain(&others).any(|p| !p.exists) => UndoState::Unavailable,
        SPLIT_KIND | MERGE_KIND => UndoState::Available,
        _ => UndoState::None,
    };
    let original = match (&row.kind, row.undoes) {
        (kind, Some(id)) if kind == UNDO_KIND => conn
            .query_row(&format!("SELECT {COLS} FROM operations o WHERE o.id = ?1"), [id], raw)
            .optional()?
            // รายการที่ถูกย้อนไม่ใช่การเลิกทำเอง: ไม่วนซ้ำ
            .filter(|o| o.kind != UNDO_KIND)
            .map(|o| entry(conn, o, undone).map(Box::new))
            .transpose()?,
        _ => None,
    };
    Ok(OperationEntry {
        id: row.id,
        kind: row.kind,
        created_at: row.created_at,
        count: row.count,
        person,
        others,
        created_person: row.created_person,
        undo,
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
                     OR EXISTS(SELECT 1 FROM persons p WHERE p.id = json_extract(o.summary, '$.destinationId'))))
               OR (o.kind = '{MERGE_KIND}' AND json_type(o.summary, '$.undo') IS NOT NULL))
             AND o.id NOT IN (SELECT json_extract(u.summary, '$.operationId') FROM operations u
                              WHERE u.kind = '{UNDO_KIND}' AND json_extract(u.summary, '$.operationId') IS NOT NULL)"
        ));
    }
    let filter = if filter.is_empty() { String::new() } else { format!("WHERE {}", filter.join(" AND ")) };
    args.push(Value::Integer(limit + 1));
    let sql = format!("SELECT {COLS} FROM operations o {filter} ORDER BY o.id DESC LIMIT ?{}", args.len());
    let mut rows: Vec<Raw> =
        conn.prepare(&sql)?.query_map(params_from_iter(args), raw)?.collect::<rusqlite::Result<_>>()?;
    let more = rows.len() as i64 > limit;
    rows.truncate(limit as usize);
    let next_before = if more { rows.last().map(|r| r.id.clone()) } else { None };
    let items = rows.into_iter().map(|row| entry(conn, row, &undone)).collect::<Result<Vec<_>>>()?;
    Ok(OperationPage { items, next_before })
}
