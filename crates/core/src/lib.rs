//! Puri Photo Search 2 — แกนกลางของแอป (ไม่ขึ้นกับ Tauri จึงทดสอบได้โดยไม่มีหน้าต่าง)
//!
//! `src-tauri` เป็น wrapper บาง ๆ ที่ส่งคำสั่งมายัง [`api::dispatch`];
//! กติกาข้อมูลทั้งหมด (Blueprint หมวด 6, 8, 9, 11, 13) อยู่ใน crate นี้

pub mod adjust;
pub mod ai;
pub mod api;
pub mod assets;
pub mod assistant;
pub mod auto_edit;
pub mod availability;
pub mod backup;
pub mod base_look;
pub mod beauty;
pub mod body;
pub mod brush;
mod carry;
pub mod catalog;
pub mod compose;
pub mod cull;
pub mod db;
pub mod denoise;
pub mod diagnostics;
pub mod edit;
pub mod edit_jobs;
pub mod error;
pub mod event_export;
pub mod event_root;
pub mod export;
pub mod eyes;
pub mod face_search;
pub mod face_shape;
mod face_warp;
pub mod faces;
pub mod filters;
pub mod heic;
pub mod history;
pub mod import;
pub mod jobs;
pub mod legacy;
pub mod lens;
pub mod local;
pub mod masks;
pub mod media;
pub mod naming;
pub mod pair;
pub mod parts;
pub mod people;
pub mod picks;
pub mod platform;
pub mod preset;
pub mod preview;
pub mod raw;
pub mod relink;
pub mod remove;
pub mod retouch;
pub mod review;
pub mod setup;
pub mod shrink;
pub mod sky;
mod sony;
pub mod split;
pub mod subject;
pub mod tags;
pub mod util;
pub mod watermark;

pub use error::{AppError, Result};

use rusqlite::Connection;
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

/// ช่องทางแจ้ง UI หลัง commit สำเร็จ; UI ต้องทำงานได้แม้ไม่ได้รับ (query snapshot ใหม่ได้เสมอ)
pub trait EventSink: Send + Sync {
    fn data_changed(&self, data_revision: i64, scopes: &[&str]);
}

pub struct NoopSink;
impl EventSink for NoopSink {
    fn data_changed(&self, _: i64, _: &[&str]) {}
}

pub struct Options {
    /// โฟลเดอร์ข้อมูลหลัก (ฐานข้อมูลคลัง)
    pub data_dir: PathBuf,
    /// โฟลเดอร์ cache ที่สร้างใหม่ได้ (ภาพย่อ/ครอปใบหน้า)
    pub cache_dir: PathBuf,
    pub sink: Arc<dyn EventSink>,
    /// 'native' ในแอปจริง, 'dev_path_input' ใน dev bridge
    pub folder_picker: &'static str,
    /// เริ่ม worker งานเบื้องหลังทันที (ปิดได้ในเทสต์ที่ต้องคุมจังหวะเอง)
    pub start_worker: bool,
    /// ตัววิเคราะห์ใบหน้าของ build นี้ (None = build/เครื่องนี้ไม่มี พร้อมเหตุผลใน `face_engine_unavailable`)
    pub face_engine: Option<ai::FaceEngineProvider>,
    pub face_engine_unavailable: &'static str,
    /// ตัวแยกตัวคนของ build นี้ (Mask ตัวคน — DECISIONS ข้อ 40) · None = ไม่มี
    pub subject_engine: Option<subject::SubjectProvider>,
}

pub struct App {
    db: Mutex<Connection>,
    pub db_path: PathBuf,
    pub cache_dir: PathBuf,
    pub(crate) sink: Arc<dyn EventSink>,
    pub(crate) folder_picker: &'static str,
    pub(crate) previews: Mutex<HashMap<String, Arc<import::PreviewSession>>>,
    pub(crate) export_plans: Mutex<HashMap<String, export::PlanData>>,
    pub(crate) shrink_plans: Mutex<HashMap<String, shrink::PlanData>>,
    pub(crate) worker: jobs::Worker,
    pub(crate) ai: Arc<ai::AiState>,
    pub(crate) review_cache: Mutex<Option<Arc<review::ReviewData>>>,
    pub(crate) face_vectors: Mutex<review::VectorCache>,
    pub(crate) match_state: Mutex<Option<review::MatchState>>,
    /// ภาพต้นทางของรูปที่กำลังแต่ง (ตัวอย่างสด — DECISIONS ข้อ 30)
    pub(crate) editor_source: Mutex<Option<Arc<preview::Source>>>,
    /// ภาพเต็มขนาดของรูปที่กำลังแต่ง เมื่อเปิดช่องขยาย 100% (DECISIONS ข้อ 49) — ปิดช่องแล้วคืนหน่วยความจำ
    pub(crate) editor_full: Mutex<Option<Arc<preview::Source>>>,
    /// ภาพตัวอย่างของ "ค้นด้วยใบหน้า" (อยู่ในหน่วยความจำเท่านั้น — DECISIONS ข้อ 47)
    pub(crate) face_search: Mutex<face_search::State>,
    /// ผู้ช่วย AI: รอบการคุยที่ยังอ่าน/ย้อนได้ (DECISIONS ข้อ 22)
    pub(crate) assistant: assistant::Assistant,
    /// รายงานวินิจฉัยฉบับที่ผู้ใช้เปิดดูล่าสุด (S22): บันทึกได้เฉพาะฉบับนี้
    pub(crate) diagnostics: Mutex<Option<diagnostics::Stored>>,
    /// ตัวเอง (สำหรับงานเบื้องหลังที่ต้องถือ App ไว้ เช่นรอบการคุยกับ AI)
    pub(crate) me: Weak<App>,
    /// กันสอง process เปิดคลังเดียวกัน (Blueprint 8.4)
    _lock: File,
}

