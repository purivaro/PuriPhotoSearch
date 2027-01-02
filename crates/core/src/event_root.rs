//! โฟลเดอร์กิจกรรม (DECISIONS ข้อ 103): โฟลเดอร์เดียวที่ผู้ใช้เก็บกิจกรรมทั้งหมด แยกเป็นโฟลเดอร์ปี เช่น `Photos/2570/700101 ตักบาตร`
//!
//! ผูกครั้งเดียว แล้วทุกรอบตรวจ ([`sync`] เรียกจาก `availability::sync`) แอปอ่านเฉพาะโฟลเดอร์ที่ชื่อเป็นปี:
//! โฟลเดอร์ใหม่ที่มีรูป → กิจกรรมใหม่ · โฟลเดอร์ที่ถูกเปลี่ยนชื่อ → กิจกรรมเดิมตามไป · ไฟล์ในโฟลเดอร์เปลี่ยน → ตรวจรูปใหม่
//! อ่านอย่างเดียว ไม่แตะไฟล์ใด · กิจกรรมที่ผู้ใช้นำออกแล้วไม่ถูกนำกลับเอง · โฟลเดอร์ที่ผู้ใช้ไม่เลือกไม่ถูกอ่าน

use crate::availability::{self, FolderState, SourceSync, SyncedEvent};
use crate::catalog::EventKind;
use crate::error::{AppError, Result};
use crate::import::{self, is_hidden, Covering, NewEvent};
use crate::media::{self, FileKind};
use crate::{db, jobs, relink, util, App};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const SETTING: &str = "event_root";
/// โฟลเดอร์ใหม่เป็นโฟลเดอร์เดิมที่เปลี่ยนชื่อ เมื่อรูปของกิจกรรมเดิมอยู่ครบอย่างน้อยเท่านี้ (ชื่อไฟล์และขนาดตรงกัน)
const SAME_FOLDER: f64 = 0.9;

/// โฟลเดอร์ที่ผูกไว้ และส่วนที่ผู้ใช้ไม่เลือก: `"2569"` = ทั้งปี · `"2570/ชื่อโฟลเดอร์"` = โฟลเดอร์เดียว
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventRoot {
    pub path: String,
    #[serde(default)]
    pub skipped: BTreeSet<String>,
}

pub(crate) fn load(conn: &Connection) -> Result<Option<EventRoot>> {
    Ok(db::meta_get(conn, SETTING)?.and_then(|json| serde_json::from_str(&json).ok()))
}

/// ชื่อโฟลเดอร์ที่เป็นปี (พ.ศ. หรือ ค.ศ.)
pub(crate) fn is_year(name: &str) -> bool {
    name.len() == 4 && name.parse::<u32>().is_ok_and(|y| (1900..=2700).contains(&y))
}

/// สภาพของโฟลเดอร์หนึ่ง ณ ตอนที่ดู
#[derive(Default)]
pub(crate) struct Look {
    photos: usize,
    photo_bytes: u64,
    raws: usize,
    /// ไฟล์ภาพที่แอปยังเปิดไม่ได้ (เช่น HEIC) — บอกผู้ใช้เฉย ๆ
    unsupported: usize,
    /// ลายนิ้วมือของรายการไฟล์ (ชื่อ ขนาด เวลาแก้ไข) — ต่างจากครั้งก่อน = มีรูปเพิ่ม หาย เปลี่ยนชื่อ หรือเปลี่ยนเนื้อหา
    pub listing: String,
    /// ไฟล์รูป: ตำแหน่งใต้โฟลเดอร์นี้ → ขนาด
    files: HashMap<PathBuf, u64>,
}

