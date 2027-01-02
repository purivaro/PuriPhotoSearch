//! ส่งออกเป็นกิจกรรม (DECISIONS ข้อ 104): งานแต่งภาพ → โฟลเดอร์ใหม่ในโฟลเดอร์ปี เช่น `Photos/2570/700101 ตักบาตร` → กิจกรรมในคลัง
//!
//! ใช้ตัวส่งออกเดียวกับการส่งออกสำเนา ([`crate::export`]) ต่างกันที่ปลายทางอยู่ในคลังได้ และจบแล้วได้กิจกรรมทันที
//! ส่งออกซ้ำไปโฟลเดอร์เดิมได้: ทำเฉพาะรูปที่ยังไม่ได้ส่งออกหรือแต่งเพิ่ม ไม่เขียนทับไฟล์เดิม · ไม่ย้ายหรือลบไฟล์ของงานแต่งภาพ

use crate::catalog::{self, EventKind};
use crate::edit::{self, EditSettings};
use crate::error::{AppError, Result};
use crate::export::{self, ExportPlan, Group, Options, SourceFolders, SourceRow, ROW};
use crate::import::{self, NewEvent};
use crate::jobs::{self, JobCtx};
use crate::{db, event_root, util, App};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// ความยาวชื่อโฟลเดอร์ที่แอปสร้าง (ชื่อกิจกรรมภาษาไทยยาวกว่าชื่อคน)
const MAX_FOLDER: usize = 120;

/// กิจกรรมที่งานส่งออกนี้จะสร้างหรือเพิ่มรูปลงไป (เก็บใน `export_runs.event_target`)
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    /// งานแต่งภาพที่ส่งออก
    pub job_id: String,
    pub title: String,
    pub date: Option<String>,
    pub date_source: String,
    /// โฟลเดอร์ของกิจกรรม
    pub folder: String,
    /// กิจกรรมที่ได้ (เติมเมื่อส่งออกเสร็จ)
    #[serde(default)]
    pub event_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventRef {
    pub id: String,
    pub title: String,
}

/// ส่วนของแผนที่เกี่ยวกับกิจกรรม
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventPlan {
    pub title: String,
    pub date: Option<String>,
    /// โฟลเดอร์นี้เป็นกิจกรรมอยู่แล้ว: เพิ่มรูปลงไป ไม่สร้างใหม่
    pub existing: Option<EventRef>,
    /// รูปที่ส่งออกไปโฟลเดอร์นี้แล้วและไม่ได้แต่งเพิ่ม (ไม่อยู่ในแผน)
    pub already_exported: usize,
    /// ในแผน: รูปที่แต่งเพิ่มหลังส่งออกครั้งก่อน — ได้ไฟล์ใหม่ ไฟล์เดิมยังอยู่
    pub changed_since: usize,
}

/// รูปใดของงานที่จะส่งออก
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Photos {
    /// ที่คัดไว้ (★)
    Picked,
    /// ทุกรูปที่ไม่ได้คัดออก
    NotRejected,
}

impl Photos {
    /// เงื่อนไขบน `pk` (photo_picks · ไม่มีแถว = ยังไม่คัด)
    fn sql(self) -> &'static str {
        match self {
            Photos::Picked => "pk.flag = 'pick'",
            Photos::NotRejected => "COALESCE(pk.flag, '') <> 'reject'",
        }
    }
}

pub struct Request {
    pub job_id: String,
    pub photos: Photos,
    /// โฟลเดอร์ปี — ยังไม่มีได้เมื่ออยู่ใต้โฟลเดอร์กิจกรรมที่ผูกไว้
    pub year_folder: String,
    pub folder_name: String,
}

struct EditJob {
    title: String,
    date: Option<String>,
    date_source: String,
    folder: PathBuf,
    output: Option<String>,
}

