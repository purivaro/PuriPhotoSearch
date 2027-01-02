//! โฟลเดอร์ของกิจกรรมยังอยู่ไหม (DECISIONS ข้อ 68): พร้อม · ไดรฟ์ไม่ได้ต่อ (หรือตรวจไม่ได้) · ถูกลบจริง
//!
//! "ถูกลบจริง" ต้อง**ยืนยันได้**: ระบบไฟล์ตอบว่าไม่มี, ไดรฟ์ของ path นั้นต่ออยู่จริง และโฟลเดอร์แม่ที่ใกล้สุดที่ยังอยู่อ่านรายการได้
//! ทุกกรณีที่ยืนยันไม่ได้ (ถามไม่สำเร็จ · ไม่มีสิทธิ์ · ทางลัดที่ชี้ไปที่ที่ไม่มี · โฟลเดอร์ค้างชื่อเดียวกับไดรฟ์) = "ไดรฟ์ไม่ได้ต่อ" ซึ่งแอปไม่นำอะไรออก
//!
//! [`sync`] ทำตามผล: กิจกรรมที่โฟลเดอร์ถูกลบ → นำออกจากคลังเอง (ไม่ลบแถวใด นำกลับได้) · โฟลเดอร์กลับมา → นำกลับเอง ·
//! กิจกรรมที่โฟลเดอร์เปิดไม่ได้แต่ยังอยู่ในคลัง → จดไว้ใน `temp.unavailable_events` ให้คิวตรวจสอบใบหน้าซ่อนใบหน้าของกิจกรรมเหล่านั้น

use crate::catalog::EventKind;
use crate::error::Result;
use crate::{db, jobs, util, App};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderState {
    /// เปิดโฟลเดอร์ได้
    Available,
    /// เปิดไม่ได้ และยืนยันไม่ได้ว่าถูกลบ: ไดรฟ์ไม่ได้ต่อ ไม่มีสิทธิ์ หรือถามระบบไฟล์ไม่สำเร็จ
    Offline,
    /// ไดรฟ์ต่ออยู่ และโฟลเดอร์ไม่อยู่ที่เดิมแล้ว (ลบ ย้าย หรือเปลี่ยนชื่อ)
    Deleted,
}

/// คำถามที่ถามระบบไฟล์ — แยกไว้ให้เทสต์จำลองไดรฟ์ที่ถอดและโฟลเดอร์ค้างได้โดยไม่ต้องมีไดรฟ์จริง
pub(crate) trait Probe {
    fn is_dir(&self, path: &Path) -> bool;
    /// แบบ `Path::try_exists` (ตามทางลัด): `Err` = ถามไม่สำเร็จ ไม่ใช่ "ไม่มี"
    fn exists(&self, path: &Path) -> std::io::Result<bool>;
    /// ตัว path เองเป็นทางลัด (symlink) ไม่ว่าปลายทางจะมีหรือไม่
    fn is_symlink(&self, path: &Path) -> bool;
    fn listable(&self, path: &Path) -> bool;
    fn canonical(&self, path: &Path) -> Option<PathBuf>;
    /// หมายเลขอุปกรณ์ของระบบไฟล์ที่ path อยู่ (unix) — ระบบอื่นไม่มี
    fn device(&self, path: &Path) -> Option<u64>;
    /// โฟลเดอร์ที่ระบบ mount ไดรฟ์ภายนอกไว้ข้างใต้ (macOS: `/Volumes`) — ระบบที่ไดรฟ์ไม่ได้อยู่ใต้โฟลเดอร์เดียว (Windows) ไม่มี
    fn volumes_root(&self) -> Option<&Path>;
}

struct Fs;

impl Probe for Fs {
    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }
    fn exists(&self, path: &Path) -> std::io::Result<bool> {
        path.try_exists()
    }
    fn is_symlink(&self, path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
    }
    fn listable(&self, path: &Path) -> bool {
        std::fs::read_dir(path).is_ok()
    }
    fn canonical(&self, path: &Path) -> Option<PathBuf> {
        util::canonical(path).ok()
    }
    fn device(&self, path: &Path) -> Option<u64> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata(path).ok().map(|m| m.dev())
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            None
        }
    }
    fn volumes_root(&self) -> Option<&Path> {
        cfg!(target_os = "macos").then(|| Path::new("/Volumes"))
    }
}

