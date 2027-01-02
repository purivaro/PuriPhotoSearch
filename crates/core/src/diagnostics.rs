//! S22 ข้อมูลวินิจฉัย: รายงานสั้น ๆ ที่ผู้ใช้เปิดดูก่อน แล้วเลือกบันทึกเป็นไฟล์ในเครื่องเอง (Blueprint S22, 13.5)
//!
//! ใส่เฉพาะรายการที่อนุญาต คือ รุ่น สถานะ รหัสข้อผิดพลาด และจำนวน ไม่นำข้อความอิสระของคลังมาตัดคำทีหลัง
//! ข้อมูลเหล่านี้จึงไม่มีในรายงานเลย: ชื่อบุคคล ชื่อเล่น ชื่อกลุ่ม ชื่อคลัง ชื่อกิจกรรม ชื่องาน ชื่อไฟล์
//! ที่อยู่โฟลเดอร์ (รวมที่เก็บคลังซึ่งมีชื่อผู้ใช้เครื่อง) และข้อความแจ้งข้อผิดพลาด (มักมี path ของไฟล์)
//! แอปไม่ส่งรายงานไปที่ใด: บันทึกลงโฟลเดอร์ที่ผู้ใช้เลือกเท่านั้น และไม่เขียนทับไฟล์เดิม

use crate::error::{AppError, Result};
use crate::{ai, db, platform, util, App};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use time::{format_description::well_known::Rfc3339, macros::format_description, Duration, OffsetDateTime};

/// จำนวนงานล่าสุดที่ใส่ในรายงาน
const RECENT_JOBS: i64 = 20;

/// รุ่นปัจจุบันของรูปที่ยังอยู่ในคลัง (ไม่นับรุ่นเก่าของไฟล์ที่ถูกแก้)
const CURRENT: &str =
    "FROM photo_revisions r JOIN photos p ON p.current_revision_id = r.id AND p.catalog_state = 'active'";

/// สิ่งที่ไม่อยู่ในรายงาน (แสดงในหน้าตรวจก่อนบันทึก และเขียนไว้หัวไฟล์)
pub const EXCLUDED: &[&str] = &[
    "รูป ภาพย่อ และภาพใบหน้า",
    "ข้อมูลใบหน้า (embedding)",
    "ชื่อบุคคล ชื่อเล่น และชื่อกลุ่ม",
    "ชื่อคลัง ชื่อกิจกรรม และชื่องาน",
    "ชื่อไฟล์และที่อยู่โฟลเดอร์ทุกแห่ง",
    "ข้อความแจ้งข้อผิดพลาด (มักมีชื่อไฟล์หรือที่อยู่โฟลเดอร์) — มีแต่รหัส",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub title: &'static str,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub preview_id: String,
    pub generated_at: String,
    pub sections: Vec<Section>,
    pub excluded: &'static [&'static str],
    /// เนื้อหาไฟล์ตรงตามที่จะบันทึก (ตัวอักษรเดียวกันทุกตัว)
    pub text: String,
    pub file_name: String,
}

