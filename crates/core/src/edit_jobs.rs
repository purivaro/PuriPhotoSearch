//! งานแต่งภาพ (DECISIONS ข้อ 102): โฟลเดอร์ที่เปิดมาคัดและแต่ง (มักเป็น RAW) แล้วส่งออกไปเป็นกิจกรรม
//!
//! เก็บในตาราง `events` แบบเดียวกับกิจกรรม (`kind = 'edit'`) การคัด แต่ง ส่งออก และเชื่อมโฟลเดอร์ที่ย้ายจึงใช้โค้ดเดียวกัน
//! ต่างกันที่ไม่ถูกนับเป็นกิจกรรม รูปของบุคคล คิวตรวจสอบใบหน้า หรือผลค้นหาทั้งคลัง — รูปเดียวกันจะได้ไม่ขึ้นสองใบหลังส่งออก

use crate::catalog::EventKind;
use crate::error::{AppError, Result};
use crate::{db, util, App};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KindChange {
    pub kind: EventKind,
    /// เฉพาะที่เปลี่ยนจริง (ที่เป็นชนิดนั้นอยู่แล้วไม่นับ) — "เลิกทำ" ส่งชุดนี้กลับมาด้วยชนิดเดิม
    pub event_ids: Vec<String>,
}

/// ย้ายกิจกรรมไปเป็นงานแต่งภาพ หรือกลับ: เปลี่ยนเฉพาะว่าโฟลเดอร์นี้นับเป็นอะไร รูป การแต่ง การคัด และชื่อคนที่ยืนยันแล้วอยู่ครบ
pub fn set_kind(app: &App, event_ids: &[String], kind: EventKind) -> Result<KindChange> {
    if event_ids.is_empty() {
        return Err(AppError::invalid("ยังไม่ได้เลือกรายการ"));
    }
    let mut changed = vec![];
    {
        let mut conn = app.db();
        let tx = conn.transaction()?;
        for id in event_ids {
            let was: String = tx
                .query_row("SELECT kind FROM events WHERE id = ?1", [id], |r| r.get(0))
                .optional()?
                .ok_or_else(|| AppError::not_found(kind.other().noun()).ids(vec![id.clone()]))?;
            if was == kind.as_str() {
                continue;
            }
            // สถานะของงานแต่งภาพไม่มีความหมายกับกิจกรรม และงานที่เพิ่งย้ายมาเริ่มที่ "กำลังทำ"
            tx.execute(
                "UPDATE events SET kind = ?2, finished_at = NULL, output_event_id = NULL,
                   record_version = record_version + 1 WHERE id = ?1",
                params![id, kind.as_str()],
            )?;
            changed.push(id.clone());
        }
        if !changed.is_empty() {
            // จำนวนรูปของบุคคล คิวตรวจสอบ และผลจับคู่ที่ออกไปแล้วเปลี่ยนตาม
            db::bump_decision(&tx)?;
            db::bump_revision(&tx)?;
        }
        tx.commit()?;
    }
    if !changed.is_empty() {
        app.notify(&["events", "photos", "people"]);
    }
    Ok(KindChange { kind, event_ids: changed })
}

/// ทำเครื่องหมายว่างานแต่งภาพเสร็จแล้ว หรือกลับมาทำต่อ — ย้ายไปอีกรายการเท่านั้น ไม่แตะรูปและโฟลเดอร์
pub fn set_finished(app: &App, event_id: &str, finished: bool) -> Result<()> {
    {
        let mut conn = app.db();
        let tx = conn.transaction()?;
        let n = tx.execute(
            "UPDATE events SET finished_at = ?2, record_version = record_version + 1
             WHERE id = ?1 AND kind = 'edit' AND catalog_state = 'active' AND (finished_at IS NOT NULL) <> ?3",
            params![event_id, finished.then(util::now), finished],
        )?;
        if n == 0 {
            let known: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM events WHERE id = ?1 AND kind = 'edit' AND catalog_state = 'active')",
                [event_id],
                |r| r.get(0),
            )?;
            return if known { Ok(()) } else { Err(AppError::not_found(EventKind::Edit.noun())) };
        }
        db::bump_revision(&tx)?;
        tx.commit()?;
    }
    app.notify(&["events"]);
    Ok(())
}