/// อ่านรายการไฟล์ (ไม่เปิดไฟล์) — ไฟล์ที่ถามไม่ได้ไม่นับ ผลจึงต่างจากเดิมและถูกตรวจใหม่เมื่ออ่านได้
pub(crate) fn look(folder: &Path, recursive: bool) -> Look {
    let mut out = Look::default();
    let mut hasher = Sha256::new();
    let mut walker = WalkDir::new(folder).min_depth(1).sort_by_file_name();
    if !recursive {
        walker = walker.max_depth(1);
    }
    for entry in walker.into_iter().filter_entry(|e| !is_hidden(e.file_name())).flatten() {
        let kind = media::classify(entry.path()).0;
        if !entry.file_type().is_file() || kind == FileKind::Other {
            continue;
        }
        if kind == FileKind::UnsupportedImage {
            out.unsupported += 1;
            continue;
        }
        let Ok(stamp) = media::stamp(entry.path()) else { continue };
        let rel = entry.path().strip_prefix(folder).unwrap_or(entry.path());
        hasher.update(util::path_key(rel).as_bytes());
        hasher.update([0]);
        hasher.update(stamp.size.to_le_bytes());
        hasher.update(stamp.mtime_ns.to_le_bytes());
        if kind == FileKind::Raw {
            out.raws += 1;
        } else {
            out.photos += 1;
            out.photo_bytes += stamp.size;
            out.files.insert(rel.to_path_buf(), stamp.size);
        }
    }
    out.listing = util::hex(&hasher.finalize()[..16]);
    out
}