pub fn classify(folder: &Path) -> FolderState {
    classify_with(&Fs, folder)
}

pub(crate) fn classify_with(probe: &dyn Probe, folder: &Path) -> FolderState {
    use FolderState::{Available, Deleted, Offline};
    if folder.as_os_str().is_empty() {
        return Offline;
    }
    if probe.is_dir(folder) {
        return Available;
    }
    // ยืนยันไม่ได้ว่าไม่มี (ถามไม่สำเร็จ หรือมีของชื่อนี้ที่ไม่ใช่โฟลเดอร์) ไม่นับว่าถูกลบ
    if !matches!(probe.exists(folder), Ok(false)) {
        return Offline;
    }
    // โฟลเดอร์แม่ที่ใกล้สุดที่ยังอยู่ — ระหว่างทางเจอทางลัดที่ปลายทางไม่มี = ปลายทางอาจอยู่บนไดรฟ์ที่ถอดไว้
    let mut current = folder;
    let ancestor = loop {
        if probe.is_symlink(current) {
            return Offline;
        }
        // ไม่มีโฟลเดอร์แม่เหลือให้ถาม (Windows: ไม่มีไดรฟ์ตัวอักษรนั้น · แชร์ที่ต่อไม่ติด) = ไดรฟ์ไม่ได้ต่อ
        let Some(parent) = current.parent().filter(|p| !p.as_os_str().is_empty()) else { return Offline };
        match probe.exists(parent) {
            Ok(true) => break parent,
            Ok(false) => current = parent,
            Err(_) => return Offline,
        }
    };
    if !probe.is_dir(ancestor) || !probe.listable(ancestor) {
        return Offline;
    }
    let Some(real) = probe.canonical(ancestor) else { return Offline };
    if let Some(root) = probe.volumes_root() {
        // ไดรฟ์ที่ถอดแล้ว โฟลเดอร์แม่ที่ใกล้สุดคือ `/Volumes` เอง ซึ่งอ่านได้เสมอ
        if real == root {
            return Offline;
        }
        if let Ok(rest) = real.strip_prefix(root) {
            let Some(name) = rest.components().next() else { return Offline };
            // `/Volumes/<ชื่อ>` ที่เหลือเป็นโฟลเดอร์ธรรมดาบนดิสก์เครื่อง (ไดรฟ์หลุดระหว่างมีโปรแกรมเขียนอยู่) ไม่ใช่ไดรฟ์:
            // ไดรฟ์ที่ต่ออยู่จริงเป็นระบบไฟล์อีกตัว หมายเลขอุปกรณ์จึงต่างจากของ `/Volumes`
            match (probe.device(&root.join(name)), probe.device(root)) {
                (Some(volume), Some(host)) if volume != host => {}
                _ => return Offline,
            }
        }
    }
    Deleted
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncedEvent {
    pub event_id: String,
    pub title: String,
    pub kind: EventKind,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSync {
    /// กิจกรรมที่เข้าคลังเองรอบนี้ จากโฟลเดอร์ใหม่ในโฟลเดอร์กิจกรรม (DECISIONS ข้อ 103)
    pub added: Vec<SyncedEvent>,
    /// กิจกรรมที่รอบนี้นำออกจากคลังเพราะโฟลเดอร์ถูกลบ
    pub removed: Vec<SyncedEvent>,
    /// กิจกรรมที่เคยถูกนำออกเพราะโฟลเดอร์ถูกลบ และรอบนี้นำกลับเพราะโฟลเดอร์กลับมา
    pub restored: Vec<SyncedEvent>,
    /// กิจกรรมในคลังที่โฟลเดอร์เปิดไม่ได้ตอนนี้ (ไดรฟ์ไม่ได้ต่อ หรือผู้ใช้เก็บไว้ทั้งที่โฟลเดอร์ไม่อยู่)
    pub unavailable_count: usize,
}

struct Row {
    id: String,
    title: String,
    archived: bool,
    keep: bool,
    folder: String,
    kind: EventKind,
}

/// กิจกรรมที่รอบตรวจต้องดู: ที่อยู่ในคลัง และที่แอปนำออกเองเพราะโฟลเดอร์ถูกลบ (ที่ผู้ใช้นำออกเองไม่ถูกแตะ)
const SYNC_SELECT: &str = "SELECT e.id, e.title, e.catalog_state = 'archived', e.keep_missing,
   COALESCE((SELECT b.folder_path FROM event_source_bindings b WHERE b.event_id = e.id AND b.active = 1 LIMIT 1), ''), e.kind
 FROM events e
 WHERE (e.catalog_state = 'active' OR (e.catalog_state = 'archived' AND e.archived_reason = 'folder_deleted'))";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        title: r.get(1)?,
        archived: r.get(2)?,
        keep: r.get(3)?,
        folder: r.get(4)?,
        kind: EventKind::from_db(&r.get::<_, String>(5)?),
    })
}

