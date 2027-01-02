//! เปิดฐานข้อมูลคลังและทำ schema migration (Blueprint 8.4)

use crate::error::{AppError, Result};
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

/// "PURI" — ใช้แยกไฟล์คลังของเราออกจาก SQLite อื่น (เช่นฐานของรุ่น Python)
pub const APPLICATION_ID: i64 = 0x5055_5249;

const MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("../migrations/0001_init.sql")),
    (2, include_str!("../migrations/0002_faces.sql")),
    (3, include_str!("../migrations/0003_export_resize.sql")),
    (4, include_str!("../migrations/0004_shrink_originals.sql")),
    (5, include_str!("../migrations/0005_watermarks.sql")),
    (6, include_str!("../migrations/0006_photo_edits.sql")),
    (7, include_str!("../migrations/0007_edit_presets.sql")),
    (8, include_str!("../migrations/0008_ai_images.sql")),
    (9, include_str!("../migrations/0009_raw.sql")),
    (10, include_str!("../migrations/0010_raw_pairs.sql")),
    (11, include_str!("../migrations/0011_photo_picks.sql")),
    (12, include_str!("../migrations/0012_ai_cull_preset_masks.sql")),
    (13, include_str!("../migrations/0013_event_tags.sql")),
    (14, include_str!("../migrations/0014_cull_eyes.sql")),
    (15, include_str!("../migrations/0015_edit_jobs.sql")),
];

pub fn latest_version() -> i64 {
    MIGRATIONS.last().map(|m| m.0).unwrap_or(0)
}

fn configure(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(std::time::Duration::from_secs(15))?;
    let fk: i64 = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
    if fk != 1 {
        return Err(AppError::internal("เปิดการบังคับ foreign key ไม่สำเร็จ"));
    }
    // ใบหน้าที่ยังไม่มีคำยืนยัน → บุคคลที่ AI จัดให้ (review::ensure_matches เติม): คำนวณใหม่ได้เสมอ จึงไม่เก็บลงไฟล์คลัง
    // in_job = ใบหน้าบนรูปของงานแต่งภาพ: แสดงบนรูปนั้นได้ แต่ไม่นับเป็นรูปของบุคคล (DECISIONS ข้อ 102)
    conn.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS ai_matches (
           face_id TEXT PRIMARY KEY, person_id TEXT NOT NULL, revision_id TEXT NOT NULL,
           in_job INTEGER NOT NULL DEFAULT 0) WITHOUT ROWID;
         CREATE INDEX IF NOT EXISTS temp.ix_ai_matches_revision ON ai_matches(revision_id, person_id);
         CREATE INDEX IF NOT EXISTS temp.ix_ai_matches_person ON ai_matches(person_id, revision_id);",
    )?;
    // กิจกรรมในคลังที่โฟลเดอร์เปิดไม่ได้ตอนนี้ (ไดรฟ์ไม่ได้ต่อ หรือผู้ใช้เก็บไว้ทั้งที่โฟลเดอร์ไม่อยู่ — availability::sync เติม):
    // เป็นสภาพของเครื่อง ณ ตอนนี้ ไม่ใช่ข้อมูลของคลัง จึงไม่เก็บลงไฟล์คลัง · คิวตรวจสอบใบหน้าไม่แสดงใบหน้าของกิจกรรมเหล่านี้
    conn.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS unavailable_events (event_id TEXT PRIMARY KEY) WITHOUT ROWID;",
    )?;
    // ผลของ "ค้นด้วยใบหน้า" ไม่กี่ครั้งล่าสุด (face_search::run เติมและทิ้งชุดเก่า): token ของการค้น + รูป → ใบหน้าที่คล้ายตัวอย่างที่สุด
    // อยู่แค่ระหว่างเปิดแอป
    conn.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS face_hits (
           token TEXT NOT NULL, photo_id TEXT NOT NULL, revision_id TEXT NOT NULL,
           face_id TEXT NOT NULL, score REAL NOT NULL, PRIMARY KEY (token, photo_id)) WITHOUT ROWID;",
    )?;
    Ok(())
}

/// เปิดการเชื่อมต่อเพิ่ม (เช่นของ worker) กับคลังที่ migrate แล้ว
pub fn connect(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    configure(&conn)?;
    Ok(conn)
}

