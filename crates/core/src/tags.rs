//! ป้ายกิจกรรม (DECISIONS ข้อ 67): ผู้ใช้สร้างป้ายเอง (เช่น อบรม · บวช · ประชุม) ตั้งสี ติดให้กิจกรรม แล้วกรองรายการกิจกรรมตามป้าย
//!
//! ป้ายเป็นข้อมูลของคลังล้วน ๆ: ไม่แตะรูป ใบหน้า หรือไฟล์ต้นฉบับ และไม่เปลี่ยน `record_version` ของกิจกรรม
//! (ฟอร์มข้อมูลกิจกรรมที่เปิดค้างไว้ไม่ได้บันทึกป้าย จึงไม่มีอะไรให้ชนกัน)

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashSet;

use crate::error::{AppError, Result};
use crate::{db, util, App};

/// สีที่เลือกได้ — เก็บเป็นชื่อ หน้าจอเลือกเฉดตามธีมสว่าง/มืดเอง (ลำดับนี้คือลำดับที่แสดงให้เลือก)
pub const COLORS: [&str; 10] = ["red", "orange", "amber", "green", "teal", "blue", "indigo", "purple", "pink", "gray"];

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EventTag {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventTagSummary {
    #[serde(flatten)]
    pub tag: EventTag,
    /// กิจกรรมในคลังที่ติดป้ายนี้ (ไม่นับกิจกรรมที่นำออกจากคลัง)
    pub event_count: i64,
}

/// เรียงตามชื่อ — ลำดับเดียวกันทุกที่ที่แสดงป้าย
pub fn list(conn: &Connection) -> Result<Vec<EventTagSummary>> {
    Ok(conn
        .prepare(
            "SELECT t.id, t.name, t.color,
               (SELECT COUNT(*) FROM event_tag_links l JOIN events e ON e.id = l.event_id
                 WHERE l.tag_id = t.id AND e.catalog_state = 'active' AND e.kind = 'event')
             FROM event_tags t ORDER BY t.name_key, t.id",
        )?
        .query_map([], |r| {
            Ok(EventTagSummary {
                tag: EventTag { id: r.get(0)?, name: r.get(1)?, color: r.get(2)? },
                event_count: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// ป้ายของกิจกรรมหนึ่ง เรียงตามชื่อ
pub(crate) fn for_event(conn: &Connection, event_id: &str) -> Result<Vec<EventTag>> {
    Ok(conn
        .prepare_cached(
            "SELECT t.id, t.name, t.color FROM event_tag_links l JOIN event_tags t ON t.id = l.tag_id
             WHERE l.event_id = ?1 ORDER BY t.name_key, t.id",
        )?
        .query_map([event_id], |r| Ok(EventTag { id: r.get(0)?, name: r.get(1)?, color: r.get(2)? }))?
        .collect::<rusqlite::Result<_>>()?)
}

fn summary(conn: &Connection, tag_id: &str) -> Result<EventTagSummary> {
    list(conn)?.into_iter().find(|t| t.tag.id == tag_id).ok_or_else(|| AppError::not_found("ป้าย"))
}

/// ชื่อหลัง trim: ไม่ว่าง ยาวไม่เกิน 40 ตัวอักษร (ป้ายต้องอ่านได้บนการ์ด) และไม่ซ้ำกับป้ายอื่น (ไม่สนตัวพิมพ์) · สีต้องอยู่ในชุดสีของแอป
fn clean(conn: &Connection, name: &str, color: &str, except: Option<&str>) -> Result<(String, String)> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(AppError::invalid("ชื่อป้ายต้องไม่ว่างและยาวไม่เกิน 40 ตัวอักษร"));
    }
    if !COLORS.contains(&color) {
        return Err(AppError::invalid("ไม่มีสีนี้ในชุดสีของป้าย"));
    }
    let key = util::text_key(name);
    let taken: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM event_tags WHERE name_key = ?1 AND id IS NOT ?2)",
        params![key, except],
        |r| r.get(0),
    )?;
    if taken {
        return Err(AppError::invalid("มีป้ายชื่อนี้อยู่แล้ว"));
    }
    Ok((name.to_string(), key))
}

pub fn create(app: &App, name: &str, color: &str) -> Result<EventTagSummary> {
    let tag = {
        let conn = app.db();
        let (name, key) = clean(&conn, name, color, None)?;
        let id = util::new_id();
        conn.execute(
            "INSERT INTO event_tags(id, name, name_key, color, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, name, key, color, util::now()],
        )?;
        db::bump_revision(&conn)?;
        EventTagSummary { tag: EventTag { id, name, color: color.to_string() }, event_count: 0 }
    };
    app.notify(&["events"]);
    Ok(tag)
}

/// เปลี่ยนชื่อและ/หรือสี: กิจกรรมที่ติดป้ายนี้เห็นค่าใหม่ทุกหน้า (ผูกกันด้วย ID)
pub fn update(app: &App, tag_id: &str, name: &str, color: &str) -> Result<EventTagSummary> {
    let tag = {
        let conn = app.db();
        summary(&conn, tag_id)?;
        let (name, key) = clean(&conn, name, color, Some(tag_id))?;
        conn.execute(
            "UPDATE event_tags SET name = ?2, name_key = ?3, color = ?4 WHERE id = ?1",
            params![tag_id, name, key, color],
        )?;
        db::bump_revision(&conn)?;
        summary(&conn, tag_id)?
    };
    app.notify(&["events"]);
    Ok(tag)
}

/// ลบป้าย = ป้ายหายจากทุกกิจกรรมที่ติดไว้ ตัวกิจกรรมและรูปไม่ถูกแตะ
pub fn delete(app: &App, tag_id: &str) -> Result<()> {
    {
        let conn = app.db();
        if conn.execute("DELETE FROM event_tags WHERE id = ?1", [tag_id])? == 0 {
            return Err(AppError::not_found("ป้าย"));
        }
        db::bump_revision(&conn)?;
    }
    app.notify(&["events"]);
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventTagResult {
    pub tag: EventTagSummary,
    /// กิจกรรมที่ติด/นำป้ายออกในครั้งนี้
    pub changed: Vec<String>,
    /// ติด: มีป้ายนี้อยู่แล้ว · นำออก: ไม่ได้ติดป้ายนี้ — ไม่มีอะไรเปลี่ยน (สั่งซ้ำได้ ผลเท่าเดิม)
    pub unchanged: Vec<String>,
    /// ไม่พบกิจกรรมนี้ในคลัง
    pub missing: Vec<String>,
}

/// ติด (`tagged`) หรือนำป้ายหนึ่งออกจากหลายกิจกรรม — แตะเฉพาะความเชื่อมโยงกับป้ายนี้ ไม่แตะป้ายอื่นของกิจกรรม
pub fn set_events_tag(app: &App, event_ids: &[String], tag_id: &str, tagged: bool) -> Result<EventTagResult> {
    if event_ids.len() > 10_000 {
        return Err(AppError::invalid("เลือกกิจกรรมได้ครั้งละไม่เกิน 10,000 กิจกรรม"));
    }
    let result = {
        let mut conn = app.db();
        let tx = conn.transaction()?;
        let exists: Option<i64> =
            tx.query_row("SELECT 1 FROM event_tags WHERE id = ?1", [tag_id], |r| r.get(0)).optional()?;
        if exists.is_none() {
            return Err(AppError::not_found("ป้าย"));
        }
        let (mut changed, mut unchanged, mut missing) = (vec![], vec![], vec![]);
        let mut seen = HashSet::new();
        for id in event_ids.iter().filter(|id| seen.insert(id.as_str())) {
            let event: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM events WHERE id = ?1)", [id], |r| r.get(0))?;
            if !event {
                missing.push(id.clone());
                continue;
            }
            let n = if tagged {
                tx.execute(
                    "INSERT OR IGNORE INTO event_tag_links(event_id, tag_id) VALUES (?1, ?2)",
                    params![id, tag_id],
                )?
            } else {
                tx.execute("DELETE FROM event_tag_links WHERE event_id = ?1 AND tag_id = ?2", params![id, tag_id])?
            };
            if n == 0 {
                unchanged.push(id.clone());
            } else {
                changed.push(id.clone());
            }
        }
        if !changed.is_empty() {
            db::bump_revision(&tx)?;
        }
        tx.commit()?;
        EventTagResult { tag: summary(&conn, tag_id)?, changed, unchanged, missing }
    };
    if !result.changed.is_empty() {
        app.notify(&["events"]);
    }
    Ok(result)
}