impl App {
    pub fn open(opts: Options) -> Result<Arc<App>> {
        std::fs::create_dir_all(&opts.data_dir)?;
        std::fs::create_dir_all(opts.cache_dir.join("thumbs"))?;
        std::fs::create_dir_all(opts.cache_dir.join("faces"))?;

        let lock = File::options().create(true).truncate(false).write(true).open(opts.data_dir.join("library.lock"))?;
        if lock.try_lock().is_err() {
            return Err(AppError::new(
                "LIBRARY_LOCKED",
                "คลังนี้กำลังเปิดอยู่ในหน้าต่างอื่นของ Puri Photo Search กรุณาปิดหน้าต่างนั้นก่อน",
            ));
        }

        // ชุดสำรองที่ผู้ใช้สั่งกู้คืนไว้รอบก่อน: สลับเข้าก่อนเปิดฐานข้อมูล (คลังเดิมถูกเก็บเป็นชุดสำรองก่อน)
        backup::apply_pending_restore(&opts.data_dir);
        let db_path = opts.data_dir.join("library.sqlite");
        let conn = db::open_library(&db_path)?;
        jobs::recover_after_restart(&conn)?;
        // ย่อไฟล์ต้นฉบับที่ค้างกลางคัน: ทำให้จบก่อน worker เริ่มสแกน
        shrink::recover(&conn)?;
        // cache สร้างใหม่ได้เสมอ: จัดไม่สำเร็จก็ยังเปิดคลังได้ ครั้งหน้าลองใหม่
        let _ = assets::refresh_raw_colors(&conn, &opts.cache_dir);

        let ai = Arc::new(ai::AiState::new(
            opts.face_engine,
            opts.face_engine_unavailable,
            opts.subject_engine,
            &opts.data_dir.join("models"),
        ));
        let app = Arc::new_cyclic(|me| App {
            db: Mutex::new(conn),
            db_path: db_path.clone(),
            cache_dir: opts.cache_dir.clone(),
            sink: opts.sink.clone(),
            folder_picker: opts.folder_picker,
            previews: Mutex::new(HashMap::new()),
            export_plans: Mutex::new(HashMap::new()),
            shrink_plans: Mutex::new(HashMap::new()),
            worker: jobs::Worker::new(db_path, opts.cache_dir, opts.sink, ai.clone()),
            ai,
            review_cache: Mutex::new(None),
            face_vectors: Mutex::new(HashMap::new()),
            match_state: Mutex::new(None),
            editor_source: Mutex::new(None),
            editor_full: Mutex::new(None),
            face_search: Mutex::new(face_search::State::default()),
            assistant: assistant::Assistant::default(),
            diagnostics: Mutex::new(None),
            me: me.clone(),
            _lock: lock,
        });
        if opts.start_worker {
            app.worker.start();
            // สำรองอัตโนมัติวันละครั้งในเบื้องหลัง: ล้มเหลวก็ไม่กระทบการใช้งาน
            let db_path = app.db_path.clone();
            std::thread::spawn(move || {
                let _ = backup::auto_backup(&db_path);
            });
        }
        Ok(app)
    }

    pub(crate) fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// หยุด worker อย่างปลอดภัย (Quit): งานที่ทำค้างถูกคืนเข้าคิวและทำต่อเมื่อเปิดครั้งหน้า
    pub fn shutdown(&self) {
        self.worker.stop();
    }

    /// ทำงานเบื้องหลังที่รอคิวจนหมดบน thread ผู้เรียก (เทสต์/เครื่องมือ)
    pub fn run_pending_jobs(&self) -> Result<()> {
        self.worker.run_pending()
    }

    pub(crate) fn notify(&self, scopes: &[&str]) {
        if let Ok(rev) = db::data_revision(&self.db()) {
            self.sink.data_changed(rev, scopes);
        }
    }

    pub fn thumb_path(&self, revision_id: &str) -> PathBuf {
        thumb_path(&self.cache_dir, revision_id)
    }

    pub fn face_crop_path(&self, face_id: &str) -> PathBuf {
        face_crop_path(&self.cache_dir, face_id)
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.worker.stop();
    }
}

/// ตำแหน่งภาพย่อของ revision; ผูกกับ revision จึงไม่ใช้ภาพเก่าเมื่อไฟล์เปลี่ยน (Blueprint 8.4)
pub fn thumb_path(cache_dir: &Path, revision_id: &str) -> PathBuf {
    let shard = revision_id.get(revision_id.len().saturating_sub(2)..).unwrap_or("00");
    cache_dir.join("thumbs").join(shard).join(format!("{revision_id}.jpg"))
}

/// ตำแหน่งภาพครอปของใบหน้า; ผูกกับ face ID ซึ่งไม่ถูกใช้ซ้ำ จึงไม่มีวันเก่า
pub fn face_crop_path(cache_dir: &Path, face_id: &str) -> PathBuf {
    cache_dir.join("faces").join(format!("{face_id}.jpg"))
}