fn edit_job(conn: &Connection, id: &str) -> Result<EditJob> {
    conn.query_row(
        "SELECT e.title, e.event_date, e.date_source, e.output_event_id, b.folder_path FROM events e
         LEFT JOIN event_source_bindings b ON b.event_id = e.id AND b.active = 1
         WHERE e.id = ?1 AND e.kind = 'edit' AND e.catalog_state = 'active'",
        [id],
        |r| {
            Ok(EditJob {
                title: r.get(0)?,
                date: r.get(1)?,
                date_source: r.get(2)?,
                output: r.get(3)?,
                folder: PathBuf::from(r.get::<_, Option<String>>(4)?.unwrap_or_default()),
            })
        },
    )
    .optional()?
    .ok_or_else(|| AppError::not_found(EventKind::Edit.noun()))
}

// ───────────────────────── เสนอปลายทาง ─────────────────────────

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    /// ผูกโฟลเดอร์กิจกรรมไว้แล้วและเปิดได้ตอนนี้
    pub root: Option<String>,
    /// None = ยังไม่ได้ผูกโฟลเดอร์กิจกรรม ให้ผู้ใช้เลือกเอง
    pub year_folder: Option<String>,
    pub folder_name: String,
    /// กิจกรรมที่ได้จากการส่งออกครั้งก่อน (เสนอโฟลเดอร์เดิม)
    pub previous: Option<EventRef>,
    /// จำนวนรูป
    pub picked: usize,
    pub not_rejected: usize,
    pub total: usize,
}