/// เปิดหรือสร้างคลัง: ไม่เขียนทับไฟล์ที่ไม่ใช่คลังของเรา และไม่ลด schema ของคลังที่ใหม่กว่า
pub fn open_library(path: &Path) -> Result<Connection> {
    let existed = path.exists();
    if existed {
        // ตรวจแบบอ่านอย่างเดียวก่อน จะได้ไม่แตะไฟล์ที่ผู้ใช้เลือกผิด
        let ro = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let app_id: i64 = ro.query_row("PRAGMA application_id", [], |r| r.get(0))?;
        let version: i64 = ro.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let tables: i64 = ro.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'", [], |r| r.get(0))?;
        if tables > 0 && app_id != APPLICATION_ID {
            return Err(AppError::new("DATABASE_CORRUPT", "ไฟล์นี้ไม่ใช่คลังของ Puri Photo Search 2 จึงไม่เปิดและไม่แก้ไขไฟล์"));
        }
        if version > latest_version() {
            return Err(AppError::new("LIBRARY_TOO_NEW", "คลังนี้สร้างด้วยแอปรุ่นใหม่กว่า กรุณาอัปเดตแอปก่อนเปิด"));
        }
    }
    let mut conn = Connection::open(path)?;
    configure(&conn)?;
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if existed && version > 0 && version < latest_version() {
        // เก็บคลังก่อนเปลี่ยน schema: ถ้าเก็บไม่ได้ ไม่อัปเกรด (เปิดด้วยแอปรุ่นเดิมได้ต่อ)
        crate::backup::before_upgrade(path, version).map_err(|e| {
            AppError::internal(format!("สำรองคลังก่อนอัปเกรดไม่สำเร็จ จึงยังไม่เปิดคลัง ตรวจพื้นที่ดิสก์แล้วลองใหม่ ({})", e.message))
        })?;
    }
    // migration ที่สร้างตารางใหม่แทนของเดิมต้องปิด foreign keys ชั่วคราว (ทำได้เฉพาะนอก transaction)
    // แล้วตรวจความสมบูรณ์ด้วย foreign_key_check หลังเปิดกลับ
    conn.pragma_update(None, "foreign_keys", "OFF")?;
    for (v, sql) in MIGRATIONS {
        if *v > version {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", v)?;
            tx.commit()?;
        }
    }
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "application_id", APPLICATION_ID)?;
    let violations: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r.get(0))?;
    if violations > 0 {
        return Err(AppError::new("DATABASE_CORRUPT", "พบความสัมพันธ์ของข้อมูลในคลังไม่สมบูรณ์ กรุณากู้จากชุดสำรอง"));
    }
    if !existed || meta_get(&conn, "library_id")?.is_none() {
        meta_set(&conn, "library_id", &crate::util::new_id())?;
        meta_set(&conn, "name", "คลังภาพของฉัน")?;
        meta_set(&conn, "created_at", &crate::util::now())?;
        meta_set(&conn, "data_revision", "1")?;
    }
    Ok(conn)
}

pub fn meta_get(conn: &Connection, key: &str) -> Result<Option<String>> {
    use rusqlite::OptionalExtension;
    Ok(conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()?)
}

pub fn meta_set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

pub fn data_revision(conn: &Connection) -> Result<i64> {
    Ok(meta_get(conn, "data_revision")?.and_then(|v| v.parse().ok()).unwrap_or(1))
}

/// เรียกภายใน transaction ที่แก้ข้อมูล เพื่อให้ UI รู้ว่า cache เก่าแล้ว
pub fn bump_revision(conn: &Connection) -> Result<i64> {
    conn.execute("UPDATE meta SET value = CAST(value AS INTEGER) + 1 WHERE key = 'data_revision'", [])?;
    data_revision(conn)
}

/// ตัวนับที่เพิ่มเมื่อใบหน้า เวกเตอร์ คำยืนยัน หรือคำปฏิเสธเปลี่ยน — ใช้ทำให้ผลจัดกลุ่ม/ข้อเสนอที่ cache ไว้หมดอายุ
pub fn identity_revision(conn: &Connection) -> Result<i64> {
    Ok(meta_get(conn, "identity_revision")?.and_then(|v| v.parse().ok()).unwrap_or(1))
}

fn bump_meta(conn: &Connection, key: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO meta(key, value) VALUES (?1, '2')
         ON CONFLICT(key) DO UPDATE SET value = CAST(value AS INTEGER) + 1",
        [key],
    )?;
    Ok(())
}

/// มีใบหน้าหรือเวกเตอร์ใหม่ (ความคืบหน้าของการวิเคราะห์): คิวตรวจสอบรอบถัดไปต้องคิดใหม่
/// แต่รายการที่ผู้ใช้เปิดดูอยู่ยังใช้ได้ — ไม่มีใบไหนในนั้นเปลี่ยนสถานะ
pub fn bump_identity(conn: &Connection) -> Result<()> {
    bump_meta(conn, "identity_revision")
}

/// ตัวนับเฉพาะ "การตัดสิน": ยืนยัน เพิกถอน ปฏิเสธข้อเสนอ ไม่ใช่ใบหน้า เก็บ/คืนบุคคล
/// รายการตรวจสอบที่ออกไปก่อนค่านี้เปลี่ยนถือว่าเก่า (`PREVIEW_STALE`)
pub fn decision_revision(conn: &Connection) -> Result<i64> {
    Ok(meta_get(conn, "decision_revision")?.and_then(|v| v.parse().ok()).unwrap_or(1))
}

pub fn bump_decision(conn: &Connection) -> Result<()> {
    bump_meta(conn, "decision_revision")?;
    bump_identity(conn)
}