/// ตรวจโฟลเดอร์ของทุกกิจกรรม แล้วทำให้คลังตรงกับที่พบ (หน้าจอเรียกตอนเปิดแอปและตอนกลับมาที่หน้าต่าง)
///
/// เขียนเฉพาะเมื่อมีอะไรเปลี่ยนจริง: รอบที่ทุกอย่างเหมือนเดิมไม่แตะฐานข้อมูลและไม่ทำให้คิวตรวจสอบใบหน้าถูกคิดใหม่
/// ไม่แตะไฟล์ ไม่ลบแถวใด และไม่แตะคำยืนยันของผู้ใช้ — "นำออก" คือสถานะของแถวกิจกรรมเท่านั้น (แบบเดียวกับ `catalog::set_event_archived`)
pub fn sync(app: &App) -> Result<SourceSync> {
    // ก่อนดูว่าโฟลเดอร์ใดหายไป: โฟลเดอร์ที่แค่เปลี่ยนชื่อ กิจกรรมตามไปแล้วจึงไม่ถูกนำออก
    let added = crate::event_root::sync(app)?;
    let rows: Vec<Row> = {
        let conn = app.db();
        let rows = conn.prepare(SYNC_SELECT)?.query_map([], row)?.collect::<rusqlite::Result<_>>()?;
        rows
    };
    // ถามระบบไฟล์โดยไม่ถือฐานข้อมูลไว้: ไดรฟ์ภายนอกที่หลับอยู่ตอบช้าได้หลายวินาที
    let states: Vec<FolderState> = rows.iter().map(|r| classify(Path::new(&r.folder))).collect();

    let (mut removed, mut restored) = (vec![], vec![]);
    let mut conn = app.db();
    let tx = conn.transaction()?;
    let before = unavailable(&tx)?;
    let mut after = BTreeSet::new();
    let now = util::now();
    for (r, state) in rows.iter().zip(states) {
        // ระหว่างที่ถามระบบไฟล์ ผู้ใช้อาจนำกิจกรรมออก/กลับ หรือเชื่อมตำแหน่งใหม่ไปแล้ว: ผลของแถวที่เปลี่ยนไม่ใช้ รอบหน้าตรวจใหม่
        let same = tx
            .query_row(&format!("{SYNC_SELECT} AND e.id = ?1"), [&r.id], row)
            .optional()?
            .is_some_and(|now| now.archived == r.archived && now.keep == r.keep && now.folder == r.folder);
        if !same {
            if before.contains(&r.id) {
                after.insert(r.id.clone());
            }
            continue;
        }
        let event = || SyncedEvent { event_id: r.id.clone(), title: r.title.clone(), kind: r.kind };
        match (r.archived, state) {
            (false, FolderState::Available) => {
                if r.keep {
                    tx.execute("UPDATE events SET keep_missing = 0 WHERE id = ?1", [&r.id])?;
                }
            }
            (false, FolderState::Deleted) if !r.keep => {
                tx.execute(
                    "UPDATE events SET catalog_state = 'archived', archived_reason = 'folder_deleted', archived_at = ?2,
                       record_version = record_version + 1 WHERE id = ?1",
                    params![r.id, now],
                )?;
                jobs::cancel_for_event(&tx, &r.id)?;
                removed.push(event());
            }
            (false, _) => {
                after.insert(r.id.clone());
            }
            (true, FolderState::Available) => {
                tx.execute(
                    "UPDATE events SET catalog_state = 'active', archived_reason = NULL, archived_at = NULL,
                       record_version = record_version + 1 WHERE id = ?1",
                    [&r.id],
                )?;
                restored.push(event());
            }
            (true, _) => {}
        }
    }
    let catalog_changed = !removed.is_empty() || !restored.is_empty();
    if catalog_changed {
        // จำนวนรูปของบุคคล คิวตรวจสอบ และผลจับคู่ที่ออกไปแล้วเปลี่ยนตาม
        db::bump_decision(&tx)?;
        db::bump_revision(&tx)?;
    }
    let set_changed = before != after;
    if set_changed {
        set_unavailable(&tx, &after)?;
    }
    tx.commit()?;
    if set_changed {
        // คิวที่คิดไว้ด้วยชุดเดิมใช้ไม่ได้แล้ว (ถือฐานข้อมูลอยู่ — ลำดับเดียวกับ review::current_with)
        *app.review_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    drop(conn);
    if catalog_changed {
        app.worker.wake();
        app.notify(&["events", "photos", "people", "jobs"]);
    } else if set_changed {
        app.notify(&["events", "people"]);
    }
    Ok(SourceSync { added, removed, restored, unavailable_count: after.len() })
}

fn unavailable(conn: &Connection) -> Result<BTreeSet<String>> {
    let set = conn
        .prepare("SELECT event_id FROM temp.unavailable_events")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(set)
}

fn set_unavailable(conn: &Connection, ids: &BTreeSet<String>) -> Result<()> {
    conn.execute("DELETE FROM temp.unavailable_events", [])?;
    let mut insert = conn.prepare("INSERT INTO temp.unavailable_events(event_id) VALUES (?1)")?;
    for id in ids {
        insert.execute([id])?;
    }
    Ok(())
}

/// โฟลเดอร์เปิดได้ไหม — ถามระบบไฟล์ (ช้าได้เมื่อไดรฟ์ภายนอกหลับอยู่) ผู้เรียกจึงถามก่อนเปิดธุรกรรม
pub(crate) fn folder_available(folder: &str) -> bool {
    classify(Path::new(folder)) == FolderState::Available
}

/// ผู้ใช้นำกิจกรรมกลับเข้าคลังเอง (ภายใน transaction ของผู้เรียก · `available` จาก [`folder_available`]): โฟลเดอร์ยังไม่อยู่ = เก็บไว้ ไม่นำออกเองซ้ำ
/// และยังไม่เข้าคิวตรวจสอบใบหน้าจนกว่าโฟลเดอร์จะเปิดได้
pub(crate) fn mark_restored(conn: &Connection, event_id: &str, available: bool) -> Result<()> {
    conn.execute("UPDATE events SET keep_missing = ?2 WHERE id = ?1", params![event_id, !available])?;
    if available {
        conn.execute("DELETE FROM temp.unavailable_events WHERE event_id = ?1", [event_id])?;
    } else {
        conn.execute("INSERT OR IGNORE INTO temp.unavailable_events(event_id) VALUES (?1)", [event_id])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    /// ระบบไฟล์จำลอง: โฟลเดอร์ที่มี (พร้อมหมายเลขอุปกรณ์) · ทางลัด · ที่ที่ถามแล้วผิดพลาด · ที่ที่เปิดรายการไม่ได้
    #[derive(Default)]
    struct Fake {
        dirs: HashMap<PathBuf, u64>,
        links: HashMap<PathBuf, PathBuf>,
        errors: HashSet<PathBuf>,
        locked: HashSet<PathBuf>,
        volumes: Option<PathBuf>,
    }

    impl Fake {
        fn mac() -> Fake {
            let mut fake = Fake { volumes: Some("/Volumes".into()), ..Fake::default() };
            for dir in ["/", "/Volumes", "/Users", "/Users/me", "/Users/me/Photos"] {
                fake.dirs.insert(dir.into(), 1);
            }
            fake
        }
        fn dir(mut self, path: &str, device: u64) -> Fake {
            self.dirs.insert(path.into(), device);
            self
        }
        /// ปลายทางจริงของ path (ตามทางลัดทุกชั้น) — None = ทางลัดที่ปลายทางไม่มี
        fn resolve(&self, path: &Path) -> Option<PathBuf> {
            let mut real = PathBuf::new();
            for part in path.components() {
                real.push(part);
                if let Some(target) = self.links.get(&real) {
                    real = target.clone();
                }
            }
            self.dirs.contains_key(&real).then_some(real)
        }
    }

    impl Probe for Fake {
        fn is_dir(&self, path: &Path) -> bool {
            !self.errors.contains(path) && self.resolve(path).is_some()
        }
        fn exists(&self, path: &Path) -> std::io::Result<bool> {
            if self.errors.contains(path) {
                return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
            }
            Ok(self.resolve(path).is_some())
        }
        fn is_symlink(&self, path: &Path) -> bool {
            self.links.contains_key(path)
        }
        fn listable(&self, path: &Path) -> bool {
            !self.locked.contains(path) && self.is_dir(path)
        }
        fn canonical(&self, path: &Path) -> Option<PathBuf> {
            self.resolve(path)
        }
        fn device(&self, path: &Path) -> Option<u64> {
            self.resolve(path).and_then(|real| self.dirs.get(&real).copied())
        }
        fn volumes_root(&self) -> Option<&Path> {
            self.volumes.as_deref()
        }
    }

    fn state(fake: &Fake, folder: &str) -> FolderState {
        classify_with(fake, Path::new(folder))
    }

    #[test]
    fn folder_on_the_internal_disk() {
        let fake = Fake::mac().dir("/Users/me/Photos/2569", 1).dir("/Users/me/Photos/2569/งานบุญ", 1);
        assert_eq!(state(&fake, "/Users/me/Photos/2569/งานบุญ"), FolderState::Available);
        // ลบโฟลเดอร์งาน · ลบทั้งโฟลเดอร์ปี: โฟลเดอร์แม่ที่ยังอยู่อ่านได้ และอยู่บนดิสก์เครื่อง = ถูกลบจริง
        assert_eq!(state(&fake, "/Users/me/Photos/2569/ลบแล้ว"), FolderState::Deleted);
        assert_eq!(state(&fake, "/Users/me/Photos/2568/งานเก่า"), FolderState::Deleted);
        assert_eq!(state(&fake, ""), FolderState::Offline);
    }

    #[test]
    fn unplugged_drive_is_offline_not_deleted() {
        // ไดรฟ์ถอดแล้ว macOS เอา `/Volumes/<ชื่อ>` ออก: โฟลเดอร์แม่ที่ใกล้สุดคือ `/Volumes` ซึ่งอ่านได้เสมอ
        let fake = Fake::mac();
        assert_eq!(state(&fake, "/Volumes/WD/Photos/งานบุญ"), FolderState::Offline);
        assert_eq!(state(&fake, "/Volumes/WD"), FolderState::Offline);
    }

    #[test]
    fn leftover_folder_named_like_the_drive_is_offline() {
        // ไดรฟ์หลุดระหว่างมีโปรแกรมเขียนอยู่: `/Volumes/WD` เหลือเป็นโฟลเดอร์ธรรมดาบนดิสก์เครื่อง (อุปกรณ์เดียวกับ `/Volumes`)
        let fake = Fake::mac().dir("/Volumes/WD", 1).dir("/Volumes/WD/Photos", 1);
        assert_eq!(state(&fake, "/Volumes/WD/Photos/งานบุญ"), FolderState::Offline);
        assert_eq!(state(&fake, "/Volumes/WD/งานบุญ"), FolderState::Offline);
    }

    #[test]
    fn folder_deleted_from_a_connected_drive() {
        let fake = Fake::mac().dir("/Volumes/WD", 7).dir("/Volumes/WD/Photos", 7).dir("/Volumes/WD/Photos/อยู่", 7);
        assert_eq!(state(&fake, "/Volumes/WD/Photos/อยู่"), FolderState::Available);
        assert_eq!(state(&fake, "/Volumes/WD/Photos/ลบแล้ว"), FolderState::Deleted);
        assert_eq!(state(&fake, "/Volumes/WD/ลบทั้งโฟลเดอร์/งาน"), FolderState::Deleted);
    }

    #[test]
    fn symlink_into_an_unplugged_drive_is_offline() {
        // ~/Photos/ext → /Volumes/WD/Photos และไดรฟ์ถอดอยู่: ระบบไฟล์ตอบ "ไม่มี" ทั้งที่โฟลเดอร์แม่บนดิสก์เครื่องอ่านได้
        let mut fake = Fake::mac();
        fake.links.insert("/Users/me/Photos/ext".into(), "/Volumes/WD/Photos".into());
        assert_eq!(state(&fake, "/Users/me/Photos/ext/งานบุญ"), FolderState::Offline);
        assert_eq!(state(&fake, "/Users/me/Photos/ext"), FolderState::Offline);
        // ไดรฟ์ต่อกลับ: ตามทางลัดไปถึงไดรฟ์จริง — โฟลเดอร์ที่ไม่อยู่บนไดรฟ์นั้น = ถูกลบจริง
        let fake = Fake { links: fake.links, ..Fake::mac().dir("/Volumes/WD", 7).dir("/Volumes/WD/Photos", 7) };
        assert_eq!(state(&fake, "/Users/me/Photos/ext/งานบุญ"), FolderState::Deleted);
        // ทางลัดชี้ไปที่โฟลเดอร์ค้างชื่อเดียวกับไดรฟ์
        let fake = Fake { links: fake.links, ..Fake::mac().dir("/Volumes/WD", 1).dir("/Volumes/WD/Photos", 1) };
        assert_eq!(state(&fake, "/Users/me/Photos/ext/งานบุญ"), FolderState::Offline);
    }

    #[test]
    fn cannot_ask_is_offline() {
        let mut fake = Fake::mac().dir("/Users/me/Photos/2569", 1);
        // ถามตัวโฟลเดอร์ไม่สำเร็จ (ไม่มีสิทธิ์)
        fake.errors.insert("/Users/me/Photos/2569/งานบุญ".into());
        assert_eq!(state(&fake, "/Users/me/Photos/2569/งานบุญ"), FolderState::Offline);
        // ถามโฟลเดอร์แม่ไม่สำเร็จ
        fake.errors.insert("/Users/me/Photos/2568".into());
        assert_eq!(state(&fake, "/Users/me/Photos/2568/งานเก่า"), FolderState::Offline);
        // โฟลเดอร์แม่มีอยู่แต่เปิดรายการไม่ได้
        fake.locked.insert("/Users/me/Photos/2569".into());
        assert_eq!(state(&fake, "/Users/me/Photos/2569/ลบแล้ว"), FolderState::Offline);
    }

    #[test]
    fn windows_style_paths_without_a_volumes_folder() {
        // ไม่มีโฟลเดอร์รวมไดรฟ์: ไดรฟ์ที่ไม่มีอยู่ไม่มีโฟลเดอร์แม่เหลือให้ถาม = ไดรฟ์ไม่ได้ต่อ
        let mut fake = Fake::default();
        for dir in ["/", "/data", "/data/photos"] {
            fake.dirs.insert(dir.into(), 1);
        }
        assert_eq!(state(&fake, "/data/photos/ลบแล้ว"), FolderState::Deleted);
        let empty = Fake::default();
        assert_eq!(state(&empty, "/data/photos/งาน"), FolderState::Offline);
    }
}