/// รายงานล่าสุดที่ผู้ใช้เปิดดู: บันทึกได้เฉพาะฉบับนี้ ไม่สร้างใหม่ตอนบันทึก
pub(crate) struct Stored {
    id: String,
    text: String,
    file_name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportArgs {
    pub preview_id: String,
    pub folder: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub path: String,
}

fn row(label: &str, value: impl Into<String>) -> Row {
    Row { label: label.to_string(), value: value.into() }
}

fn count(conn: &Connection, sql: &str) -> Result<i64> {
    Ok(conn.query_row(sql, [], |r| r.get(0))?)
}

pub fn preview(app: &App) -> Result<Preview> {
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    let generated_at = now.format(&Rfc3339).map_err(AppError::internal)?;
    let stamp =
        now.format(format_description!("[year][month][day]-[hour][minute][second]")).map_err(AppError::internal)?;
    let file_name = format!("PuriPhotoSearch-diagnostics-{stamp}.txt");

    let face = ai::status(app)?;
    let spec = app.ai.spec();
    let sections = {
        let conn = app.db();
        vec![
            app_section(&conn)?,
            machine_section(),
            Section {
                title: "ตัววิเคราะห์ใบหน้า",
                rows: vec![
                    row("สถานะ", face.state),
                    row("พร้อมใช้", if face.available { "ใช่" } else { "ไม่" }),
                    row("โมเดล", spec.map_or("ไม่มีในรุ่นนี้", |s| s.id)),
                    row("ชุดเวกเตอร์", spec.map_or("—", |s| s.space)),
                ],
            },
            library_section(&conn, app)?,
            jobs_section(&conn)?,
            errors_section(&conn, now)?,
        ]
    };

    let text = render(&generated_at, &sections);
    let preview_id = util::new_id();
    *app.diagnostics.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(Stored { id: preview_id.clone(), text: text.clone(), file_name: file_name.clone() });
    Ok(Preview { preview_id, generated_at, sections, excluded: EXCLUDED, text, file_name })
}

fn app_section(conn: &Connection) -> Result<Section> {
    let library_version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    Ok(Section {
        title: "แอป",
        rows: vec![
            row("รุ่นแอป", env!("CARGO_PKG_VERSION")),
            row("ชนิด build", if cfg!(debug_assertions) { "debug (สำหรับพัฒนา)" } else { "release" }),
            row("รุ่นฐานข้อมูลที่แอปนี้ใช้", db::latest_version().to_string()),
            row("รุ่นฐานข้อมูลของคลัง", library_version.to_string()),
        ],
    })
}

fn machine_section() -> Section {
    let threads = std::thread::available_parallelism().map(|n| n.get().to_string()).unwrap_or_else(|_| "ไม่ทราบ".into());
    Section {
        title: "เครื่อง",
        rows: vec![
            row("ระบบ", std::env::consts::OS),
            row("รุ่นระบบ", platform::os_version().unwrap_or_else(|| "ไม่ทราบ".into())),
            row("สถาปัตยกรรม", std::env::consts::ARCH),
            row("จำนวนเธรดของ CPU", threads),
        ],
    }
}

fn library_section(conn: &Connection, app: &App) -> Result<Section> {
    // ตรวจว่าโฟลเดอร์ต้นทางยังเปิดได้ไหม โดยไม่ใส่ path ลงรายงาน
    let roots: Vec<String> = conn
        .prepare("SELECT root_path FROM sources WHERE catalog_state = 'active'")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let unavailable = roots.iter().filter(|p| !Path::new(p).is_dir()).count();
    let db_bytes: u64 = ["", "-wal"]
        .iter()
        .filter_map(|suffix| {
            let mut p = app.db_path.clone().into_os_string();
            p.push(suffix);
            std::fs::metadata(PathBuf::from(p)).ok().map(|m| m.len())
        })
        .sum();
    let faces_by_status: Vec<(String, i64)> = conn
        .prepare(&format!("SELECT r.face_status, COUNT(*) {CURRENT} GROUP BY r.face_status ORDER BY r.face_status"))?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let face_status = if faces_by_status.is_empty() {
        "—".to_string()
    } else {
        faces_by_status.iter().map(|(s, n)| format!("{s} {n}")).collect::<Vec<_>>().join(" · ")
    };
    Ok(Section {
        title: "คลัง (จำนวนเท่านั้น)",
        rows: vec![
            row(
                "กิจกรรม",
                count(conn, "SELECT COUNT(*) FROM events WHERE catalog_state = 'active' AND kind = 'event'")?
                    .to_string(),
            ),
            row(
                "งานแต่งภาพ",
                count(conn, "SELECT COUNT(*) FROM events WHERE catalog_state = 'active' AND kind = 'edit'")?
                    .to_string(),
            ),
            row(
                "กิจกรรมที่นำออกไว้",
                count(conn, "SELECT COUNT(*) FROM events WHERE catalog_state <> 'active'")?.to_string(),
            ),
            row("โฟลเดอร์ต้นทาง", roots.len().to_string()),
            row("โฟลเดอร์ต้นทางที่เปิดไม่ได้ตอนนี้", unavailable.to_string()),
            row("รูป", count(conn, "SELECT COUNT(*) FROM photos WHERE catalog_state = 'active'")?.to_string()),
            row(
                "รูปที่ภาพย่อยังไม่พร้อม",
                count(conn, &format!("SELECT COUNT(*) {CURRENT} WHERE r.thumbnail_status = 'pending'"))?.to_string(),
            ),
            row(
                "รูปที่อ่านไม่ได้",
                count(conn, &format!("SELECT COUNT(*) {CURRENT} WHERE r.thumbnail_status = 'failed'"))?.to_string(),
            ),
            row("สถานะวิเคราะห์ใบหน้าของรูป", face_status),
            row("ใบหน้า", count(conn, "SELECT COUNT(*) FROM faces WHERE status = 'active'")?.to_string()),
            row("ข้อมูลใบหน้า (embedding)", count(conn, "SELECT COUNT(*) FROM face_embeddings")?.to_string()),
            row("บุคคล", count(conn, "SELECT COUNT(*) FROM persons WHERE catalog_state = 'active'")?.to_string()),
            row("กลุ่ม", count(conn, "SELECT COUNT(*) FROM groups")?.to_string()),
            row("ขนาดไฟล์คลัง", format_bytes(db_bytes)),
        ],
    })
}

fn jobs_section(conn: &Connection) -> Result<Section> {
    // ไม่อ่าน title (มีชื่อกิจกรรม) และ blocked_reason (ข้อความผิดพลาดดิบ) — บอกแค่ว่ามีข้อความแจ้งเหตุไหม
    let jobs: Vec<(String, Row)> = conn
        .prepare(
            "SELECT id, kind, state, stage, total, done, failed, skipped, recovered, blocked_reason IS NOT NULL,
                    created_at, finished_at
             FROM jobs ORDER BY created_at DESC, id DESC LIMIT ?1",
        )?
        .query_map([RECENT_JOBS], |r| {
            let (kind, state, stage): (String, String, String) = (r.get(1)?, r.get(2)?, r.get(3)?);
            let (total, done, failed, skipped): (i64, i64, i64, i64) = (r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?);
            let created: String = r.get(10)?;
            let mut value = format!("{state} · ขั้น {stage} · ทั้งหมด {total} สำเร็จ {done} ไม่สำเร็จ {failed} ข้าม {skipped}");
            if r.get::<_, bool>(8)? {
                value.push_str(" · กลับมาทำต่อหลังแอปปิด");
            }
            if r.get::<_, bool>(9)? {
                value.push_str(" · มีข้อความแจ้งเหตุ (ไม่ใส่ในรายงาน)");
            }
            if let Some(finished) = r.get::<_, Option<String>>(11)? {
                value.push_str(&format!(" · จบ {finished}"));
            }
            Ok((r.get(0)?, Row { label: format!("{kind} · เริ่ม {created}"), value }))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut codes_of =
        conn.prepare("SELECT code, COUNT(*) FROM job_errors WHERE job_id = ?1 GROUP BY code ORDER BY 2 DESC, 1")?;
    let mut rows = Vec::with_capacity(jobs.len());
    for (id, mut job) in jobs {
        let codes: Vec<String> = codes_of
            .query_map([&id], |r| Ok(format!("{}×{}", r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        if !codes.is_empty() {
            job.value.push_str(&format!(" · รหัส {}", codes.join(", ")));
        }
        rows.push(job);
    }
    if rows.is_empty() {
        rows.push(row("งาน", "ยังไม่มีงาน"));
    }
    Ok(Section { title: "งานล่าสุด", rows })
}

fn errors_section(conn: &Connection, now: OffsetDateTime) -> Result<Section> {
    // เวลาในฐานเป็น RFC3339 แบบ UTC ทั้งหมด จึงเทียบเป็นข้อความได้
    let since =
        (now.to_offset(time::UtcOffset::UTC) - Duration::days(30)).format(&Rfc3339).map_err(AppError::internal)?;
    let rows: Vec<Row> = conn
        .prepare("SELECT code, COUNT(*) FROM job_errors WHERE created_at >= ?1 GROUP BY code ORDER BY 2 DESC, 1")?
        .query_map([&since], |r| {
            Ok(Row { label: r.get(0)?, value: format!("{} ครั้ง", r.get::<_, i64>(1)?) })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Section {
        title: "รหัสข้อผิดพลาด 30 วันล่าสุด",
        rows: if rows.is_empty() { vec![row("ข้อผิดพลาด", "ไม่มี")] } else { rows },
    })
}

fn format_bytes(n: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    if n as f64 >= 1024.0 * MB {
        format!("{:.1} GB", n as f64 / (1024.0 * MB))
    } else {
        format!("{:.1} MB", n as f64 / MB)
    }
}

fn render(generated_at: &str, sections: &[Section]) -> String {
    let mut out = String::new();
    out.push_str("Puri Photo Search — ข้อมูลวินิจฉัย\n");
    out.push_str(&format!("สร้างเมื่อ {generated_at}\n"));
    out.push_str("ไฟล์นี้สร้างในเครื่อง แอปไม่ได้ส่งไปที่ใด ส่งให้ผู้ช่วยเหลือเองเมื่อต้องการ\n");
    out.push_str("ไม่มีในรายงานนี้:\n");
    for item in EXCLUDED {
        out.push_str(&format!("  - {item}\n"));
    }
    for section in sections {
        out.push_str(&format!("\n[{}]\n", section.title));
        for r in &section.rows {
            out.push_str(&format!("{}: {}\n", r.label, r.value));
        }
    }
    out
}

/// บันทึกรายงานฉบับที่ผู้ใช้เปิดดูล่าสุดลงโฟลเดอร์ที่เลือก: ตัวอักษรตรงกับที่แสดงทุกตัว ไม่เขียนทับไฟล์เดิม
pub fn export(app: &App, args: ExportArgs) -> Result<Saved> {
    let (text, file_name) = {
        let stored = app.diagnostics.lock().unwrap_or_else(|e| e.into_inner());
        match stored.as_ref() {
            Some(s) if s.id == args.preview_id => (s.text.clone(), s.file_name.clone()),
            _ => {
                return Err(AppError::new(
                    "PREVIEW_STALE",
                    "รายงานนี้ไม่ใช่ฉบับล่าสุดแล้ว กรุณาสร้างรายงานใหม่แล้วตรวจอีกครั้งก่อนบันทึก",
                ))
            }
        }
    };
    let folder = Path::new(&args.folder);
    if !folder.is_dir() {
        return Err(AppError::invalid("ไม่พบโฟลเดอร์ที่เลือก กรุณาเลือกโฟลเดอร์ใหม่"));
    }
    let path = folder.join(&file_name);
    let mut file = match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(AppError::invalid(format!(
                "มีไฟล์ชื่อ {file_name} ในโฟลเดอร์นี้แล้ว แอปไม่เขียนทับ กรุณาสร้างรายงานใหม่หรือเลือกโฟลเดอร์อื่น"
            )))
        }
        Err(e) => return Err(e.into()),
    };
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    Ok(Saved { path: path.to_string_lossy().into_owned() })
}
