//! กิจกรรม รูป และการค้นหา (Blueprint หมวด 11)

use crate::availability::FolderState;
use crate::error::{AppError, Result};
use crate::faces::{self, FaceBox};
use crate::jobs::{self, JobSnapshot, ACTIVE_STATES};
use crate::people::{self, PersonSummary};
use crate::{db, util, App};
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PersonRef {
    pub id: String,
    pub display_name: String,
    pub cover_face_id: Option<String>,
    pub cover_asset: Option<String>,
}

impl PersonRef {
    /// `cover` คือค่าจาก [`PERSON_COVER_SQL`]
    pub fn new(id: String, display_name: String, cover: Option<String>) -> Self {
        let cover_face_id = cover.as_deref().and_then(|c| c.strip_prefix("face/")).map(str::to_string);
        Self { id, display_name, cover_face_id, cover_asset: cover }
    }
}

/// ภาพตัวแทนของบุคคลเป็น path ของ asset: ใบหน้าที่ผู้ใช้เลือก → ใบหน้ายืนยันใบแรก (ในกิจกรรมก่อน แล้วจึงในงานแต่งภาพ)
/// → ใบหน้าตัวอย่างที่นำเข้า
///
/// อ่านใบหน้าทุกใบของคนนั้น — ใช้ในคำสั่งที่มีหนึ่งแถวต่อคน · คำสั่งที่มีหนึ่งแถวต่อรูปให้ใช้ [`fill_covers`]
pub const PERSON_COVER_SQL: &str = "COALESCE(\
    'face/' || COALESCE(pe.cover_face_id, (SELECT MIN(v.face_id) FROM v_confirmed v WHERE v.person_id = pe.id), \
      (SELECT MIN(v.face_id) FROM v_confirmed_all v WHERE v.person_id = pe.id)), \
    'sample/' || (SELECT MIN(s.id) FROM person_reference_samples s WHERE s.person_id = pe.id))";

/// เงื่อนไข "รูปนี้มีใบหน้าที่ยืนยันแล้วของ …" เมื่อมองจากแถวรูป (ความหมายเดียวกับ view v_confirmed)
///
/// `CROSS JOIN` = บังคับให้อ่านใบหน้าของรูปก่อน: ถ้าให้ SQLite เลือกเอง มันไล่ใบหน้าทุกใบของคนนั้นซ้ำกับทุกรูปในคลัง
/// (20,000 รูป คนที่ยืนยันแล้ว 200 ใบ = 1.3 วินาทีต่อคำสั่ง · อ่านจากรูปก่อน = 0.016 วินาที)
const CONFIRMED_ON_PHOTO: &str =
    "FROM faces f CROSS JOIN face_assignments a ON a.face_id = f.id AND a.revoked_at IS NULL \
                                  WHERE f.photo_revision_id = r.id AND f.status = 'active'";
/// ใบหน้าที่แจ้งว่าไม่ใช่ใคร "ยังค้างอยู่" เมื่อยังไม่มีคำยืนยันว่าเป็นคนอื่น: ใบที่ยืนยันเป็นคนอื่นแล้ว (เช่นย้ายไปให้เขา — S17)
/// ไม่มีอะไรให้คืน จึงไม่อยู่ในรายการ "ที่แจ้งว่าไม่ใช่" ของคนเดิม (คำแจ้งยังอยู่ AI ไม่จัดกลับ) — ใช้กับ alias `f` ของ faces
pub(crate) const REJECTION_OPEN: &str =
    "NOT EXISTS (SELECT 1 FROM face_assignments ra WHERE ra.face_id = f.id AND ra.revoked_at IS NULL)";
/// เงื่อนไข "รูปนี้มีใบหน้าที่ผู้ใช้แจ้งว่าไม่ใช่ …" (เฉพาะที่ยังค้างอยู่)
const REJECTED_ON_PHOTO: &str = "FROM faces f JOIN face_rejections x ON x.face_id = f.id \
                                 WHERE f.photo_revision_id = r.id AND f.status = 'active' \
                                 AND NOT EXISTS (SELECT 1 FROM face_assignments ra WHERE ra.face_id = f.id AND ra.revoked_at IS NULL)";
/// เงื่อนไข "รูป `p` อยู่ในคลัง": ตัวรูปไม่ถูกนำออก และกิจกรรมของรูปไม่ถูกนำออก (DECISIONS ข้อ 62)
/// การนำกิจกรรมออกไม่แตะแถวรูป — คำสั่งที่รับรหัสรูปตรง ๆ จึงต้องถามทั้งสองชั้น
pub(crate) const PHOTO_IN_LIBRARY: &str = "p.catalog_state = 'active' AND EXISTS (SELECT 1 FROM event_photos lib_ep \
     JOIN events lib_e ON lib_e.id = lib_ep.event_id WHERE lib_ep.photo_id = p.id AND lib_e.catalog_state = 'active')";
/// เงื่อนไข "รูปนี้มีใบหน้าที่ AI จัดให้ …" (ตารางชั่วคราวที่ `review::ensure_matches` เติม)
const AI_ON_PHOTO: &str = "FROM temp.ai_matches m WHERE m.revision_id = r.id";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibrarySummary {
    pub library_id: String,
    pub name: String,
    /// กิจกรรมและรูปของกิจกรรม — ไม่รวมงานแต่งภาพ (DECISIONS ข้อ 102)
    pub event_count: i64,
    pub photo_count: i64,
    /// งานแต่งภาพที่กำลังทำ (ยังไม่เสร็จ)
    pub edit_job_count: i64,
    pub person_count: i64,
    /// ใบหน้าที่เห็นชัดและยังไม่มีชื่อ (`faces::CLEAR_FACE`) — ตัวเลขเดียวกับหน้าตรวจสอบใบหน้า
    pub unnamed_face_count: i64,
    pub data_revision: i64,
}

pub fn library_summary(conn: &Connection) -> Result<LibrarySummary> {
    Ok(LibrarySummary {
        library_id: db::meta_get(conn, "library_id")?.unwrap_or_default(),
        name: db::meta_get(conn, "name")?.unwrap_or_default(),
        event_count: conn.query_row("SELECT COUNT(*) FROM events WHERE catalog_state = 'active' AND kind = 'event'", [], |r| r.get(0))?,
        edit_job_count: conn.query_row(
            "SELECT COUNT(*) FROM events WHERE catalog_state = 'active' AND kind = 'edit' AND finished_at IS NULL",
            [],
            |r| r.get(0),
        )?,
        photo_count: conn.query_row(
            "SELECT COUNT(*) FROM photos p JOIN event_photos ep ON ep.photo_id = p.id JOIN events e ON e.id = ep.event_id
             WHERE p.catalog_state = 'active' AND e.catalog_state = 'active' AND e.kind = 'event'",
            [],
            |r| r.get(0),
        )?,
        person_count: conn.query_row("SELECT COUNT(*) FROM persons WHERE catalog_state = 'active'", [], |r| r.get(0))?,
        unnamed_face_count: conn.query_row(
            &format!(
                "SELECT COUNT(*) FROM faces f
                 JOIN photos p ON p.current_revision_id = f.photo_revision_id AND p.catalog_state = 'active'
                 JOIN photo_revisions r ON r.id = f.photo_revision_id
                 JOIN event_photos ep ON ep.photo_id = p.id
                 JOIN events e ON e.id = ep.event_id AND e.catalog_state = 'active' AND e.kind = 'event'
                 WHERE f.status = 'active' AND e.id NOT IN (SELECT event_id FROM temp.unavailable_events)
                   AND NOT EXISTS (SELECT 1 FROM face_assignments a WHERE a.face_id = f.id AND a.revoked_at IS NULL)
                   AND {}",
                crate::faces::CLEAR_FACE
            ),
            [],
            |r| r.get(0),
        )?,
        data_revision: db::data_revision(conn)?,
    })
}

// ───────────────────────── กิจกรรม ─────────────────────────

/// แถวของตาราง `events` เป็นกิจกรรม หรือเป็นงานแต่งภาพ (โฟลเดอร์ที่เปิดมาคัดและแต่ง แล้วส่งออกไปเป็นกิจกรรม — DECISIONS ข้อ 102)
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EventKind {
    #[default]
    Event,
    Edit,
}