/// ปลายทางที่เสนอ: ที่เดิมของการส่งออกครั้งก่อน หรือ `<โฟลเดอร์กิจกรรม>/<ปีของงาน>/<ชื่อโฟลเดอร์งาน>`
pub fn suggest(app: &App, job_id: &str) -> Result<Suggestion> {
    let (job, root, counts, taken, previous) = {
        let conn = app.db();
        let job = edit_job(&conn, job_id)?;
        let counts = conn.query_row(
            &format!(
                "SELECT COALESCE(SUM({}), 0), COALESCE(SUM({}), 0), COUNT(*) FROM event_photos ep
                 JOIN photos p ON p.id = ep.photo_id AND p.catalog_state = 'active'
                 LEFT JOIN photo_picks pk ON pk.photo_id = p.id WHERE ep.event_id = ?1",
                Photos::Picked.sql(),
                Photos::NotRejected.sql()
            ),
            [job_id],
            |r| Ok((r.get::<_, i64>(0)? as usize, r.get::<_, i64>(1)? as usize, r.get::<_, i64>(2)? as usize)),
        )?;
        // วันที่ที่มีรูปมากที่สุด: งานข้ามวันหรือกล้องตัวหนึ่งตั้งวันผิดไม่ทำให้พลาด
        let taken: Option<String> = conn
            .query_row(
                "SELECT substr(r.taken_at_local, 1, 10) d FROM event_photos ep
                 JOIN photos p ON p.id = ep.photo_id AND p.catalog_state = 'active'
                 JOIN photo_revisions r ON r.id = p.current_revision_id
                 WHERE ep.event_id = ?1 AND r.taken_at_local IS NOT NULL GROUP BY d ORDER BY COUNT(*) DESC, d LIMIT 1",
                [job_id],
                |r| r.get(0),
            )
            .optional()?;
        let previous = match &job.output {
            Some(id) => previous(&conn, id)?,
            None => None,
        };
        (job, event_root::load(&conn)?, counts, taken, previous)
    };
    let root = root.map(|r| PathBuf::from(r.path)).filter(|p| p.is_dir());
    let years = root.as_deref().map(event_root::years).unwrap_or_default();
    let (year, folder_name) = place(&job, taken.as_deref(), &years);
    let mut out = Suggestion {
        year_folder: root.as_ref().map(|r| util::path_key(&r.join(year))),
        root: root.as_deref().map(util::path_key),
        folder_name,
        previous: None,
        picked: counts.0,
        not_rejected: counts.1,
        total: counts.2,
    };
    if let Some((event, folder)) = previous.filter(|(_, folder)| folder.is_dir()) {
        out.year_folder = folder.parent().map(util::path_key);
        out.folder_name = util::file_name(&folder);
        out.previous = Some(event);
    } else if let Some(root) = &root {
        // งานที่เปิดจากโฟลเดอร์ข้างในโฟลเดอร์งาน (เช่น 700101 ตักบาตร/sony_raw): ส่งออกไปที่โฟลเดอร์งานนั้น
        let parts: Vec<String> = job
            .folder
            .strip_prefix(root)
            .map(|rel| rel.iter().map(|c| c.to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        if parts.len() > 2 && event_root::is_year(&parts[0]) {
            out.year_folder = Some(util::path_key(&root.join(&parts[0])));
            out.folder_name = parts[1].clone();
        }
    }
    // โฟลเดอร์ที่เสนอเป็นของงานแต่งภาพเอง: เสนอชื่อใหม่ข้าง ๆ กัน
    if let Some(year) = &out.year_folder {
        let folder = Path::new(year).join(&out.folder_name);
        if check_folder(&app.db(), &folder).is_err() {
            out.folder_name.push_str(" (แต่งแล้ว)");
        }
    }
    Ok(out)
}

fn previous(conn: &Connection, event_id: &str) -> Result<Option<(EventRef, PathBuf)>> {
    Ok(conn
        .query_row(
            "SELECT e.id, e.title, b.folder_path FROM events e
             JOIN event_source_bindings b ON b.event_id = e.id AND b.active = 1
             WHERE e.id = ?1 AND e.catalog_state = 'active'",
            [event_id],
            |r| Ok((EventRef { id: r.get(0)?, title: r.get(1)? }, PathBuf::from(r.get::<_, String>(2)?))),
        )
        .optional()?)
}

/// (โฟลเดอร์ปี, ชื่อโฟลเดอร์งาน) — ชื่อโฟลเดอร์ของงานใช้ต่อได้เลยเมื่อขึ้นต้นด้วยวันที่ ไม่อย่างนั้นเติมวันที่ให้ในแบบเดียวกัน
/// ปีใช้แบบเดียวกับโฟลเดอร์ปีที่มีอยู่ (พ.ศ. หรือ ค.ศ. · ยังไม่มี = พ.ศ.)
fn place(job: &EditJob, taken: Option<&str>, years: &[String]) -> (String, String) {
    let today = util::now();
    let name = util::file_name(&job.folder);
    let guess = util::guess_recent(&name, &today);
    // ชื่อที่แอปตั้งตอนเปิดงาน (อาจยังมีเลขวันที่ติดอยู่ เมื่อโฟลเดอร์แม่ไม่ใช่โฟลเดอร์ปี) ไม่นับว่าผู้ใช้เปลี่ยนชื่อ
    let opened = util::guess_from_folder(&name, job.folder.parent().map(util::file_name).as_deref()).title;
    let renamed = job.title != guess.title && job.title != import::fit_title(&opened);
    // ชื่อที่ผู้ใช้ตั้งขึ้นต้นด้วยวันที่อยู่แล้ว: ใช้ทั้งชื่อ ไม่เติมวันที่ซ้ำ
    let dated = if renamed { util::guess_recent(&job.title, &today).date } else { None };
    let in_title = dated.is_some();
    let date = dated.or_else(|| guess.date.clone()).or_else(|| job.date.clone()).or_else(|| taken.map(String::from));
    let christian = years.iter().max().is_some_and(|y| y.as_str() < "2400");
    let year_of =
        |date: &str| date.get(..4).and_then(|y| y.parse::<i32>().ok()).map(|y| if christian { y } else { y + 543 });
    let year = date.as_deref().and_then(year_of).or_else(|| year_of(&today)).unwrap_or_default();
    let folder = match &date {
        Some(_) if in_title => job.title.clone(),
        Some(_) if guess.date.is_some() && !renamed => name,
        // วันที่แบบหกหลัก: ปีสองหลัก เดือน วัน
        Some(date) => format!("{:02}{}{} {}", year % 100, &date[5..7], &date[8..10], job.title),
        None => job.title.clone(),
    };
    (year.to_string(), export::folder_name_up_to(&folder, EventKind::Event.noun(), MAX_FOLDER))
}

// ───────────────────────── แผน ─────────────────────────

/// โฟลเดอร์นี้รับรูปที่ส่งออกได้หรือไม่ — คืนกิจกรรมที่เป็นเจ้าของอยู่แล้ว (รวมที่นำออกจากคลังไว้)
pub(crate) fn check_folder(conn: &Connection, folder: &Path) -> Result<Option<EventRef>> {
    match import::find_covering_event(conn, folder, true)? {
        Some(e) if e.kind == EventKind::Edit => {
            Err(AppError::new("DESTINATION_INSIDE_SOURCE", format!("โฟลเดอร์นี้เป็นของงานแต่งภาพ “{}” ตั้งชื่ออื่น", e.title)))
        }
        other => Ok(other.map(|e| EventRef { id: e.id, title: e.title })),
    }
}

fn year_folder(app: &App, path: &str) -> Result<PathBuf> {
    let gone = || AppError::new("SOURCE_UNAVAILABLE", "ไม่พบโฟลเดอร์ปลายทาง กรุณาเลือกโฟลเดอร์อีกครั้ง");
    let path = Path::new(path);
    if let Ok(found) = util::canonical(path) {
        return if found.is_dir() {
            Ok(found)
        } else {
            Err(AppError::invalid("ปลายทางต้องเป็นโฟลเดอร์"))
        };
    }
    // ปีใหม่ที่ยังไม่มีโฟลเดอร์: สร้างให้เฉพาะใต้โฟลเดอร์กิจกรรมที่ผูกไว้
    let parent = path.parent().and_then(|p| util::canonical(p).ok()).ok_or_else(gone)?;
    let name = util::file_name(path);
    let bound = event_root::load(&app.db())?.is_some_and(|r| Path::new(&r.path) == parent);
    if bound && event_root::is_year(&name) {
        Ok(parent.join(name))
    } else {
        Err(gone())
    }
}

/// ชื่อโฟลเดอร์ที่ใช้จริง: มีโฟลเดอร์ชื่อที่พิมพ์อยู่แล้วใช้ชื่อตามที่ระบบไฟล์เก็บ (พิมพ์ตัวเล็กใหญ่ต่างกันได้บน macOS/Windows
/// แต่ตำแหน่งไฟล์ในคลังต้องตรงกัน) ไม่อย่างนั้นปรับให้ใช้ได้ทุกระบบ
fn folder_name(year: &Path, typed: &str) -> String {
    let typed = typed.trim();
    let plain = !typed.is_empty() && !typed.starts_with('.') && !typed.contains(['/', '\\']);
    if !plain || !year.join(typed).is_dir() {
        return export::folder_name_up_to(typed, "", MAX_FOLDER);
    }
    match util::canonical(year.join(typed)) {
        Ok(found) if found.parent() == Some(year) => util::file_name(&found),
        _ => typed.to_string(),
    }
}

pub fn preview(app: &App, req: Request, options: Options) -> Result<ExportPlan> {
    export::check_options(app, &options)?;
    let year = year_folder(app, &req.year_folder)?;
    let name = folder_name(&year, &req.folder_name);
    if name.is_empty() {
        return Err(AppError::invalid("ใส่ชื่อโฟลเดอร์ของกิจกรรม"));
    }
    let folder = export::folder_path(&year, std::slice::from_ref(&name));
    let conn = app.db();
    let job = edit_job(&conn, &req.job_id)?;
    let existing = check_folder(&conn, &folder)?;
    let rows: Vec<SourceRow> = conn
        .prepare(&format!(
            "SELECT {ROW} JOIN event_photos jp ON jp.photo_id = p.id AND jp.event_id = ?1
             LEFT JOIN photo_picks pk ON pk.photo_id = p.id WHERE {} AND {}
             ORDER BY r.taken_at_local IS NULL, r.taken_at_local, l.filename_key, p.id",
            req.photos.sql(),
            catalog::PHOTO_IN_LIBRARY
        ))?
        .query_map([&req.job_id], export::source_row)?
        .collect::<rusqlite::Result<_>>()?;
    if rows.is_empty() {
        return Err(AppError::invalid("ไม่มีรูปที่จะส่งออก"));
    }
    let before = exported(&conn, &folder, existing.as_ref())?;
    let (mut keep, mut already, mut changed) = (vec![], 0, 0);
    for row in rows {
        match before.get(&row.photo_id) {
            None => keep.push(row),
            Some(copy) if copy.is_current(&conn, &row.photo_id)? => already += 1,
            Some(_) => {
                changed += 1;
                keep.push(row);
            }
        }
    }
    let sources = SourceFolders::load(&conn)?;
    drop(conn);

    let guess = util::guess_from_folder(&name, Some(&util::file_name(&year)));
    let (date, date_source) = match guess.date {
        Some(date) => (Some(date), "folder_name".to_string()),
        None => (job.date, job.date_source),
    };
    let title = existing.as_ref().map_or_else(|| import::fit_title(&guess.title), |e| e.title.clone());
    let plan = EventPlan {
        title: title.clone(),
        date: date.clone(),
        existing,
        already_exported: already,
        changed_since: changed,
    };
    let target =
        Target { job_id: req.job_id, title, date, date_source, folder: util::path_key(&folder), event_id: None };
    let groups = vec![Group { dir: vec![name], person_id: None, rows: keep }];
    export::plan(app, year, sources, groups, 0, options, Some((target, plan)))
}

/// สำเนาล่าสุดของรูปหนึ่งที่อยู่ในโฟลเดอร์ปลายทางแล้ว
struct Copy {
    /// การแต่งที่ใช้ (None = ส่งออกก่อนแอปจำไว้ ใช้เวลาเทียบแทน)
    edit: Option<String>,
    at: String,
}

impl Copy {
    /// ส่งออกอีกครั้งจะได้ภาพเดิม
    fn is_current(&self, conn: &Connection, photo_id: &str) -> Result<bool> {
        match &self.edit {
            Some(json) => {
                let now = edit::load(conn, photo_id)?.map(|e| e.settings).unwrap_or_default();
                Ok(serde_json::from_str::<EditSettings>(json).is_ok_and(|then| then.same_as(&now)))
            }
            None => {
                let sql = "SELECT updated_at FROM photo_edits WHERE photo_id = ?1";
                let edited: Option<String> = conn.query_row(sql, [photo_id], |r| r.get(0)).optional()?;
                Ok(edited.is_none_or(|at| at <= self.at))
            }
        }
    }
}

/// รูปต้นทาง → สำเนาล่าสุดที่ยังอยู่ในโฟลเดอร์นี้: จากประวัติส่งออก (ตำแหน่งไฟล์) และจากรูปของกิจกรรม
/// (ตามได้แม้ผู้ใช้เปลี่ยนชื่อโฟลเดอร์หลังส่งออก)
fn exported(conn: &Connection, folder: &Path, event: Option<&EventRef>) -> Result<HashMap<String, Copy>> {
    let prefix = format!("{}{}", util::path_key(folder), std::path::MAIN_SEPARATOR);
    let mut found: Vec<(String, String, Copy)> = conn
        .prepare(
            "SELECT i.photo_id, i.output_path, i.edit, r.created_at FROM export_items i JOIN export_runs r ON r.id = i.run_id
             WHERE i.status = 'copied' AND substr(i.output_path, 1, ?1) = ?2",
        )?
        .query_map(params![prefix.chars().count() as i64, prefix], |r| {
            Ok((r.get(0)?, r.get(1)?, Copy { edit: r.get(2)?, at: r.get(3)? }))
        })?
        .collect::<rusqlite::Result<_>>()?;
    if let Some(event) = event {
        let linked: Vec<(String, String, Copy)> = conn
            .prepare(
                "SELECT o.source_photo_id, l.os_path, o.edit, o.created_at FROM photo_origins o
                 JOIN event_photos ep ON ep.photo_id = o.photo_id AND ep.event_id = ?1
                 JOIN photos p ON p.id = o.photo_id AND p.catalog_state = 'active'
                 JOIN photo_locations l ON l.photo_id = p.id",
            )?
            .query_map([&event.id], |r| Ok((r.get(0)?, r.get(1)?, Copy { edit: r.get(2)?, at: r.get(3)? })))?
            .collect::<rusqlite::Result<_>>()?;
        found.extend(linked);
    }
    let mut out: HashMap<String, Copy> = HashMap::new();
    for (photo_id, path, copy) in found {
        if Path::new(&path).is_file() && out.get(&photo_id).is_none_or(|c| c.at < copy.at) {
            out.insert(photo_id, copy);
        }
    }
    Ok(out)
}

// ───────────────────────── จบงาน ─────────────────────────

fn target(conn: &Connection, run_id: &str) -> Result<Option<Target>> {
    let json: Option<String> =
        conn.query_row("SELECT event_target FROM export_runs WHERE id = ?1", [run_id], |r| r.get(0))?;
    Ok(json.as_deref().map(serde_json::from_str).transpose()?)
}

/// กิจกรรมที่ได้จากงานส่งออกนี้ (ยังอยู่ในคลัง)
pub(crate) fn result(conn: &Connection, run_id: &str) -> Result<Option<EventRef>> {
    let Some(id) = target(conn, run_id)?.and_then(|t| t.event_id) else { return Ok(None) };
    Ok(conn
        .query_row("SELECT id, title FROM events WHERE id = ?1 AND catalog_state = 'active'", [id], |r| {
            Ok(EventRef { id: r.get(0)?, title: r.get(1)? })
        })
        .optional()?)
}

/// ส่งออกครบรอบแล้ว: โฟลเดอร์เป็นกิจกรรมในคลัง (ที่มีอยู่แล้วใช้ของเดิม) และงานแต่งภาพเสร็จเมื่อไม่มีรูปใดพลาด
/// เรียกซ้ำได้ผลเดิม · ไม่ใช่งานส่งออกเป็นกิจกรรม หรือไม่ได้ไฟล์เลย = ไม่ทำอะไร
pub(crate) fn finish(ctx: &JobCtx, run_id: &str) -> Result<()> {
    let conn = ctx.conn;
    let Some(mut target) = target(conn, run_id)? else { return Ok(()) };
    let (copied, missed): (i64, i64) = conn.query_row(
        "SELECT COALESCE(SUM(status = 'copied'), 0), COALESCE(SUM(status <> 'copied'), 0) FROM export_items WHERE run_id = ?1",
        [run_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let Ok(folder) = util::canonical(&target.folder) else { return Ok(()) };
    if copied == 0 {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    let event_id = match import::find_covering_event(&tx, &folder, true)? {
        // ระหว่างส่งออก ผู้ใช้เปิดโฟลเดอร์นี้เป็นงานแต่งภาพเอง: ไฟล์อยู่ครบ ไม่แย่งโฟลเดอร์ไปเป็นกิจกรรม
        Some(e) if e.kind == EventKind::Edit => return Ok(()),
        Some(e) => {
            if e.archived {
                import::restore_event(&tx, &e.id)?;
            }
            e.id
        }
        None => {
            let source_id = event_root::upsert_source(&tx, folder.parent().unwrap_or(&folder))?;
            import::insert_event(
                &tx,
                &NewEvent {
                    kind: EventKind::Event,
                    title: &target.title,
                    date: target.date.as_deref(),
                    date_source: &target.date_source,
                    source_id: &source_id,
                    folder: &folder,
                    recursive: true,
                    include_raw: false,
                },
            )?
        }
    };
    jobs::enqueue_catalog(&tx, &event_id, &target.title)?;
    tx.execute(
        "UPDATE events SET output_event_id = ?2, finished_at = CASE WHEN ?3 THEN ?4 ELSE finished_at END,
           record_version = record_version + 1 WHERE id = ?1 AND kind = 'edit'",
        params![target.job_id, event_id, missed == 0, util::now()],
    )?;
    target.event_id = Some(event_id);
    tx.execute(
        "UPDATE export_runs SET event_target = ?2 WHERE id = ?1",
        params![run_id, serde_json::to_string(&target)?],
    )?;
    db::bump_revision(&tx)?;
    tx.commit()?;
    Ok(())
}