/// โฟลเดอร์ย่อยชั้นเดียว เรียงตามชื่อ (ไม่ตามทางลัด ไม่รวมที่ซ่อน)
fn subfolders(folder: &Path) -> std::io::Result<Vec<(String, PathBuf)>> {
    let mut out: Vec<(String, PathBuf)> = std::fs::read_dir(folder)?
        .flatten()
        .filter(|e| !is_hidden(&e.file_name()) && e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// โฟลเดอร์ปีที่แอปอ่านอยู่ตอนนี้ (ไม่รวมปีที่ผู้ใช้ไม่เลือก) · ไม่ได้ผูกหรือเปิดไม่ได้ = ไม่มี
pub(crate) fn year_folders(conn: &Connection) -> Result<Vec<String>> {
    let Some(root) = load(conn)? else { return Ok(vec![]) };
    let years = subfolders(Path::new(&root.path)).unwrap_or_default().into_iter();
    Ok(years
        .filter(|(name, _)| is_year(name) && !root.skipped.contains(name))
        .map(|(_, p)| util::path_key(&p))
        .collect())
}

/// ชื่อโฟลเดอร์ปีทั้งหมดใต้โฟลเดอร์นี้
pub(crate) fn years(root: &Path) -> Vec<String> {
    subfolders(root).unwrap_or_default().into_iter().map(|(name, _)| name).filter(|name| is_year(name)).collect()
}

/// โฟลเดอร์งานหนึ่งใต้โฟลเดอร์ปี
struct Child {
    year: String,
    name: String,
    folder: PathBuf,
}

impl Child {
    fn rel(&self) -> String {
        format!("{}/{}", self.year, self.name)
    }
}

/// โฟลเดอร์งานทั้งหมดใต้โฟลเดอร์ปี — อ่านปีใดไม่ได้ ข้ามปีนั้น
fn children(root: &Path) -> std::io::Result<Vec<Child>> {
    let mut out = vec![];
    for (year, folder) in subfolders(root)?.into_iter().filter(|(name, _)| is_year(name)) {
        for (name, folder) in subfolders(&folder).unwrap_or_default() {
            out.push(Child { year: year.clone(), name, folder });
        }
    }
    Ok(out)
}

// ───────────────────────── ตั้งค่า ─────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderInLibrary {
    /// อยู่ในคลังแล้ว (เป็นกิจกรรมหรืองานแต่งภาพ หรืออยู่ในโฟลเดอร์ของกิจกรรมอื่น)
    InLibrary,
    /// ผู้ใช้นำออกจากคลังไว้ — ไม่นำกลับเอง
    Removed,
    /// จะเป็นกิจกรรมใหม่
    New,
    /// ไม่มีรูปที่เป็นกิจกรรมได้ (ว่าง มีแต่ RAW หรือมีแต่ไฟล์ที่ยังเปิดไม่ได้)
    NoPhotos,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RootFolder {
    pub name: String,
    /// ใช้อ้างใน `skipped`
    pub key: String,
    pub photos: usize,
    pub raws: usize,
    pub unsupported: usize,
    pub state: FolderInLibrary,
    pub skipped: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RootYear {
    pub name: String,
    pub skipped: bool,
    pub folders: Vec<RootFolder>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RootPreview {
    pub path: String,
    pub years: Vec<RootYear>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundRoot {
    pub path: String,
    /// เปิดโฟลเดอร์ได้ตอนนี้ (false = ไดรฟ์ไม่ได้ต่อ หรือโฟลเดอร์หายไป)
    pub available: bool,
}

/// โฟลเดอร์ที่ผูกไว้ตอนนี้ (None = ยังไม่ได้ผูก) — รายการข้างในดูด้วย [`preview`]
pub fn get(app: &App) -> Result<Option<BoundRoot>> {
    let root = load(&app.db())?;
    Ok(root.map(|r| BoundRoot { available: Path::new(&r.path).is_dir(), path: r.path }))
}

/// เลือกโฟลเดอร์ปีมา (`Photos/2570`) = ผูกโฟลเดอร์ที่เก็บปีทั้งหมด (`Photos`) ปีหน้าจึงไม่ต้องผูกใหม่
fn root_of(path: &str) -> Result<PathBuf> {
    let picked = util::canonical(path)?;
    if !picked.is_dir() {
        return Err(AppError::invalid("กรุณาเลือกโฟลเดอร์"));
    }
    Ok(match picked.parent() {
        Some(parent) if is_year(&util::file_name(&picked)) => parent.to_path_buf(),
        _ => picked,
    })
}

/// ดูว่าโฟลเดอร์ที่ผู้ใช้เลือกจะได้อะไรเข้าคลัง ก่อนผูก
pub fn preview(app: &App, path: &str) -> Result<RootPreview> {
    let root = root_of(path)?;
    let skipped = load(&app.db())?.filter(|r| Path::new(&r.path) == root).map(|r| r.skipped).unwrap_or_default();
    let mut preview = RootPreview { path: util::path_key(&root), years: vec![] };
    let years = subfolders(&root)?;
    let found: Vec<(Child, Look)> = children(&root)?
        .into_iter()
        .map(|c| {
            let look = look(&c.folder, true);
            (c, look)
        })
        .collect();
    let conn = app.db();
    for (name, _) in years.into_iter().filter(|(name, _)| is_year(name)) {
        let mut folders = vec![];
        for (child, look) in found.iter().filter(|(c, _)| c.year == name) {
            let state = match owner(&conn, &child.folder)? {
                Owner::Event(e) if e.archived => FolderInLibrary::Removed,
                Owner::Event(_) | Owner::Parts => FolderInLibrary::InLibrary,
                Owner::Nobody if look.photos == 0 => FolderInLibrary::NoPhotos,
                Owner::Nobody => FolderInLibrary::New,
            };
            let key = child.rel();
            folders.push(RootFolder {
                name: child.name.clone(),
                skipped: skipped.contains(&key),
                key,
                photos: look.photos,
                raws: look.raws,
                unsupported: look.unsupported,
                state,
            });
        }
        preview.years.push(RootYear { skipped: skipped.contains(&name), name, folders });
    }
    Ok(preview)
}

/// ผูกโฟลเดอร์ แล้วตรวจทันที: ผลบอกว่ากิจกรรมใดเข้าคลัง
pub fn set(app: &App, path: &str, skipped: BTreeSet<String>) -> Result<SourceSync> {
    let root = root_of(path)?;
    if !subfolders(&root)?.iter().any(|(name, _)| is_year(name)) {
        return Err(AppError::invalid("ในโฟลเดอร์นี้ยังไม่มีโฟลเดอร์ปี เช่น 2570"));
    }
    save(&app.db(), Some(&EventRoot { path: util::path_key(&root), skipped }))?;
    availability::sync(app)
}

/// เลิกผูก: กิจกรรมที่เข้าคลังแล้วอยู่ต่อ แค่ไม่นำโฟลเดอร์ใหม่เข้าเองอีก
pub fn clear(app: &App) -> Result<()> {
    save(&app.db(), None)?;
    app.notify(&["events"]);
    Ok(())
}

fn save(conn: &Connection, root: Option<&EventRoot>) -> Result<()> {
    match root {
        Some(root) => db::meta_set(conn, SETTING, &serde_json::to_string(root).map_err(AppError::internal)?),
        None => {
            conn.execute("DELETE FROM meta WHERE key = ?1", [SETTING])?;
            Ok(())
        }
    }
}

enum Owner {
    Event(Covering),
    /// โฟลเดอร์ย่อยข้างในเป็นกิจกรรมอยู่แล้ว: ผู้ใช้จัดโฟลเดอร์นี้เอง แอปไม่เพิ่มส่วนที่เหลือให้
    Parts,
    Nobody,
}

fn owner(conn: &Connection, folder: &Path) -> Result<Owner> {
    if let Some(event) = import::find_covering_event(conn, folder, true)? {
        return Ok(Owner::Event(event));
    }
    let prefix = format!("{}{}", util::path_key(folder), std::path::MAIN_SEPARATOR);
    let parts: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM event_source_bindings WHERE active = 1
           AND (folder_key = ?1 OR substr(folder_key, 1, ?2) = ?3))",
        params![util::path_key(folder), prefix.chars().count() as i64, prefix],
        |r| r.get(0),
    )?;
    Ok(if parts { Owner::Parts } else { Owner::Nobody })
}

// ───────────────────────── รอบตรวจ ─────────────────────────

/// กิจกรรมที่โฟลเดอร์เดิมไม่อยู่แล้ว (ยืนยันได้ว่าไม่ใช่ไดรฟ์ที่ถอด) พร้อมรูปที่ใช้เทียบกับโฟลเดอร์ใหม่
struct Lost {
    id: String,
    title: String,
    date: Option<String>,
    date_source: String,
    folder: PathBuf,
    /// แอปนำออกเองเพราะหาโฟลเดอร์ไม่เจอ — พบที่ใหม่แล้วจึงนำกลับ (ที่ผู้ใช้นำออกเองยังอยู่นอกคลังตามเดิม)
    removed_by_app: bool,
    photos: Vec<(String, PathBuf, u64)>,
}

fn lost_events(app: &App) -> Result<Vec<Lost>> {
    let rows: Vec<Lost> = app
        .db()
        .prepare(
            "SELECT e.id, e.title, e.event_date, e.date_source, b.folder_path, COALESCE(e.archived_reason, '') = 'folder_deleted'
             FROM events e JOIN event_source_bindings b ON b.event_id = e.id AND b.active = 1 WHERE e.kind = 'event'",
        )?
        .query_map([], |r| {
            Ok(Lost {
                id: r.get(0)?,
                title: r.get(1)?,
                date: r.get(2)?,
                date_source: r.get(3)?,
                folder: PathBuf::from(r.get::<_, String>(4)?),
                removed_by_app: r.get(5)?,
                photos: vec![],
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut lost: Vec<Lost> =
        rows.into_iter().filter(|e| availability::classify(&e.folder) == FolderState::Deleted).collect();
    let conn = app.db();
    let mut photos = conn.prepare(
        "SELECT p.id, l.os_path, r.size FROM event_photos ep JOIN photos p ON p.id = ep.photo_id AND p.catalog_state = 'active'
         JOIN photo_locations l ON l.photo_id = p.id JOIN photo_revisions r ON r.id = p.current_revision_id
         WHERE ep.event_id = ?1",
    )?;
    for event in &mut lost {
        let rows: Vec<(String, String, i64)> = photos
            .query_map([&event.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        event.photos = rows
            .into_iter()
            .filter_map(|(id, path, size)| {
                Some((id, Path::new(&path).strip_prefix(&event.folder).ok()?.to_path_buf(), size as u64))
            })
            .collect();
    }
    drop(photos);
    Ok(lost)
}

/// โฟลเดอร์ของงาน "ส่งออกเป็นกิจกรรม" ที่ยังทำไม่เสร็จ: ไฟล์กำลังทยอยมา งานนั้นสร้างกิจกรรมเองเมื่อจบ
fn being_written(conn: &Connection) -> Result<HashSet<PathBuf>> {
    let targets: Vec<String> = conn
        .prepare(
            "SELECT r.event_target FROM export_runs r JOIN jobs j ON j.id = r.job_id WHERE r.event_target IS NOT NULL
               AND j.state NOT IN ('completed', 'completed_with_errors', 'failed', 'cancelled')",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    targets
        .iter()
        .map(|json| Ok(PathBuf::from(serde_json::from_str::<crate::event_export::Target>(json)?.folder)))
        .collect()
}

/// ทำให้คลังตรงกับโฟลเดอร์กิจกรรม — คืนกิจกรรมที่เข้าคลังใหม่รอบนี้ · ยังไม่ผูกหรือเปิดโฟลเดอร์ไม่ได้ = ไม่ทำอะไร
pub(crate) fn sync(app: &App) -> Result<Vec<SyncedEvent>> {
    let (root, writing) = {
        let conn = app.db();
        let Some(root) = load(&conn)? else { return Ok(vec![]) };
        (root, being_written(&conn)?)
    };
    let base = PathBuf::from(&root.path);
    let Ok(found) = children(&base) else { return Ok(vec![]) };
    let found: Vec<Child> = found
        .into_iter()
        .filter(|c| !root.skipped.contains(&c.year) && !root.skipped.contains(&c.rel()) && !writing.contains(&c.folder))
        .collect();

    // โฟลเดอร์ที่ยังไม่เป็นของใคร: ดูไฟล์โดยไม่ถือฐานข้อมูลไว้ (โฟลเดอร์ใหญ่หรือไดรฟ์ภายนอกช้าได้)
    let free: Vec<Child> = {
        let conn = app.db();
        let mut out = vec![];
        for child in found {
            if matches!(owner(&conn, &child.folder)?, Owner::Nobody) {
                out.push(child);
            }
        }
        out
    };
    let mut fresh: Vec<(Child, Look)> = free
        .into_iter()
        .map(|c| {
            let look = look(&c.folder, true);
            (c, look)
        })
        .filter(|(_, look)| look.photos > 0)
        .collect();

    let mut changed = false;
    if !fresh.is_empty() {
        for event in lost_events(app)? {
            let Some(at) = new_home(&event, &fresh) else { continue };
            let (child, look) = fresh.swap_remove(at);
            changed |= follow(app, &event, &child, &look)?;
        }
    }
    fresh.sort_by(|a, b| (&a.0.year, &a.0.name).cmp(&(&b.0.year, &b.0.name)));
    let added = add(app, &fresh)?;
    changed |= !added.is_empty();
    changed |= rescan_changed(app, &base, &writing)?;
    if changed {
        app.worker.wake();
        app.notify(&["events", "photos", "people", "jobs"]);
    }
    Ok(added)
}

/// โฟลเดอร์ใหม่ที่เป็นโฟลเดอร์เดิมของกิจกรรมนี้ (ไฟล์เดิมอยู่ครบเกือบทั้งหมด) — หลายที่ เลือกที่ตรงที่สุด
fn new_home(event: &Lost, fresh: &[(Child, Look)]) -> Option<usize> {
    if event.photos.is_empty() {
        return None;
    }
    let found = |look: &Look| event.photos.iter().filter(|(_, rel, size)| look.files.get(rel) == Some(size)).count();
    let (at, matched) = fresh
        .iter()
        .enumerate()
        .map(|(i, (_, look))| (i, found(look)))
        .max_by_key(|(i, n)| (*n, std::cmp::Reverse(*i)))?;
    (matched as f64 >= event.photos.len() as f64 * SAME_FOLDER).then_some(at)
}

/// กิจกรรมตามโฟลเดอร์ไปที่ชื่อใหม่ — ชื่อและวันที่ที่แอปตั้งจากชื่อโฟลเดอร์เปลี่ยนตาม ที่ผู้ใช้ตั้งเองคงไว้
fn follow(app: &App, event: &Lost, child: &Child, look: &Look) -> Result<bool> {
    let moves: Vec<(String, PathBuf)> = event
        .photos
        .iter()
        .filter(|(_, rel, size)| look.files.get(rel) == Some(size))
        .map(|(id, rel, _)| (id.clone(), child.folder.join(rel)))
        .collect();
    let mut conn = app.db();
    let tx = conn.transaction()?;
    // ระหว่างที่อ่านไฟล์ ผู้ใช้อาจเชื่อมตำแหน่งหรือเพิ่มโฟลเดอร์นี้เองไปแล้ว: รอบหน้าตรวจใหม่
    let still: Option<String> = tx
        .query_row(
            "SELECT folder_path FROM event_source_bindings WHERE event_id = ?1 AND active = 1",
            [&event.id],
            |r| r.get(0),
        )
        .optional()?;
    if still.as_deref().map(Path::new) != Some(&event.folder) || !matches!(owner(&tx, &child.folder)?, Owner::Nobody) {
        return Ok(false);
    }
    let source = upsert_source(&tx, child.folder.parent().unwrap_or(&child.folder))?;
    relink::move_event(&tx, &event.id, &child.folder, &moves)?;
    tx.execute(
        "UPDATE event_source_bindings SET source_id = ?2 WHERE event_id = ?1 AND active = 1",
        params![event.id, source],
    )?;
    let guess = |folder: &Path| {
        util::guess_from_folder(&util::file_name(folder), folder.parent().map(util::file_name).as_deref())
    };
    let (old, new) = (guess(&event.folder), guess(&child.folder));
    let title = if event.title == old.title { import::fit_title(&new.title) } else { event.title.clone() };
    let date = match (&event.date_source[..], new.date) {
        ("folder_name", Some(date)) => Some(date),
        _ => event.date.clone(),
    };
    tx.execute(
        "UPDATE events SET title = ?2, title_key = ?3, event_date = ?4, record_version = record_version + 1 WHERE id = ?1",
        params![event.id, title, util::text_key(&title), date],
    )?;
    if event.removed_by_app {
        import::restore_event(&tx, &event.id)?;
    }
    tx.execute(
        "INSERT INTO operations(id, kind, summary, created_at) VALUES (?1, 'relink', ?2, ?3)",
        params![
            util::new_id(),
            serde_json::json!([{ "eventId": event.id, "from": event.folder, "to": child.folder, "photos": moves.len() }])
                .to_string(),
            util::now()
        ],
    )?;
    db::bump_revision(&tx)?;
    tx.commit()?;
    *app.review_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
    Ok(true)
}

/// แหล่งรูปของโฟลเดอร์ปี — มีอยู่แล้วใช้แถวเดิม ไม่เปลี่ยนค่าที่ผู้ใช้เลือกไว้ (เช่นไม่สแกนใบหน้า)
pub(crate) fn upsert_source(conn: &Connection, folder: &Path) -> Result<String> {
    let key = util::path_key(folder);
    conn.execute(
        "INSERT INTO sources(id, root_path, path_key, import_mode, created_at) VALUES (?1, ?2, ?2, 'child_events', ?3)
         ON CONFLICT(path_key) DO NOTHING",
        params![util::new_id(), key, util::now()],
    )?;
    Ok(conn.query_row("SELECT id FROM sources WHERE path_key = ?1", [&key], |r| r.get(0))?)
}

fn add(app: &App, fresh: &[(Child, Look)]) -> Result<Vec<SyncedEvent>> {
    let mut added = vec![];
    if fresh.is_empty() {
        return Ok(added);
    }
    let mut conn = app.db();
    let tx = conn.transaction()?;
    for (child, look) in fresh {
        if !matches!(owner(&tx, &child.folder)?, Owner::Nobody) {
            continue;
        }
        let guess = util::guess_from_folder(&child.name, Some(&child.year));
        let title = import::fit_title(&guess.title);
        let source_id = upsert_source(&tx, child.folder.parent().unwrap_or(&child.folder))?;
        let event_id = import::insert_event(
            &tx,
            &NewEvent {
                kind: EventKind::Event,
                title: &title,
                date: guess.date.as_deref(),
                date_source: if guess.date.is_some() { "folder_name" } else { "none" },
                source_id: &source_id,
                folder: &child.folder,
                recursive: true,
                include_raw: false,
            },
        )?;
        remember_listing(&tx, &event_id, &look.listing)?;
        jobs::enqueue_catalog(&tx, &event_id, &title)?;
        added.push(SyncedEvent { event_id, title, kind: EventKind::Event });
    }
    if !added.is_empty() {
        db::bump_revision(&tx)?;
    }
    tx.commit()?;
    Ok(added)
}

fn remember_listing(conn: &Connection, event_id: &str, listing: &str) -> Result<()> {
    conn.execute(
        "UPDATE event_source_bindings SET listing = ?2 WHERE event_id = ?1 AND active = 1",
        params![event_id, listing],
    )?;
    Ok(())
}

struct Watched {
    event_id: String,
    title: String,
    folder: PathBuf,
    recursive: bool,
    listing: Option<String>,
}

/// กิจกรรมใต้โฟลเดอร์กิจกรรมที่ไฟล์เปลี่ยนตั้งแต่ตรวจครั้งก่อน → สั่งตรวจรูปใหม่
fn rescan_changed(app: &App, base: &Path, writing: &HashSet<PathBuf>) -> Result<bool> {
    let prefix = format!("{}{}", util::path_key(base), std::path::MAIN_SEPARATOR);
    let watched: Vec<Watched> = app
        .db()
        .prepare(
            "SELECT e.id, e.title, b.folder_path, b.recursive, b.listing
             FROM event_source_bindings b JOIN events e ON e.id = b.event_id AND e.catalog_state = 'active'
             WHERE b.active = 1 AND substr(b.folder_key, 1, ?1) = ?2
               AND NOT EXISTS (SELECT 1 FROM jobs j WHERE j.event_id = e.id AND j.kind = 'catalog'
                                 AND j.state NOT IN ('completed', 'completed_with_errors', 'failed', 'cancelled'))",
        )?
        .query_map(params![prefix.chars().count() as i64, prefix], |r| {
            Ok(Watched {
                event_id: r.get(0)?,
                title: r.get(1)?,
                folder: PathBuf::from(r.get::<_, String>(2)?),
                recursive: r.get(3)?,
                listing: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let changed: Vec<(Watched, Look)> = watched
        .into_iter()
        .filter(|w| !writing.contains(&w.folder) && w.folder.is_dir())
        .map(|w| {
            let look = look(&w.folder, w.recursive);
            (w, look)
        })
        .filter(|(w, look)| w.listing.as_deref() != Some(&look.listing))
        .collect();
    if changed.is_empty() {
        return Ok(false);
    }
    let mut queued = false;
    let mut conn = app.db();
    let tx = conn.transaction()?;
    for (w, look) in &changed {
        // กิจกรรมจากรุ่นก่อนยังไม่มีลายนิ้วมือ: รูปในคลังตรงกับไฟล์อยู่แล้ว = จดไว้เฉย ๆ ไม่สแกนทั้งคลังใหม่ตอนผูกครั้งแรก
        if w.listing.is_none() && same_as_library(&tx, &w.event_id, look)? {
            remember_listing(&tx, &w.event_id, &look.listing)?;
            continue;
        }
        // จดก่อนสั่ง: ผู้ใช้ยกเลิกงานตรวจนี้ แอปไม่สั่งซ้ำทุกครั้งที่กลับมาที่หน้าต่างจนกว่าไฟล์จะเปลี่ยนอีก
        remember_listing(&tx, &w.event_id, &look.listing)?;
        jobs::enqueue_catalog(&tx, &w.event_id, &w.title)?;
        queued = true;
    }
    tx.commit()?;
    Ok(queued)
}

fn same_as_library(conn: &Connection, event_id: &str, look: &Look) -> Result<bool> {
    let (photos, bytes): (i64, i64) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(r.size), 0) FROM event_photos ep
         JOIN photos p ON p.id = ep.photo_id AND p.catalog_state = 'active'
         JOIN photo_locations l ON l.photo_id = p.id AND l.available = 1
         JOIN photo_revisions r ON r.id = p.current_revision_id WHERE ep.event_id = ?1",
        [event_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(photos as usize == look.photos && bytes as u64 == look.photo_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn year_folders_only() {
        for name in ["2569", "2570", "2571", "2026"] {
            assert!(is_year(name), "{name}");
        }
        for name in ["257", "25700", "700101", "2570 เก่า", "รวม", "+257", "0000", "๒๕๗๐"] {
            assert!(!is_year(name), "{name}");
        }
    }
}