impl EventKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EventKind::Event => "event",
            EventKind::Edit => "edit",
        }
    }
    pub(crate) fn from_db(value: &str) -> EventKind {
        if value == "edit" {
            EventKind::Edit
        } else {
            EventKind::Event
        }
    }
    pub(crate) fn other(self) -> EventKind {
        match self {
            EventKind::Event => EventKind::Edit,
            EventKind::Edit => EventKind::Event,
        }
    }
    /// คำเรียกในข้อความถึงผู้ใช้
    pub(crate) fn noun(self) -> &'static str {
        match self {
            EventKind::Event => "กิจกรรม",
            EventKind::Edit => "งานแต่งภาพ",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventSummary {
    pub id: String,
    pub kind: EventKind,
    /// ของงานแต่งภาพ: ทำเสร็จเมื่อไร (None = กำลังทำ) และกิจกรรมที่ได้จากการส่งออกครั้งล่าสุด (ถ้ายังอยู่ในคลัง)
    pub finished_at: Option<String>,
    pub output_event_id: Option<String>,
    /// ของงานแต่งภาพ: แต่งไปแล้วกี่รูป (0 สำหรับกิจกรรม — ไม่นับ เพราะรายการกิจกรรมไม่ได้แสดง)
    pub edited_photo_count: i64,
    /// กิจกรรมที่มีแต่ไฟล์ RAW: น่าจะเป็นงานแต่งภาพ (หน้าจอเสนอให้ย้าย)
    pub raw_only: bool,
    pub title: String,
    pub event_date: Option<String>,
    pub date_source: String,
    pub photo_count: i64,
    pub thumb_ready_count: i64,
    pub failed_count: i64,
    pub face_analyzed_count: i64,
    pub cover_photo_id: Option<String>,
    /// รุ่นของภาพย่อของรูปปก (เปลี่ยนเมื่อแต่งรูปนั้นใหม่หรือไฟล์เปลี่ยน) — ใส่ใน URL ของภาพ
    pub cover_version: Option<String>,
    /// ส่วนของภาพปกที่ต้องอยู่ในกรอบเมื่อการ์ดตัดภาพให้เต็มช่อง (ใบหน้าที่สแกนพบ) — None = ไม่มีใบหน้า จัดกึ่งกลางตามเดิม
    pub cover_focus: Option<CoverFocus>,
    /// โฟลเดอร์ยังเปิดได้ แต่ไฟล์ของรูปปกไม่อยู่ที่เดิมแล้ว (ตรวจสด) — สัญญาณว่ารูปในโฟลเดอร์ถูกลบหรือย้ายบางส่วน
    pub cover_file_missing: bool,
    pub source_available: bool,
    /// โฟลเดอร์เปิดไม่ได้ และยืนยันไม่ได้ว่าถูกลบ: ไดรฟ์ไม่ได้ต่อ หรือตรวจไม่ได้ (ตรวจสด — DECISIONS ข้อ 68)
    /// `false` ทั้งที่โฟลเดอร์ไม่พร้อม = ไดรฟ์ต่ออยู่และโฟลเดอร์ไม่อยู่ที่เดิมแล้ว
    pub source_offline: bool,
    /// รูปที่การตรวจครั้งล่าสุดไม่พบไฟล์ (ยังอยู่ในคลัง — นำออกได้ด้วย `remove_missing_photos`)
    pub unavailable_photo_count: i64,
    /// กิจกรรมถูกนำออกจากคลัง (อยู่เฉพาะในรายการ "กิจกรรมที่นำออก")
    pub archived: bool,
    /// เหตุที่ถูกนำออก: `folder_deleted` = แอปนำออกเองเพราะโฟลเดอร์ถูกลบ · None = ผู้ใช้นำออกเอง หรืออยู่ในคลัง
    pub archived_reason: Option<String>,
    pub archived_at: Option<String>,
    /// ป้ายของกิจกรรม เรียงตามชื่อ (DECISIONS ข้อ 67)
    pub tags: Vec<crate::tags::EventTag>,
    pub folder_path: String,
    pub active_job_id: Option<String>,
    pub created_at: String,
    pub record_version: i64,
}

/// ส่วนของภาพปกที่ต้องไม่ถูกตัดออกเมื่อการ์ดแสดงภาพแบบเต็มช่อง: กรอบรวมของใบหน้าในรูป เผื่อศีรษะแล้ว
/// พิกัดเป็นสัดส่วน [0,1] บนภาพย่อที่แสดง (ภาพที่แต่งแล้ว เมื่อรูปถูกตัดหรือหมุนในแอป)
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CoverFocus {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// กว้าง÷สูง ของภาพที่แสดง — หน้าจอใช้คิดว่าช่องของการ์ดตัดภาพด้านไหน เท่าไร
    pub aspect: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonCount {
    pub person: PersonRef,
    /// รูปในงานนี้ที่มีคนนี้: ยืนยันแล้ว + ที่ AI จัดให้ (DECISIONS ข้อ 9) นับรูปไม่ซ้ำ
    pub photo_count: i64,
    /// ในจำนวนนั้น รูปที่มีแค่ AI จัดให้ (ยังไม่มีคนตรวจ)
    pub ai_photo_count: i64,
    /// ในจำนวนนั้น รูปที่ยังไม่ได้แต่งในแอป (แต่งตามคน — DECISIONS ข้อ 32)
    pub unedited_photo_count: i64,
    /// ปักหมุดไว้ (คนสำคัญ) — ขึ้นก่อนในรายชื่อของงาน
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventDetail {
    #[serde(flatten)]
    pub summary: EventSummary,
    pub notes: String,
    pub people: Vec<PersonCount>,
    pub jobs: Vec<JobSnapshot>,
}

/// ภาพปกของกิจกรรม `e` เมื่อยังไม่ได้เก็บไว้ (หรือปกเดิมถูกนำออกจากคลัง): รูปแรกตามชื่อไฟล์ที่ยังอยู่ในคลัง พบไฟล์ และมีภาพย่อแล้ว
pub(crate) const COVER_PICK_SQL: &str = "(SELECT p.id FROM event_photos ep JOIN photos p ON p.id = ep.photo_id
   JOIN photo_revisions r ON r.id = p.current_revision_id JOIN photo_locations l ON l.photo_id = p.id
   WHERE ep.event_id = e.id AND p.catalog_state = 'active' AND l.available = 1 AND r.thumbnail_status = 'ready'
   ORDER BY l.filename_key LIMIT 1)";

/// `archived` = กิจกรรมที่ถูกนำออกจากคลัง (รายการแยก) · ไม่อย่างนั้นเฉพาะกิจกรรมในคลัง
fn event_select(archived: bool) -> String {
    // ปกที่เก็บไว้ว่าง (รูปปกเดิมถูกนำออกเพราะไฟล์หาย) → เลือกให้ตอนอ่าน การ์ดไม่ค้างที่ "กำลังเตรียมภาพปก"
    let cover = format!("COALESCE(e.cover_photo_id, {COVER_PICK_SQL})");
    let count = |cond: &str| {
        format!(
            "(SELECT COUNT(*) FROM event_photos ep JOIN photos p ON p.id = ep.photo_id
              JOIN photo_revisions r ON r.id = p.current_revision_id
              WHERE ep.event_id = e.id AND p.catalog_state = 'active'{cond})"
        )
    };
    let state = if archived { "archived" } else { "active" };
    format!(
        "SELECT e.id, e.title, e.event_date, e.date_source, {total}, {ready}, {failed}, {cover},
           COALESCE((SELECT b.folder_path FROM event_source_bindings b WHERE b.event_id = e.id AND b.active = 1 LIMIT 1), ''),
           (SELECT j.id FROM jobs j WHERE j.event_id = e.id AND j.state IN {ACTIVE_STATES} ORDER BY j.created_at LIMIT 1),
           e.created_at, e.record_version, e.notes, {analyzed},
           (SELECT COUNT(*) FROM event_photos ep JOIN photos p ON p.id = ep.photo_id
              JOIN photo_locations l ON l.photo_id = p.id
              WHERE ep.event_id = e.id AND p.catalog_state = 'active' AND l.available = 0),
           e.catalog_state = 'archived',
           (SELECT l.os_path FROM photo_locations l WHERE l.photo_id = {cover}),
           e.archived_reason, e.archived_at, e.kind, e.finished_at,
           (SELECT o.id FROM events o WHERE o.id = e.output_event_id AND o.catalog_state = 'active'),
           CASE WHEN e.kind = 'edit' THEN (SELECT COUNT(*) FROM event_photos ep JOIN photos p ON p.id = ep.photo_id
              JOIN photo_edits x ON x.photo_id = p.id WHERE ep.event_id = e.id AND p.catalog_state = 'active') ELSE 0 END,
           e.kind = 'event' AND EXISTS(SELECT 1 FROM event_source_bindings b WHERE b.event_id = e.id AND b.include_raw = 1)
             AND EXISTS(SELECT 1 FROM event_photos ep JOIN photos p ON p.id = ep.photo_id
                        WHERE ep.event_id = e.id AND p.catalog_state = 'active')
             AND NOT EXISTS(SELECT 1 FROM event_photos ep JOIN photos p ON p.id = ep.photo_id
                            JOIN photo_locations l ON l.photo_id = p.id
                            WHERE ep.event_id = e.id AND p.catalog_state = 'active' AND NOT ({raw}))
         FROM events e WHERE e.catalog_state = '{state}'",
        raw = crate::raw::filename_sql("l.filename_key"),
        total = count(""),
        ready = count(" AND r.thumbnail_status = 'ready'"),
        failed = count(" AND r.thumbnail_status = 'failed'"),
        analyzed = count(" AND r.face_status = 'done'"),
    )
}

fn event_from_row(r: &rusqlite::Row) -> rusqlite::Result<(EventSummary, String)> {
    let folder_path: String = r.get(8)?;
    // ตรวจสด: ไดรฟ์หลุดแล้วต่อกลับ สถานะต้องตามจริงโดยไม่ต้องสแกนใหม่
    let source = crate::availability::classify(Path::new(&folder_path));
    let source_available = source == FolderState::Available;
    let cover_path: Option<String> = r.get(16)?;
    Ok((
        EventSummary {
            id: r.get(0)?,
            kind: EventKind::from_db(&r.get::<_, String>(19)?),
            finished_at: r.get(20)?,
            output_event_id: r.get(21)?,
            edited_photo_count: r.get(22)?,
            raw_only: r.get(23)?,
            title: r.get(1)?,
            event_date: r.get(2)?,
            date_source: r.get(3)?,
            photo_count: r.get(4)?,
            thumb_ready_count: r.get(5)?,
            failed_count: r.get(6)?,
            face_analyzed_count: r.get(13)?,
            cover_photo_id: r.get(7)?,
            cover_version: None,
            cover_focus: None,
            // โฟลเดอร์ไม่อยู่ = ไฟล์ทุกรูปไม่อยู่ ไม่นับเป็นกรณีนี้ · ถามระบบไฟล์ไม่สำเร็จ (ไม่มีสิทธิ์) ≠ ไม่มีไฟล์
            cover_file_missing: source_available && cover_path.is_some_and(|p| file_gone(&p)),
            source_available,
            source_offline: source == FolderState::Offline,
            unavailable_photo_count: r.get(14)?,
            archived: r.get(15)?,
            archived_reason: r.get(17)?,
            archived_at: r.get(18)?,
            tags: vec![],
            folder_path,
            active_job_id: r.get(9)?,
            created_at: r.get(10)?,
            record_version: r.get(11)?,
        },
        r.get(12)?,
    ))
}

/// กรอบรวมของใบหน้าบนภาพ เผื่อศีรษะ (กรอบของตัวตรวจใบหน้าเริ่มที่หน้าผาก ผมและกระหม่อมอยู่เหนือกรอบ) —
/// ใบหน้าเล็กมากเมื่อเทียบกับใบที่ใหญ่สุด (คนเดินผ่านด้านหลัง) ไม่นับ ไม่อย่างนั้นกรอบรวมจะกว้างจนไม่ช่วยอะไร
fn focus_region(boxes: &[faces::BBox]) -> Option<faces::BBox> {
    let largest = boxes.iter().map(|b| b.w * b.h).fold(0.0, f64::max);
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for b in boxes.iter().filter(|b| b.w * b.h >= largest * 0.2) {
        x0 = x0.min(b.x - b.w * 0.3);
        x1 = x1.max(b.x + b.w * 1.3);
        y0 = y0.min(b.y - b.h * 0.6);
        y1 = y1.max(b.y + b.h * 1.3);
    }
    let (x0, y0, x1, y1) = (x0.max(0.0), y0.max(0.0), x1.min(1.0), y1.min(1.0));
    (x1 > x0 && y1 > y0).then_some(faces::BBox { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
}

/// สิ่งที่การ์ดต้องรู้เพื่อแสดงรูปนี้เป็นภาพปก: (รุ่นของภาพย่อ, ส่วนของรูปที่ต้องไม่ตัดออก)
///
/// รุ่น = รหัสการแต่งล่าสุด หรือ revision เมื่อยังไม่แต่ง — หน้าจอใส่ใน URL ของภาพย่อ แต่งรูปปกแล้วการ์ดจึงได้ภาพใหม่พร้อมกับ
/// ตำแหน่งใหม่ (ไม่อย่างนั้นภาพเดิมค้างใน cache ของหน้าต่างแอป แต่ตำแหน่งคิดจากภาพที่ตัดแล้ว) · กรอบใบหน้าเก็บบนภาพเดิม
/// จึงแปลงไปยังภาพที่แต่ง (ภาพย่อที่การ์ดแสดง) แบบเดียวกับกรอบในตัวดูภาพ · ใบหน้าที่ถูกตัดออกจากภาพไปแล้วไม่นับ
pub(crate) fn cover_details(conn: &Connection, photo_id: &str) -> Result<(Option<String>, Option<CoverFocus>)> {
    let Some((revision_id, width, height, edit_id)) = conn
        .query_row(
            "SELECT r.id, r.width, r.height, pe.edit_id FROM photos p
             JOIN photo_revisions r ON r.id = p.current_revision_id
             LEFT JOIN photo_edits pe ON pe.photo_id = p.id WHERE p.id = ?1",
            [photo_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?, r.get::<_, u32>(2)?, r.get::<_, Option<String>>(3)?)),
        )
        .optional()?
    else {
        return Ok((None, None));
    };
    let focus = if width == 0 || height == 0 {
        None
    } else {
        let geometry = crate::edit::geometry_for_revision(conn, &revision_id)?;
        let boxes = conn
            .prepare_cached(
                "SELECT bbox_x, bbox_y, bbox_w, bbox_h FROM faces WHERE photo_revision_id = ?1 AND status = 'active'",
            )?
            .query_map([&revision_id], |r| Ok(faces::BBox { x: r.get(0)?, y: r.get(1)?, w: r.get(2)?, h: r.get(3)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        shown_focus(boxes, geometry.as_ref(), width, height)
    };
    Ok((Some(edit_id.unwrap_or(revision_id)), focus))
}

/// กรอบรวมของใบหน้าบนภาพที่แสดงจริง: กรอบใบหน้าเก็บบนภาพเดิม (กว้าง×สูง) — รูปที่ตัดหรือหมุนในแอปแปลงไปยังภาพที่แต่งก่อน
fn shown_focus(
    boxes: Vec<faces::BBox>,
    geometry: Option<&crate::edit::Geometry>,
    width: u32,
    height: u32,
) -> Option<CoverFocus> {
    let boxes: Vec<_> = match geometry {
        Some(g) => boxes.into_iter().filter_map(|b| g.map_box(b)).collect(),
        None => boxes,
    };
    let (shown_w, shown_h) = geometry.map_or((width, height), |g| g.output_size());
    focus_region(&boxes).map(|b| CoverFocus {
        x: b.x,
        y: b.y,
        w: b.w,
        h: b.h,
        aspect: f64::from(shown_w) / f64::from(shown_h),
    })
}

/// ส่วนของสรุปกิจกรรมที่ไม่ได้มาจากแถวของ `event_select`: รายละเอียดภาพปก และป้ายของกิจกรรม
fn with_details(conn: &Connection, mut event: EventSummary) -> Result<EventSummary> {
    if let Some(photo_id) = &event.cover_photo_id {
        (event.cover_version, event.cover_focus) = cover_details(conn, photo_id)?;
    }
    event.tags = crate::tags::for_event(conn, &event.id)?;
    Ok(event)
}

/// ยืนยันได้ว่าไม่มีไฟล์ที่ตำแหน่งนี้ (ถามระบบไฟล์ไม่สำเร็จ ไม่นับว่าหาย)
pub(crate) fn file_gone(path: &str) -> bool {
    matches!(Path::new(path).try_exists(), Ok(false))
}

/// กิจกรรม หรืองานแต่งภาพ (ไม่ปนกัน) · เรียงวันกิจกรรมล่าสุดก่อน; งานไม่ทราบวันที่อยู่ท้ายเสมอ และ ID เป็นตัวตัดสินเมื่อเท่ากัน
pub fn list_events(
    conn: &Connection,
    kind: EventKind,
    text: Option<&str>,
    archived: bool,
) -> Result<Vec<EventSummary>> {
    let mut sql = format!("{} AND e.kind = '{}'", event_select(archived), kind.as_str());
    let mut args: Vec<Value> = vec![];
    if let Some(t) = text.map(str::trim).filter(|t| !t.is_empty()) {
        sql.push_str(" AND e.title_key LIKE ?1 ESCAPE '\\'");
        args.push(Value::Text(util::like_pattern(t)));
    }
    sql.push_str(" ORDER BY e.event_date IS NULL, e.event_date DESC, e.created_at DESC, e.id DESC");
    let rows =
        conn.prepare(&sql)?.query_map(params_from_iter(args), event_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(|r| with_details(conn, r.0)).collect()
}

/// ผู้เรียกต้องเรียก `review::ensure_matches` ก่อน (คนในงานนับรูปที่ AI จัดให้ด้วย)
pub fn get_event(conn: &Connection, event_id: &str) -> Result<EventDetail> {
    let (summary, notes) = conn
        .query_row(&format!("{} AND e.id = ?1", event_select(false)), [event_id], event_from_row)
        .optional()?
        .ok_or_else(|| AppError::not_found("กิจกรรม"))?;
    let summary = with_details(conn, summary)?;
    // คนในงาน: ยืนยันแล้ว + ที่ AI จัดให้ — คนที่ปักหมุดขึ้นก่อน (เลือกแต่งรูปให้คนสำคัญก่อนได้ง่าย)
    let people = conn
        .prepare(&format!(
            "SELECT pe.id, pe.display_name, {PERSON_COVER_SQL}, COUNT(DISTINCT x.photo_id) AS n,
               COUNT(DISTINCT x.photo_id) - COUNT(DISTINCT CASE WHEN x.confirmed = 1 THEN x.photo_id END),
               COUNT(DISTINCT CASE WHEN ed.photo_id IS NULL THEN x.photo_id END),
               EXISTS(SELECT 1 FROM pinned_persons pp WHERE pp.person_id = pe.id) AS pinned
             FROM (SELECT v.person_id, v.photo_id, 1 AS confirmed FROM v_confirmed_all v WHERE v.event_id = ?1
                   UNION ALL
                   SELECT m.person_id, p.id, 0 FROM temp.ai_matches m
                     JOIN photos p ON p.current_revision_id = m.revision_id AND p.catalog_state = 'active'
                     JOIN event_photos ep ON ep.photo_id = p.id AND ep.event_id = ?1) x
             JOIN persons pe ON pe.id = x.person_id
             LEFT JOIN photo_edits ed ON ed.photo_id = x.photo_id
             WHERE pe.catalog_state = 'active'
             GROUP BY pe.id ORDER BY pinned DESC, n DESC, pe.name_key, pe.id"
        ))?
        .query_map([event_id], |r| {
            Ok(PersonCount {
                person: PersonRef::new(r.get(0)?, r.get(1)?, r.get(2)?),
                photo_count: r.get(3)?,
                ai_photo_count: r.get(4)?,
                unedited_photo_count: r.get(5)?,
                pinned: r.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(EventDetail { summary, notes, people, jobs: jobs::list_for_event(conn, event_id)? })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventArchiveResult {
    pub event_id: String,
    pub title: String,
    pub archived: bool,
    /// รูปของกิจกรรมที่หายจาก/กลับเข้าผลค้นหาและจำนวนรูปของบุคคล
    pub photo_count: i64,
}

/// นำกิจกรรมออกจากคลัง / นำกลับ (DECISIONS ข้อ 62) — เปลี่ยนเฉพาะสถานะของแถวกิจกรรม:
/// ไม่ลบไฟล์ ไม่ลบรูป ใบหน้า ชื่อบุคคล หรือคำยืนยัน และไม่แตะสถานะของรูปแต่ละใบ (รูปที่ถูกนำออกเพราะไฟล์หายยังเป็นอย่างเดิมเมื่อนำกิจกรรมกลับ)
/// รูปของกิจกรรมที่นำออกไม่อยู่ในผลค้นหา จำนวนรูปของบุคคล คิวตรวจสอบใบหน้า และการส่งออก · สั่งซ้ำได้ผลเดิม
pub fn set_event_archived(app: &App, event_id: &str, archived: bool) -> Result<EventArchiveResult> {
    set_events_archived(app, &[event_id.to_string()], archived)?
        .events
        .pop()
        .ok_or_else(|| AppError::not_found("กิจกรรม"))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventsArchiveResult {
    /// กิจกรรมที่อยู่ในสถานะที่สั่งแล้ว (รวมที่เป็นอยู่ก่อนแล้ว) ตามลำดับที่ส่งมา
    pub events: Vec<EventArchiveResult>,
    /// รหัสที่ไม่พบกิจกรรม — ไม่หยุดตัวที่เหลือ
    pub missing: Vec<String>,
}

/// [`set_event_archived`] ของหลายกิจกรรมในธุรกรรมเดียว แจ้งหน้าจอครั้งเดียว (DECISIONS ข้อ 68): เลือกนำกลับเป็นร้อยกิจกรรมแล้ว
/// หน้าจอโหลดข้อมูลใหม่รอบเดียว ไม่ใช่ทุกกิจกรรม · กติกาต่อกิจกรรมเหมือนกันทุกข้อ
pub fn set_events_archived(app: &App, event_ids: &[String], archived: bool) -> Result<EventsArchiveResult> {
    // นำกลับ: ถามระบบไฟล์ว่าโฟลเดอร์เปิดได้ไหมก่อนถือฐานข้อมูล (ไดรฟ์ภายนอกที่หลับอยู่ตอบช้าได้หลายวินาที)
    let mut folder_available = std::collections::HashMap::new();
    if !archived {
        let folders: Vec<(&String, String)> = {
            let conn = app.db();
            let mut folder = conn
                .prepare("SELECT folder_path FROM event_source_bindings WHERE event_id = ?1 AND active = 1 LIMIT 1")?;
            let mut out = Vec::new();
            for event_id in event_ids {
                out.push((event_id, folder.query_row([event_id], |r| r.get(0)).optional()?.unwrap_or_default()));
            }
            out
        };
        for (event_id, folder) in folders {
            folder_available.insert(event_id, crate::availability::folder_available(&folder));
        }
    }
    let result = {
        let mut conn = app.db();
        let tx = conn.transaction()?;
        let mut result = EventsArchiveResult { events: Vec::new(), missing: Vec::new() };
        let mut changed = false;
        for event_id in event_ids {
            let found: Option<(String, bool)> = tx
                .query_row("SELECT title, catalog_state = 'archived' FROM events WHERE id = ?1", [event_id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()?;
            let Some((title, was)) = found else {
                result.missing.push(event_id.clone());
                continue;
            };
            if was != archived {
                // ผู้ใช้สั่งเอง: ไม่มีเหตุของแอป (กิจกรรมที่แอปนำออกเพราะโฟลเดอร์ถูกลบ แล้วผู้ใช้นำกลับ ก็ไม่เหลือเหตุนั้น)
                tx.execute(
                    "UPDATE events SET catalog_state = ?2, archived_reason = NULL, archived_at = ?3,
                       record_version = record_version + 1 WHERE id = ?1",
                    params![event_id, if archived { "archived" } else { "active" }, archived.then(util::now)],
                )?;
                if archived {
                    // งานเบื้องหลังของกิจกรรมที่ออกจากคลังไม่ต้องทำต่อ (ส่วนที่ทำเสร็จแล้วยังอยู่)
                    jobs::cancel_for_event(&tx, event_id)?;
                } else {
                    // นำกลับทั้งที่โฟลเดอร์ยังไม่อยู่ = เก็บไว้ในคลัง แอปไม่นำออกเองซ้ำ (DECISIONS ข้อ 68)
                    let available = folder_available.get(event_id).copied().unwrap_or(false);
                    crate::availability::mark_restored(&tx, event_id, available)?;
                }
                changed = true;
            }
            let photo_count: i64 = tx.query_row(
                "SELECT COUNT(*) FROM event_photos ep JOIN photos p ON p.id = ep.photo_id
                 WHERE ep.event_id = ?1 AND p.catalog_state = 'active'",
                [event_id],
                |r| r.get(0),
            )?;
            result.events.push(EventArchiveResult { event_id: event_id.clone(), title, archived, photo_count });
        }
        if changed {
            // จำนวนรูปของบุคคล คิวตรวจสอบ และผลจับคู่ที่ออกไปแล้วเปลี่ยนตาม
            db::bump_decision(&tx)?;
            db::bump_revision(&tx)?;
        }
        tx.commit()?;
        result
    };
    app.worker.wake();
    app.notify(&["events", "photos", "people", "jobs"]);
    Ok(result)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveMissingResult {
    /// รูปที่ไม่พบไฟล์ ถูกนำออกจากคลัง
    pub removed: usize,
    /// รูปที่เคยถูกทำเครื่องหมายว่าไฟล์หาย แต่ตอนนี้พบไฟล์แล้ว — ยังอยู่ในคลัง
    pub found_again: usize,
    /// รูปที่ตรวจไม่ได้ว่าไฟล์ยังอยู่หรือไม่ (เช่นไม่มีสิทธิ์อ่านโฟลเดอร์ย่อย) — ไม่ถูกนำออก
    pub unchecked: usize,
    /// รูปที่เหลือในกิจกรรม
    pub remaining: i64,
}

/// นำรูปที่ไฟล์ถูกลบไปแล้วออกจากคลัง (DECISIONS ข้อ 62) — ตรวจไฟล์ของทุกรูปในกิจกรรม**ตอนนี้** ไม่เชื่อผลตรวจครั้งก่อน:
/// นำออกเฉพาะรูปที่**ยืนยันได้ว่าไม่มีไฟล์** · รูปที่พบไฟล์ และรูปที่ตรวจไม่ได้ (อ่านไม่ได้ ≠ ไม่มี) ไม่ถูกนำออกเด็ดขาด · ไม่ลบไฟล์ ใบหน้า หรือคำยืนยัน
/// ทำได้เมื่อโฟลเดอร์ของกิจกรรมยังเปิดได้เท่านั้น: โฟลเดอร์หายทั้งโฟลเดอร์แยกไม่ออกจากไดรฟ์ที่ถอดไว้ (ใช้การนำกิจกรรมออกแทน)
/// ไฟล์กลับมาที่เดิม → "ตรวจรูปใหม่" นำรูปกลับเข้าคลังพร้อมใบหน้าและชื่อเดิม (`jobs::register_file`)
pub fn remove_missing_photos(app: &App, event_id: &str) -> Result<RemoveMissingResult> {
    let result = {
        let mut conn = app.db();
        let folder: String = conn
            .query_row(
                "SELECT COALESCE((SELECT b.folder_path FROM event_source_bindings b WHERE b.event_id = e.id AND b.active = 1 LIMIT 1), '')
                 FROM events e WHERE e.id = ?1 AND e.catalog_state = 'active'",
                [event_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| AppError::not_found("กิจกรรม"))?;
        // ต้องอ่านรายการในโฟลเดอร์ได้จริง: โฟลเดอร์ที่มองเห็นแต่ไม่มีสิทธิ์อ่าน ตรวจไฟล์ข้างในไม่ได้
        if folder.is_empty() || std::fs::read_dir(&folder).is_err() {
            return Err(AppError::new(
                "SOURCE_UNAVAILABLE",
                "ไม่พบโฟลเดอร์ของกิจกรรมนี้ จึงแยกไม่ออกว่ารูปถูกลบหรือไดรฟ์ไม่ได้ต่ออยู่ — ต่อไดรฟ์กลับแล้วลองใหม่ หรือถ้าลบทั้งโฟลเดอร์ไปแล้ว ใช้ “นำกิจกรรมออกจากคลัง”",
            ));
        }
        let photos: Vec<(String, String, bool)> = conn
            .prepare(
                "SELECT p.id, l.os_path, l.available FROM event_photos ep JOIN photos p ON p.id = ep.photo_id
                 JOIN photo_locations l ON l.photo_id = p.id
                 WHERE ep.event_id = ?1 AND p.catalog_state = 'active'",
            )?
            .query_map([event_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let tx = conn.transaction()?;
        let (mut removed, mut found_again, mut unchecked) = (0, 0, 0);
        for (photo_id, path, available) in &photos {
            match Path::new(path).try_exists() {
                Ok(true) => {
                    if !available {
                        tx.execute("UPDATE photo_locations SET available = 1 WHERE photo_id = ?1", [photo_id])?;
                        found_again += 1;
                    }
                    continue;
                }
                // ถามระบบไฟล์ไม่สำเร็จ (ไม่มีสิทธิ์ · ไดรฟ์มีปัญหา): ไม่รู้ว่าไฟล์อยู่หรือไม่ จึงไม่นำออก
                Err(_) => {
                    unchecked += 1;
                    continue;
                }
                Ok(false) => {}
            }
            tx.execute(
                "UPDATE photos SET catalog_state = 'archived', record_version = record_version + 1 WHERE id = ?1",
                [photo_id],
            )?;
            tx.execute("UPDATE photo_locations SET available = 0 WHERE photo_id = ?1", [photo_id])?;
            tx.execute("UPDATE events SET cover_photo_id = NULL WHERE cover_photo_id = ?1", [photo_id])?;
            removed += 1;
        }
        let remaining: i64 = tx.query_row(
            "SELECT COUNT(*) FROM event_photos ep JOIN photos p ON p.id = ep.photo_id
             WHERE ep.event_id = ?1 AND p.catalog_state = 'active'",
            [event_id],
            |r| r.get(0),
        )?;
        if removed + found_again > 0 {
            db::bump_decision(&tx)?;
            db::bump_revision(&tx)?;
        }
        tx.commit()?;
        RemoveMissingResult { removed, found_again, unchecked, remaining }
    };
    app.notify(&["events", "photos", "people"]);
    Ok(result)
}

/// แยก "ไม่ส่ง field" (ไม่แก้) ออกจาก "ส่ง null" (ล้างค่า)
fn double_option<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<String>>, D::Error> {
    Ok(Some(Option::deserialize(d)?))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateEventArgs {
    pub event_id: String,
    pub expected_version: i64,
    pub title: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub event_date: Option<Option<String>>,
    pub notes: Option<String>,
}

/// แก้ข้อมูลกิจกรรมในแอปเท่านั้น: ไม่เปลี่ยนชื่อโฟลเดอร์จริง และไม่แตะ EXIF
pub fn update_event(app: &App, a: UpdateEventArgs) -> Result<EventDetail> {
    crate::review::ensure_matches(app)?;
    let detail = {
        let mut conn = app.db();
        let tx = conn.transaction()?;
        let current: i64 = tx
            .query_row(
                "SELECT record_version FROM events WHERE id = ?1 AND catalog_state = 'active'",
                [&a.event_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| AppError::not_found("กิจกรรม"))?;
        if current != a.expected_version {
            return Err(AppError::version_conflict());
        }
        if let Some(title) = &a.title {
            let title = title.trim();
            if title.is_empty() || title.chars().count() > 200 {
                return Err(AppError::invalid("ชื่อกิจกรรมต้องไม่ว่างและยาวไม่เกิน 200 ตัวอักษร"));
            }
            tx.execute(
                "UPDATE events SET title = ?2, title_key = ?3 WHERE id = ?1",
                params![a.event_id, title, util::text_key(title)],
            )?;
        }
        if let Some(date) = &a.event_date {
            if date.as_deref().is_some_and(|d| !util::is_valid_date(d)) {
                return Err(AppError::invalid("วันที่กิจกรรมไม่ถูกต้อง"));
            }
            let source = if date.is_some() { "user" } else { "none" };
            tx.execute(
                "UPDATE events SET event_date = ?2, date_source = ?3 WHERE id = ?1",
                params![a.event_id, date, source],
            )?;
        }
        if let Some(notes) = &a.notes {
            if notes.chars().count() > 5000 {
                return Err(AppError::invalid("หมายเหตุยาวได้ไม่เกิน 5,000 ตัวอักษร"));
            }
            tx.execute("UPDATE events SET notes = ?2 WHERE id = ?1", params![a.event_id, notes])?;
        }
        tx.execute("UPDATE events SET record_version = record_version + 1 WHERE id = ?1", [&a.event_id])?;
        db::bump_revision(&tx)?;
        tx.commit()?;
        get_event(&conn, &a.event_id)?
    };
    app.notify(&["events"]);
    Ok(detail)
}

pub fn set_event_cover(app: &App, event_id: &str, photo_id: &str) -> Result<EventDetail> {
    crate::review::ensure_matches(app)?;
    let detail = {
        let conn = app.db();
        let n = conn.execute(
            "UPDATE events SET cover_photo_id = ?2, record_version = record_version + 1
             WHERE id = ?1 AND EXISTS(SELECT 1 FROM event_photos WHERE event_id = ?1 AND photo_id = ?2)",
            params![event_id, photo_id],
        )?;
        if n == 0 {
            return Err(AppError::invalid("เลือกภาพปกได้เฉพาะรูปที่อยู่ในกิจกรรมนี้"));
        }
        db::bump_revision(&conn)?;
        get_event(&conn, event_id)?
    };
    app.notify(&["events"]);
    Ok(detail)
}

// ───────────────────────── รูป / ค้นหา ─────────────────────────

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DateFilter {
    pub field: String,
    pub from: Option<String>,
    pub to: Option<String>,
    #[serde(default)]
    pub include_unknown: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchParams {
    pub text: Option<String>,
    pub person_ids: Vec<String>,
    pub person_mode: Option<String>,
    /// รูปที่มีสมาชิกของกลุ่มใดกลุ่มหนึ่งที่เลือก (DECISIONS ข้อ 61) — ใช้ร่วมกับ `person_ids` แบบ "และ"
    pub group_ids: Vec<String>,
    pub event_ids: Vec<String>,
    pub date: Option<DateFilter>,
    pub face_filter: Option<String>,
    pub sort: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
    /// นับรูปที่ AI จัดให้บุคคลนั้นด้วย (ยังไม่มีคนยืนยัน); ผู้เรียกต้องเรียก `review::ensure_matches` ก่อน
    pub include_suggested: bool,
    /// เฉพาะรูปที่ผู้ใช้แจ้งว่า "ไม่ใช่" บุคคลนี้ (ใช้ดูและคืนรูปที่แจ้งผิด); ผลบอกใบหน้าใน `rejectedFaces`
    pub rejected_person_id: Option<String>,
    /// การแต่งในแอป (DECISIONS ข้อ 32): any = ทั้งหมด, edited = แต่งแล้ว, unedited = ยังไม่แต่ง
    pub edit_filter: Option<String>,
    /// การคัด (DECISIONS ข้อ 33): any = ทั้งหมด, picked = เลือกไว้, unflagged = ยังไม่คัด, rejected = ไม่เอา
    pub flag_filter: Option<String>,
    /// เฉพาะรูปในผล "ค้นด้วยใบหน้า" ของ token นี้ (DECISIONS ข้อ 47) — token ที่ไม่ใช่ผลล่าสุดได้ผลว่าง
    pub face_search: Option<String>,
}

/// บุคคลที่อยู่ในรูปตามที่ AI จัดให้ พร้อมใบหน้าที่เป็นเหตุ (ใช้แจ้งว่า "ไม่ใช่คนนี้")
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedPerson {
    pub person: PersonRef,
    pub face_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoResult {
    pub id: String,
    pub revision_id: String,
    pub filename: String,
    pub event_id: String,
    pub event_title: String,
    pub taken_at: Option<String>,
    pub taken_source: String,
    pub width: i64,
    pub height: i64,
    pub thumb_status: String,
    pub available: bool,
    pub confirmed_people: Vec<PersonRef>,
    /// บุคคลที่ AI จัดให้ในรูปนี้ (มีเมื่อค้นแบบรวมรูปที่ AI จัดให้)
    pub suggested_people: Vec<SuggestedPerson>,
    /// ใบหน้าในรูปนี้ที่ผู้ใช้แจ้งว่าไม่ใช่บุคคลที่ถาม (มีเมื่อค้นด้วย `rejectedPersonId`)
    pub rejected_faces: Vec<String>,
    /// รหัสการแต่งล่าสุด (None = ไม่ได้แต่ง) — ใช้เป็นรุ่นของภาพย่อใน UI
    pub edit_id: Option<String>,
    /// ไฟล์ RAW จากกล้อง: หน้าแต่งภาพใช้สูตรของ RAW (DECISIONS ข้อ 25)
    pub raw: bool,
    /// ชื่อไฟล์ RAW คู่ของรูปนี้ (DECISIONS ข้อ 26) — None = ไม่มีคู่
    pub raw_pair: Option<String>,
    /// การคัด (DECISIONS ข้อ 33): "pick" = เลือก, "reject" = ไม่เอา, None = ยังไม่คัด
    pub flag: Option<String>,
    /// การคัดนี้ AI ทำ (DECISIONS ข้อ 37) พร้อมเหตุผล — None = ผู้ใช้คัดเองหรือยังไม่คัด
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flag_ai: Option<AiFlag>,
    /// ใบหน้าในรูปนี้ที่คล้ายใบหน้าตัวอย่าง (มีเมื่อค้นด้วย `faceSearch`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub face_match: Option<crate::face_search::FaceMatch>,
    /// ส่วนของรูปที่มีใบหน้า (มีในรายการรูปจาก `query_photos` เมื่อรูปมีใบหน้า) — ตารางรูปตัดภาพย่อให้เต็มช่อง
    /// จึงเลื่อนภาพตามส่วนนี้ ไม่ให้ศีรษะขาด แบบเดียวกับภาพปกกิจกรรม (DECISIONS ข้อ 64)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<CoverFocus>,
}

/// เหตุผลที่ AI คัดรูปนี้ (DECISIONS ข้อ 37)
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiFlag {
    /// best = ดีที่สุดของช่วงนั้น · blur = เบลอ · duplicate = ซ้ำกับ `of`
    pub reason: String,
    pub of: Option<String>,
}

/// รูปที่มีคู่ RAW (DECISIONS ข้อ 26): สิ่งที่หน้าแต่งภาพต้องรู้
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RawPairInfo {
    pub filename: String,
    /// JPEG ที่ส่งออกจาก Lightroom (มีค่าที่แต่งไว้) · false = JPEG จากกล้อง (ชื่อเดียวกันในโฟลเดอร์เดียวกัน)
    pub lightroom: bool,
    /// หน้าแต่งภาพแต่งจาก RAW: ภาพต้นทาง `rawframe/{id}` และสูตรของ RAW
    pub edit_from_raw: bool,
    /// ค่าเริ่มต้นเมื่อแต่งจาก RAW (ค่าจาก Lightroom) — "ไม่ได้แต่ง" ของรูปนี้
    pub start: Option<crate::edit::EditSettings>,
    /// ส่วนที่แต่งใน Lightroom แต่ทำตามไม่ได้ (Mask, Denoise, แก้เลนส์ …)
    pub unsupported: Vec<String>,
    /// ใช้ RAW ตอนนี้ไม่ได้: เหตุผล
    pub problem: Option<String>,
}

/// การแต่งของรูป (DECISIONS ข้อ 17)
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoEdit {
    pub settings: crate::edit::EditSettings,
    /// ขนาดภาพที่แต่งแล้ว (พิกเซลเต็มความละเอียด)
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    pub eligible_photos: i64,
    pub thumbnails_ready: i64,
    pub thumbnails_pending: i64,
    pub thumbnails_failed: i64,
    pub with_confirmed_people: i64,
    pub faces_analyzed: i64,
    pub faces_pending: i64,
    /// รูปที่แต่งในแอปแล้ว (ไม่นับตัวกรองการแต่ง — ใช้บอกความคืบหน้า "แต่งแล้ว X จาก Y")
    pub edited: i64,
    /// รูปที่เลือกไว้ / ไม่เอา (ไม่นับตัวกรองการแต่งและการคัด — DECISIONS ข้อ 33)
    pub picked: i64,
    pub rejected: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoPage {
    pub items: Vec<PhotoResult>,
    pub next_cursor: Option<String>,
    pub total: i64,
    pub coverage: Coverage,
    pub data_revision: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoDetails {
    #[serde(flatten)]
    pub photo: PhotoResult,
    pub path: String,
    pub file_size: i64,
    pub event_kind: EventKind,
    pub event_date: Option<String>,
    pub original_available: bool,
    pub decode_error: Option<String>,
    pub faces: Vec<FaceBox>,
    pub edit: Option<PhotoEdit>,
    /// ภาพที่ผู้ช่วย AI สร้างจากรูปในคลัง: ที่มา (DECISIONS ข้อ 23)
    pub ai_origin: Option<crate::assistant::generate::AiOrigin>,
    pub raw_pair_info: Option<RawPairInfo>,
    /// ไฟล์ RAW (ไม่มี JPEG คู่): ค่าตั้งต้นของ RAW — ค่าที่นับว่า "ไม่ได้แต่ง" ของรูปนี้ (DECISIONS ข้อ 50)
    pub raw_start: Option<crate::edit::EditSettings>,
}

const PHOTO_FROM: &str = "FROM photos p
  JOIN photo_revisions r ON r.id = p.current_revision_id
  JOIN photo_locations l ON l.photo_id = p.id
  JOIN event_photos ep ON ep.photo_id = p.id
  JOIN events e ON e.id = ep.event_id
  LEFT JOIN photo_edits pe ON pe.photo_id = p.id
  LEFT JOIN photo_raw_pairs rp ON rp.photo_id = p.id
  LEFT JOIN photo_picks pk ON pk.photo_id = p.id
  WHERE p.catalog_state = 'active' AND e.catalog_state = 'active'";

const PHOTO_COLS: &str = "p.id, r.id, l.filename, e.id, e.title, r.taken_at_local, r.date_source, r.width, r.height, \
                          r.thumbnail_status, l.available, l.os_path, r.size, e.event_date, r.decode_error, pe.edit_id, \
                          rp.filename, pk.flag, pk.source, pk.reason, pk.reason_photo_id";

fn photo_from_row(r: &rusqlite::Row) -> rusqlite::Result<PhotoResult> {
    let filename: String = r.get(2)?;
    Ok(PhotoResult {
        id: r.get(0)?,
        revision_id: r.get(1)?,
        raw: crate::raw::is_raw_path(std::path::Path::new(&filename)),
        filename,
        event_id: r.get(3)?,
        event_title: r.get(4)?,
        taken_at: r.get(5)?,
        taken_source: r.get(6)?,
        width: r.get(7)?,
        height: r.get(8)?,
        thumb_status: r.get(9)?,
        available: r.get(10)?,
        confirmed_people: vec![],
        suggested_people: vec![],
        rejected_faces: vec![],
        edit_id: r.get(15)?,
        raw_pair: r.get(16)?,
        flag: r.get(17)?,
        flag_ai: match (r.get::<_, Option<String>>(18)?.as_deref(), r.get::<_, Option<String>>(19)?) {
            (Some("ai"), Some(reason)) => Some(AiFlag { reason, of: r.get(20)? }),
            _ => None,
        },
        face_match: None,
        focus: None,
    })
}

struct Filter {
    sql: String,
    args: Vec<Value>,
    /// ตัวแทน (`?N`) ของ token ผลค้นด้วยใบหน้า เมื่อกรองด้วย `faceSearch` — การเรียงตามความคล้ายใช้ตัวเดียวกัน
    face_hits_arg: Option<String>,
}

impl Filter {
    fn arg(&mut self, v: impl Into<String>) -> String {
        self.args.push(Value::Text(v.into()));
        format!("?{}", self.args.len())
    }
}

fn dedup(ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

/// แปลงตัวกรองเป็น SQL: ตัวกรองต่างประเภทใช้ AND; หลายกิจกรรมใช้ OR ภายในชุด (Blueprint 11.3)
fn build_filter(p: &SearchParams) -> Result<Filter> {
    let mut f = Filter { sql: String::new(), args: vec![], face_hits_arg: None };

    if let Some(text) = p.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        // ข้อความดิบค้นแบบ substring จากชื่อไฟล์ ชื่อกิจกรรม และชื่อ/ชื่ออื่นของคนที่ยืนยันแล้ว — ไม่ตีความเป็นคำสั่ง
        let pat = f.arg(util::like_pattern(text));
        let named = format!(
            "SELECT pe.id FROM persons pe WHERE pe.name_key LIKE {pat} ESCAPE '\\' OR pe.nickname LIKE {pat} ESCAPE '\\'
             UNION SELECT pa.person_id FROM person_aliases pa WHERE pa.alias_key LIKE {pat} ESCAPE '\\'"
        );
        let by_ai = if p.include_suggested {
            format!(" OR EXISTS (SELECT 1 {AI_ON_PHOTO} AND m.person_id IN ({named}))")
        } else {
            String::new()
        };
        f.sql.push_str(&format!(
            " AND (l.filename_key LIKE {pat} ESCAPE '\\' OR e.title_key LIKE {pat} ESCAPE '\\'
               OR EXISTS (SELECT 1 {CONFIRMED_ON_PHOTO} AND a.person_id IN ({named})){by_ai})"
        ));
    }

    let persons = dedup(&p.person_ids);
    if persons.len() > 20 {
        return Err(AppError::invalid("เลือกบุคคลได้ไม่เกิน 20 คนต่อการค้นหา"));
    }
    if !persons.is_empty() {
        // "รูปนี้มีคนในกลุ่มนี้": ยืนยันแล้ว หรือ (เมื่อขอรวม) AI จัดให้
        let has_any = |f: &mut Filter, group: &[String]| {
            let list = group.iter().map(|id| f.arg(id.clone())).collect::<Vec<_>>().join(", ");
            let confirmed = format!("EXISTS (SELECT 1 {CONFIRMED_ON_PHOTO} AND a.person_id IN ({list}))");
            if p.include_suggested {
                format!("({confirmed} OR EXISTS (SELECT 1 {AI_ON_PHOTO} AND m.person_id IN ({list})))")
            } else {
                confirmed
            }
        };
        if p.person_mode.as_deref() == Some("any") {
            // มีคนใดคนหนึ่ง: P ∩ C(photo) ≠ ∅
            let cond = has_any(&mut f, &persons);
            f.sql.push_str(&format!(" AND {cond}"));
        } else {
            // มีทุกคนในภาพเดียวกัน: P ⊆ C(photo)
            for id in &persons {
                let cond = has_any(&mut f, std::slice::from_ref(id));
                f.sql.push_str(&format!(" AND {cond}"));
            }
        }
    }

    let groups = dedup(&p.group_ids);
    if groups.len() > 20 {
        return Err(AppError::invalid("เลือกกลุ่มได้ไม่เกิน 20 กลุ่มต่อการค้นหา"));
    }
    if !groups.is_empty() {
        // สมาชิกที่นับ = ชุดเดียวกับจำนวนสมาชิกที่หน้าจัดกลุ่มแสดง (ไม่รวมคนที่เก็บออกจากรายชื่อ)
        // หลายกลุ่ม = กลุ่มใดกลุ่มหนึ่ง เหมือนหลายกิจกรรม · กลุ่มที่ไม่มีแล้วหรือไม่มีสมาชิก = ไม่มีรูปใดผ่าน
        let list = groups.iter().map(|id| f.arg(id.clone())).collect::<Vec<_>>().join(", ");
        let members = format!(
            "SELECT pg.person_id FROM person_groups pg JOIN persons gp ON gp.id = pg.person_id
             WHERE pg.group_id IN ({list}) AND gp.catalog_state = 'active'"
        );
        let confirmed = format!("EXISTS (SELECT 1 {CONFIRMED_ON_PHOTO} AND a.person_id IN ({members}))");
        if p.include_suggested {
            f.sql.push_str(&format!(
                " AND ({confirmed} OR EXISTS (SELECT 1 {AI_ON_PHOTO} AND m.person_id IN ({members})))"
            ));
        } else {
            f.sql.push_str(&format!(" AND {confirmed}"));
        }
    }

    let events = dedup(&p.event_ids);
    if events.len() > 500 {
        return Err(AppError::invalid("เลือกกิจกรรมมากเกินไปสำหรับการค้นหาครั้งเดียว"));
    }
    if !events.is_empty() {
        let list: Vec<String> = events.iter().map(|id| f.arg(id.clone())).collect();
        f.sql.push_str(&format!(" AND e.id IN ({})", list.join(", ")));
    } else {
        // ไม่ระบุกิจกรรม = ทุกกิจกรรม: รูปในงานแต่งภาพไม่ใช่รูปของกิจกรรม และสำเนาที่ส่งออกแล้วจะซ้ำกัน (DECISIONS ข้อ 102)
        f.sql.push_str(" AND e.kind = 'event'");
    }

    if let Some(d) = &p.date {
        let col = match d.field.as_str() {
            "photo_taken" => "substr(r.taken_at_local, 1, 10)",
            "event_date" => "e.event_date",
            _ => return Err(AppError::invalid("ชนิดวันที่ไม่ถูกต้อง")),
        };
        let mut parts = vec![];
        for (value, op) in [(&d.from, ">="), (&d.to, "<=")] {
            if let Some(v) = value.as_deref().filter(|v| !v.is_empty()) {
                if !util::is_valid_date(v) {
                    return Err(AppError::invalid("ช่วงวันที่ไม่ถูกต้อง"));
                }
                let arg = f.arg(v);
                parts.push(format!("{col} {op} {arg}"));
            }
        }
        match (parts.is_empty(), d.include_unknown) {
            (true, true) => {}
            (true, false) => f.sql.push_str(&format!(" AND {col} IS NOT NULL")),
            // รูปไม่ทราบวันที่ไม่ถูกแทรกเข้าช่วงเงียบ ๆ: รวมเฉพาะเมื่อผู้ใช้เลือก
            (false, true) => f.sql.push_str(&format!(" AND (({}) OR {col} IS NULL)", parts.join(" AND "))),
            (false, false) => f.sql.push_str(&format!(" AND ({})", parts.join(" AND "))),
        }
    }

    if let Some(person) = &p.rejected_person_id {
        let arg = f.arg(person.clone());
        f.sql.push_str(&format!(" AND EXISTS (SELECT 1 {REJECTED_ON_PHOTO} AND x.person_id = {arg})"));
    }

    if let Some(token) = &p.face_search {
        // token ที่ไม่มีแถว (ผลถูกแทนไปแล้ว/เปิดแอปใหม่) = ไม่มีรูปใดผ่าน ไม่ใช่ "ไม่กรอง":
        // เลือกทั้งหมดแล้วส่งออก/ย่อ/วางการแต่ง ต้องไม่ลามไปทั้งคลัง
        let arg = f.arg(token.clone());
        f.sql.push_str(&format!(
            " AND EXISTS (SELECT 1 FROM temp.face_hits h
                          WHERE h.token = {arg} AND h.photo_id = p.id AND h.revision_id = r.id)"
        ));
        f.face_hits_arg = Some(arg);
    }

    match p.face_filter.as_deref().unwrap_or("any") {
        "any" => {}
        "has_faces" => f
            .sql
            .push_str(" AND EXISTS (SELECT 1 FROM faces f WHERE f.photo_revision_id = r.id AND f.status = 'active')"),
        "no_person" => f.sql.push_str(&format!(" AND NOT EXISTS (SELECT 1 {CONFIRMED_ON_PHOTO})")),
        _ => return Err(AppError::invalid("ตัวกรองใบหน้าไม่ถูกต้อง")),
    }
    Ok(f)
}

/// ตัวกรองการแต่งและการคัด แยกจาก `build_filter` เพื่อให้นับ "แต่งแล้ว X จาก Y" "เลือกไว้ X" ของทั้งขอบเขตได้ขณะกรองอยู่
fn progress_filter_sql(p: &SearchParams) -> Result<String> {
    // `pe` = photo_edits ใน PHOTO_FROM: มีแถว = แต่งแล้ว (ค่าที่เท่ากับไม่ได้แต่งถูกลบแถวทิ้งตอนบันทึก)
    let edits = match p.edit_filter.as_deref().unwrap_or("any") {
        "any" => "",
        "edited" => " AND pe.edit_id IS NOT NULL",
        "unedited" => " AND pe.edit_id IS NULL",
        _ => return Err(AppError::invalid("ตัวกรองการแต่งไม่ถูกต้อง")),
    };
    // `pk` = photo_picks: ไม่มีแถว = ยังไม่คัด
    let flags = match p.flag_filter.as_deref().unwrap_or("any") {
        "any" => "",
        "picked" => " AND pk.flag = 'pick'",
        "unflagged" => " AND pk.flag IS NULL",
        "rejected" => " AND pk.flag = 'reject'",
        _ => return Err(AppError::invalid("ตัวกรองการคัดไม่ถูกต้อง")),
    };
    Ok(format!("{edits}{flags}"))
}

fn order_sql(p: &SearchParams, f: &Filter) -> Result<String> {
    Ok(match p.sort.as_deref().unwrap_or("taken_desc") {
        // คล้ายตัวอย่างมากมาก่อน (เฉพาะผลค้นด้วยใบหน้า); คะแนนเท่ากันเรียงตาม id ลำดับจึงคงที่
        "similarity" => {
            let token =
                f.face_hits_arg.as_deref().ok_or_else(|| AppError::invalid("เรียงตามความคล้ายได้เฉพาะผลค้นด้วยใบหน้า"))?;
            return Ok(format!(
                "(SELECT h.score FROM temp.face_hits h WHERE h.token = {token} AND h.photo_id = p.id) DESC, p.id"
            ));
        }
        "taken_desc" => "r.taken_at_local IS NULL, r.taken_at_local DESC, l.filename_key, p.id",
        "taken_asc" => "r.taken_at_local IS NULL, r.taken_at_local ASC, l.filename_key, p.id",
        "added_desc" => "p.created_at DESC, p.id DESC",
        "filename" => "l.filename_key, p.id",
        _ => return Err(AppError::invalid("วิธีเรียงไม่ถูกต้อง")),
    }
    .to_string())
}

/// ใส่ภาพตัวแทนให้บุคคลของรูปทั้งหน้า ถามครั้งเดียวต่อคน: ถ้าถามซ้ำทุกรูปที่มีเขา หน้าหนึ่งของคนที่มี 5,000 รูปใช้ 0.7 วินาที
pub(crate) fn fill_covers<'a>(conn: &Connection, people: impl Iterator<Item = &'a mut PersonRef>) -> Result<()> {
    let mut stmt = conn.prepare(&format!("SELECT {PERSON_COVER_SQL} FROM persons pe WHERE pe.id = ?1"))?;
    let mut covers: HashMap<String, Option<String>> = HashMap::new();
    for person in people {
        if !covers.contains_key(&person.id) {
            covers.insert(person.id.clone(), stmt.query_row([&person.id], |r| r.get(0))?);
        }
        *person = PersonRef::new(person.id.clone(), person.display_name.clone(), covers[&person.id].clone());
    }
    Ok(())
}

fn attach_people(conn: &Connection, items: &mut [PhotoResult]) -> Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    let marks = vec!["?"; items.len()].join(", ");
    let sql = format!(
        "SELECT DISTINCT v.revision_id, pe.id, pe.display_name
         FROM v_confirmed_all v JOIN persons pe ON pe.id = v.person_id
         WHERE v.revision_id IN ({marks}) ORDER BY pe.name_key, pe.id"
    );
    let mut by_rev: HashMap<String, Vec<PersonRef>> = HashMap::new();
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(items.iter().map(|i| i.revision_id.clone())), |r| {
        Ok((r.get::<_, String>(0)?, PersonRef::new(r.get(1)?, r.get(2)?, None)))
    })?;
    for row in rows {
        let (rev, person) = row?;
        by_rev.entry(rev).or_default().push(person);
    }
    fill_covers(conn, by_rev.values_mut().flatten())?;
    for item in items {
        item.confirmed_people = by_rev.remove(&item.revision_id).unwrap_or_default();
    }
    Ok(())
}

/// ใส่ว่าในรูปมีใครตามที่ AI จัดให้ (ไม่ใช่คำยืนยัน)
fn attach_suggested(conn: &Connection, items: &mut [PhotoResult]) -> Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    let marks = vec!["?"; items.len()].join(", ");
    let sql = format!(
        "SELECT m.revision_id, m.face_id, pe.id, pe.display_name
         FROM temp.ai_matches m JOIN persons pe ON pe.id = m.person_id
         WHERE m.revision_id IN ({marks}) ORDER BY pe.name_key, pe.id, m.face_id"
    );
    let mut by_rev: HashMap<String, Vec<SuggestedPerson>> = HashMap::new();
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(items.iter().map(|i| i.revision_id.clone())), |r| {
        Ok((
            r.get::<_, String>(0)?,
            SuggestedPerson { face_id: r.get(1)?, person: PersonRef::new(r.get(2)?, r.get(3)?, None) },
        ))
    })?;
    for row in rows {
        let (revision, suggested) = row?;
        by_rev.entry(revision).or_default().push(suggested);
    }
    fill_covers(conn, by_rev.values_mut().flatten().map(|s| &mut s.person))?;
    for item in items {
        item.suggested_people = by_rev.remove(&item.revision_id).unwrap_or_default();
    }
    Ok(())
}

/// ใส่ส่วนของรูปที่มีใบหน้า ให้ตารางรูปเลื่อนภาพย่อที่ถูกตัดตามใบหน้า — คำสั่งเดียวต่อหนึ่งหน้าของรายการ
/// (ไม่ถามทีละรูป) · รูปที่แต่งในแอปเท่านั้นที่ต้องอ่านค่าการตัด/หมุนเพิ่ม
fn attach_focus(conn: &Connection, items: &mut [PhotoResult]) -> Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    let marks = vec!["?"; items.len()].join(", ");
    let sql = format!(
        "SELECT photo_revision_id, bbox_x, bbox_y, bbox_w, bbox_h FROM faces
         WHERE photo_revision_id IN ({marks}) AND status = 'active'"
    );
    let mut by_rev: HashMap<String, Vec<faces::BBox>> = HashMap::new();
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(items.iter().map(|i| i.revision_id.clone())), |r| {
        Ok((r.get::<_, String>(0)?, faces::BBox { x: r.get(1)?, y: r.get(2)?, w: r.get(3)?, h: r.get(4)? }))
    })?;
    for row in rows {
        let (revision, bbox) = row?;
        by_rev.entry(revision).or_default().push(bbox);
    }
    for item in items {
        let (Some(boxes), Ok(width), Ok(height)) =
            (by_rev.remove(&item.revision_id), u32::try_from(item.width), u32::try_from(item.height))
        else {
            continue;
        };
        if width == 0 || height == 0 {
            continue;
        }
        let geometry = match item.edit_id {
            Some(_) => crate::edit::geometry_for_revision(conn, &item.revision_id)?,
            None => None,
        };
        item.focus = shown_focus(boxes, geometry.as_ref(), width, height);
    }
    Ok(())
}

pub fn query_photos(conn: &Connection, p: &SearchParams) -> Result<PhotoPage> {
    let f = build_filter(p)?;
    let progress = progress_filter_sql(p)?;
    let order = order_sql(p, &f)?;
    let limit = p.limit.unwrap_or(100).clamp(1, 200);
    let offset: i64 = p.cursor.as_deref().and_then(|c| c.parse().ok()).filter(|o| *o >= 0).unwrap_or(0);

    // ตัวเลขของขอบเขตนับก่อนกรองการแต่ง/การคัด: บอกได้ว่า "แต่งแล้ว X จาก Y" ขณะดูเฉพาะรูปที่ยังไม่แต่ง
    let coverage_sql = format!(
        "SELECT COUNT(*), COALESCE(SUM(r.thumbnail_status = 'ready'), 0), COALESCE(SUM(r.thumbnail_status = 'pending'), 0),
           COALESCE(SUM(r.thumbnail_status = 'failed'), 0), COALESCE(SUM(EXISTS (SELECT 1 {CONFIRMED_ON_PHOTO})), 0),
           COALESCE(SUM(r.face_status = 'done'), 0), COALESCE(SUM(r.face_status = 'not_analyzed'), 0),
           COALESCE(SUM(pe.edit_id IS NOT NULL), 0), COALESCE(SUM(pk.flag = 'pick'), 0), COALESCE(SUM(pk.flag = 'reject'), 0)
         {PHOTO_FROM}{}",
        f.sql
    );
    let coverage = conn.query_row(&coverage_sql, params_from_iter(f.args.iter()), |r| {
        Ok(Coverage {
            eligible_photos: r.get(0)?,
            thumbnails_ready: r.get(1)?,
            thumbnails_pending: r.get(2)?,
            thumbnails_failed: r.get(3)?,
            with_confirmed_people: r.get(4)?,
            faces_analyzed: r.get(5)?,
            faces_pending: r.get(6)?,
            edited: r.get(7)?,
            picked: r.get(8)?,
            rejected: r.get(9)?,
        })
    })?;

    let mut args = f.args.clone();
    args.push(Value::Integer(limit));
    args.push(Value::Integer(offset));
    let sql = format!(
        "SELECT {PHOTO_COLS} {PHOTO_FROM}{}{progress} ORDER BY {order} LIMIT ?{} OFFSET ?{}",
        f.sql,
        args.len() - 1,
        args.len()
    );
    let mut items: Vec<PhotoResult> =
        conn.prepare(&sql)?.query_map(params_from_iter(args), photo_from_row)?.collect::<rusqlite::Result<_>>()?;
    attach_people(conn, &mut items)?;
    attach_focus(conn, &mut items)?;
    if p.include_suggested {
        attach_suggested(conn, &mut items)?;
    }
    if let Some(token) = &p.face_search {
        let ids: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
        let mut found = crate::face_search::matches_for(conn, token, &ids)?;
        for item in &mut items {
            item.face_match = found.remove(&item.id);
        }
    }
    if let Some(person) = &p.rejected_person_id {
        let mut stmt = conn.prepare(&format!(
            "SELECT f.id FROM faces f JOIN face_rejections x ON x.face_id = f.id
             WHERE f.photo_revision_id = ?1 AND f.status = 'active' AND x.person_id = ?2 AND {REJECTION_OPEN} ORDER BY f.id"
        ))?;
        for item in &mut items {
            item.rejected_faces =
                stmt.query_map(params![item.revision_id, person], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        }
    }

    // จำนวนของรายการ (หลังกรองการแต่ง/การคัด) — ใช้แบ่งหน้า
    let total = if progress.is_empty() {
        coverage.eligible_photos
    } else {
        conn.query_row(
            &format!("SELECT COUNT(*) {PHOTO_FROM}{}{progress}", f.sql),
            params_from_iter(f.args.iter()),
            |r| r.get(0),
        )?
    };
    let next = offset + items.len() as i64;
    Ok(PhotoPage {
        next_cursor: (next < total && !items.is_empty()).then(|| next.to_string()),
        items,
        total,
        coverage,
        data_revision: db::data_revision(conn)?,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionSnapshot {
    pub selection_token: String,
    pub count: i64,
    pub data_revision: i64,
}

/// "เลือกผลค้นหาทั้งหมด": แช่แข็ง photo ID + revision ของผลทั้งหมด ณ ตอนนี้ (Blueprint 11.5)
/// รูปที่สแกนเพิ่มภายหลังจะไม่เข้าชุดนี้เอง
pub fn create_selection(app: &App, p: &SearchParams) -> Result<SelectionSnapshot> {
    if p.include_suggested || p.face_search.is_some() {
        crate::review::ensure_matches(app)?;
    }
    let f = build_filter(p)?;
    let progress = progress_filter_sql(p)?;
    let order = order_sql(p, &f)?;
    let mut conn = app.db();
    let tx = conn.transaction()?;
    let token = util::new_id();
    let revision = db::data_revision(&tx)?;
    tx.execute(
        "DELETE FROM selections WHERE created_at < ?1",
        [(time::OffsetDateTime::now_utc() - time::Duration::days(2))
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default()],
    )?;
    tx.execute(
        "INSERT INTO selections(token, data_revision, created_at) VALUES (?1, ?2, ?3)",
        params![token, revision, util::now()],
    )?;
    let mut args = f.args.clone();
    args.push(Value::Text(token.clone()));
    let sql = format!(
        "INSERT INTO selection_items(token, ord, photo_id, revision_id)
         SELECT ?{}, ROW_NUMBER() OVER (ORDER BY {order}), p.id, r.id {PHOTO_FROM}{}{progress}",
        args.len(),
        f.sql
    );
    let count = tx.execute(&sql, params_from_iter(args))? as i64;
    tx.commit()?;
    Ok(SelectionSnapshot { selection_token: token, count, data_revision: revision })
}

pub fn get_photo_details(app: &App, photo_id: &str) -> Result<PhotoDetails> {
    crate::pair::ensure_start(app, photo_id)?;
    let conn = &app.db();
    let sql = format!("SELECT {PHOTO_COLS} {PHOTO_FROM} AND p.id = ?1");
    let (photo, path, file_size, event_date, decode_error) = conn
        .query_row(&sql, [photo_id], |r| {
            Ok((
                photo_from_row(r)?,
                r.get::<_, String>(11)?,
                r.get::<_, i64>(12)?,
                r.get::<_, Option<String>>(13)?,
                r.get::<_, Option<String>>(14)?,
            ))
        })
        .optional()?
        .ok_or_else(|| AppError::not_found("รูป"))?;
    let mut one = [photo];
    attach_people(conn, &mut one)?;
    let [photo] = one;
    let faces = faces::for_revision_with_suggestions(app, conn, &photo.revision_id)?;
    let original_available = Path::new(&path).is_file();
    let edit = crate::edit::load(conn, &photo.id)?.map(|stored| {
        let (width, height) =
            crate::edit::Geometry::new(photo.width.max(0) as u32, photo.height.max(0) as u32, &stored.settings)
                .output_size();
        PhotoEdit { settings: stored.settings, width, height }
    });
    let sha: Option<String> =
        conn.query_row("SELECT sha256 FROM photo_revisions WHERE id = ?1", [&photo.revision_id], |r| r.get(0))?;
    let ai_origin = match sha {
        Some(sha) => crate::assistant::generate::origin(conn, &sha)?,
        None => None,
    };
    let raw_pair_info = match &photo.raw_pair {
        Some(filename) => Some(raw_pair_info(conn, &photo.id, filename, edit.as_ref().map(|e| &e.settings))?),
        None => None,
    };
    let raw_start = photo.raw.then(crate::raw::start_settings);
    let event_kind: String =
        conn.query_row("SELECT kind FROM events WHERE id = ?1", [&photo.event_id], |r| r.get(0))?;
    Ok(PhotoDetails {
        event_kind: EventKind::from_db(&event_kind),
        photo,
        path,
        file_size,
        event_date,
        original_available,
        decode_error,
        faces,
        edit,
        ai_origin,
        raw_pair_info,
        raw_start,
    })
}

fn raw_pair_info(
    conn: &Connection,
    photo_id: &str,
    filename: &str,
    stored: Option<&crate::edit::EditSettings>,
) -> Result<RawPairInfo> {
    let lightroom = crate::pair::load(conn, photo_id)?.is_some_and(|p| p.lightroom.is_some());
    let mut info = RawPairInfo {
        filename: filename.to_string(),
        lightroom,
        edit_from_raw: false,
        start: None,
        unsupported: vec![],
        problem: None,
    };
    // การแต่งเดิมที่ทำกับ JPEG ยังเป็นของ JPEG (ค่าเดิมมีความหมายเท่าเดิม) จนกว่าจะกลับเป็นต้นฉบับ
    if stored.is_some_and(|s| !s.from_raw) {
        info.problem = Some("รูปนี้แต่งไว้จาก JPEG ก่อนพบไฟล์ RAW คู่ — กลับเป็นต้นฉบับแล้วแต่งใหม่เพื่อแต่งจาก RAW".into());
        return Ok(info);
    }
    match crate::pair::raw_edit(conn, photo_id)? {
        crate::pair::RawEdit::Ready(base) => {
            info.edit_from_raw = true;
            info.start = Some(base.start.clone());
            info.unsupported = base.unsupported.clone();
        }
        crate::pair::RawEdit::Unusable(why) => {
            // แต่งจาก RAW ไว้แล้วแต่ตอนนี้ไฟล์ไม่พร้อม: ยังต้องแต่งจาก RAW (หน้าแต่งภาพบอกเหตุผล)
            info.edit_from_raw = stored.is_some();
            info.problem = Some(why);
        }
        crate::pair::RawEdit::None => {}
    }
    Ok(info)
}

/// ตำแหน่งไฟล์ต้นฉบับของรูป (ใช้ภายใน Rust เท่านั้น; UI ส่งมาแค่ ID)
pub fn photo_path(conn: &Connection, photo_id: &str) -> Result<String> {
    conn.query_row("SELECT os_path FROM photo_locations WHERE photo_id = ?1", [photo_id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| AppError::not_found("รูป"))
}

pub fn event_folder(conn: &Connection, event_id: &str) -> Result<String> {
    conn.query_row(
        "SELECT folder_path FROM event_source_bindings WHERE event_id = ?1 AND active = 1 LIMIT 1",
        [event_id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| AppError::not_found("กิจกรรม"))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchSuggestions {
    pub people: Vec<PersonSummary>,
    pub events: Vec<EventSummary>,
    pub files: Vec<PhotoResult>,
}

/// คำแนะนำของช่องค้นหารวม แยกกลุ่ม บุคคล / กิจกรรม / ชื่อไฟล์ (Blueprint 11.1)
pub fn suggestions(conn: &Connection, text: &str, limit: Option<i64>) -> Result<SearchSuggestions> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(SearchSuggestions { people: vec![], events: vec![], files: vec![] });
    }
    let n = limit.unwrap_or(6).clamp(1, 20) as usize;
    let mut people = people::list(conn, &people::ListArgs { text: Some(text.to_string()), ..Default::default() })?;
    people.truncate(n);
    let mut events = list_events(conn, EventKind::Event, Some(text), false)?;
    events.truncate(n);
    let sql = format!("SELECT {PHOTO_COLS} {PHOTO_FROM} AND e.kind = 'event' AND l.filename_key LIKE ?1 ESCAPE '\\' ORDER BY l.filename_key, p.id LIMIT ?2");
    let files = conn
        .prepare(&sql)?
        .query_map(params![util::like_pattern(text), n as i64], photo_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(SearchSuggestions { people, events, files })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// อ่านผิดลำดับแล้วผลยังถูก แค่ช้าลงตามจำนวนใบหน้าของคนนั้น เทสต์อื่นจึงจับไม่ได้ — นับขั้นที่ SQLite ทำจริง ไม่ใช่เวลา
    #[test]
    fn person_filter_does_not_read_every_face_of_the_person_for_each_photo() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("../migrations/0001_init.sql")).unwrap();
        conn.execute_batch(include_str!("../migrations/0002_faces.sql")).unwrap();
        // คนเดียวอยู่ในรูปทั้ง 2,000 รูป รูปละหนึ่งใบหน้า ยืนยันแล้วทุกใบ
        conn.execute_batch(
            "PRAGMA foreign_keys = OFF;
             CREATE TEMP TABLE n AS WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM c WHERE i < 2000) SELECT i FROM c;
             INSERT INTO events(id, title, title_key, created_at) VALUES ('e', 'e', 'e', 'x');
             INSERT INTO persons(id, display_name, name_key, created_at) VALUES ('x', 'x', 'x', 'x');
             INSERT INTO photos(id, current_revision_id, created_at) SELECT 'p' || i, 'r' || i, 'x' FROM n;
             INSERT INTO photo_revisions(id, photo_id, size, mtime_ns, created_at) SELECT 'r' || i, 'p' || i, 1, 1, 'x' FROM n;
             INSERT INTO event_photos(event_id, photo_id) SELECT 'e', 'p' || i FROM n;
             INSERT INTO faces(id, photo_revision_id, bbox_x, bbox_y, bbox_w, bbox_h, origin, created_at)
               SELECT 'f' || i, 'r' || i, 0, 0, 1, 1, 'manual', 'x' FROM n;
             INSERT INTO face_assignments(id, face_id, person_id, decision_origin, operation_id, confirmed_at)
               SELECT 'a' || i, 'f' || i, 'x', 'user', 'o', 'x' FROM n;",
        )
        .unwrap();
        let mut stmt = conn
            .prepare(&format!(
                "SELECT r.id FROM photo_revisions r WHERE EXISTS (SELECT 1 {CONFIRMED_ON_PHOTO} AND a.person_id IN ('x'))"
            ))
            .unwrap();
        assert_eq!(stmt.query_map([], |_| Ok(())).unwrap().count(), 2000);
        let steps = stmt.get_status(rusqlite::StatementStatus::VmStep) / 2000;
        assert!(steps < 200, "{steps} ขั้นต่อรูป");
    }
}
