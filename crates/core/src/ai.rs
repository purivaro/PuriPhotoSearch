//! ตัววิเคราะห์ใบหน้า: interface, สถานะโมเดลในเครื่อง และการติดตั้งโมเดล (Blueprint หมวด 10)
//!
//! core ไม่รู้จัก ONNX Runtime: เปลือกแอปส่ง [`FaceEngineProvider`] เข้ามา (ชุดโมเดล + ตัวสร้าง analyzer)
//! ไฟล์โมเดลไม่อยู่ในตัวติดตั้ง แอปดาวน์โหลดจากต้นทางเมื่อผู้ใช้กดครั้งเดียว แล้วตรวจ SHA-256 ก่อนใช้

use crate::error::{AppError, Result};
use crate::faces::BBox;
use crate::jobs::{self, Control, JobCtx, JobSnapshot, Outcome, ACTIVE_STATES};
use crate::{db, platform, util, App};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct DetectedFace {
    /// สัดส่วน [0,1] บนภาพที่หมุนตาม EXIF แล้ว
    pub bbox: BBox,
    pub score: f32,
    pub embedding: Vec<f32>,
}

pub trait FaceAnalyzer: Send + Sync {
    /// ตรวจใบหน้าทั้งหมดในไฟล์รูปและสร้างเวกเตอร์ของแต่ละใบ
    fn analyze(&self, image_bytes: &[u8]) -> Result<Vec<DetectedFace>>;
    /// เวกเตอร์ของใบหน้าในภาพครอปเล็ก (ใบหน้าตัวอย่างที่นำเข้า); None เมื่อใช้ภาพนี้ไม่ได้
    fn embed_crop(&self, image_bytes: &[u8]) -> Result<Option<Vec<f32>>>;
}

pub struct ModelFile {
    pub name: &'static str,
    pub sha256: &'static str,
}

/// คำอธิบายชุดโมเดลหนึ่งชุด (Blueprint 10.2): ตัวตน ที่มา เงื่อนไขการใช้ และ embedding space
pub struct ModelSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    /// เวกเตอร์ต่าง space ห้ามนำมาเทียบกัน
    pub space: &'static str,
    pub files: &'static [ModelFile],
    pub download_url: String,
    pub download_bytes: u64,
    pub download_source: &'static str,
    pub license_note: &'static str,
}

pub type AnalyzerFactory = Arc<dyn Fn(&Path) -> Result<Arc<dyn FaceAnalyzer>> + Send + Sync>;

pub struct FaceEngineProvider {
    pub spec: ModelSpec,
    pub factory: AnalyzerFactory,
}

pub struct AiState {
    provider: Option<FaceEngineProvider>,
    /// ตัวแยกตัวคน (Mask ตัวคน — DECISIONS ข้อ 40) อยู่ที่นี่ด้วย งานเบื้องหลังเข้าถึงได้ทางเดียวกัน
    pub subject: crate::subject::SubjectState,
    unsupported_reason: String,
    pub model_dir: PathBuf,
    loaded: Mutex<Option<Arc<dyn FaceAnalyzer>>>,
    load_error: Mutex<Option<String>>,
}

impl AiState {
    pub fn new(
        provider: Option<FaceEngineProvider>,
        unsupported_reason: &str,
        subject: Option<crate::subject::SubjectProvider>,
        models_root: &Path,
    ) -> Self {
        let model_dir = match &provider {
            Some(p) => models_root.join(p.spec.id),
            None => models_root.to_path_buf(),
        };
        Self {
            provider,
            subject: crate::subject::SubjectState::new(
                subject,
                "build นี้ยังไม่มีตัวแยกตัวคน (Mac รุ่นชิป Intel ยังใช้ไม่ได้) ใช้ Mask ใบหน้าแทนได้",
                models_root,
            ),
            unsupported_reason: unsupported_reason.to_string(),
            model_dir,
            loaded: Mutex::new(None),
            load_error: Mutex::new(None),
        }
    }

    pub fn spec(&self) -> Option<&ModelSpec> {
        self.provider.as_ref().map(|p| &p.spec)
    }

    pub fn space(&self) -> Option<&'static str> {
        self.spec().map(|s| s.space)
    }

    fn marker(&self) -> PathBuf {
        self.model_dir.join("verified")
    }

    /// ไฟล์โมเดลครบและผ่านการตรวจ SHA-256 แล้ว
    pub fn installed(&self) -> bool {
        self.spec()
            .is_some_and(|s| self.marker().is_file() && s.files.iter().all(|f| self.model_dir.join(f.name).is_file()))
    }

    /// ตรวจ SHA-256 ของไฟล์โมเดลทุกไฟล์กับค่าที่กำหนดไว้ แล้วทำเครื่องหมายว่าใช้ได้
    pub fn verify_and_mark(&self) -> Result<()> {
        let spec = self.spec().ok_or_else(|| AppError::new("MODEL_NOT_READY", self.unsupported_reason.clone()))?;
        for file in spec.files {
            let path = self.model_dir.join(file.name);
            let hash = sha256_file(&path).map_err(|_| {
                AppError::new("MODEL_NOT_READY", format!("ไม่พบไฟล์โมเดล {}", file.name)).next("install_model")
            })?;
            if hash != file.sha256 {
                return Err(AppError::new(
                    "MODEL_NOT_READY",
                    format!("ไฟล์โมเดล {} ไม่ตรงกับรุ่นที่แอปรองรับ (checksum ไม่ตรง) กรุณาดาวน์โหลดใหม่", file.name),
                )
                .next("install_model"));
            }
        }
        std::fs::write(self.marker(), spec.space)?;
        self.reset();
        Ok(())
    }

    pub fn reset(&self) {
        *self.loaded.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.load_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// analyzer ที่พร้อมใช้ (โหลดโมเดลครั้งแรกที่ถูกขอ); None เมื่อยังไม่ติดตั้งหรือโหลดไม่ได้
    pub fn analyzer(&self) -> Option<Arc<dyn FaceAnalyzer>> {
        let provider = self.provider.as_ref()?;
        if !self.installed() {
            return None;
        }
        let mut loaded = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        if loaded.is_none() && self.load_error.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
            match (provider.factory)(&self.model_dir) {
                Ok(a) => *loaded = Some(a),
                Err(e) => *self.load_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.message),
            }
        }
        loaded.clone()
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceAnalysisStatus {
    pub available: bool,
    pub state: &'static str,
    pub reason: String,
    pub model_name: String,
    pub download_size_mb: u64,
    pub download_source: String,
    pub license_note: String,
    pub install_job_id: Option<String>,
    pub model_path: String,
}

pub fn status(app: &App) -> Result<FaceAnalysisStatus> {
    let ai = &app.ai;
    let mut s = FaceAnalysisStatus {
        available: false,
        state: "unsupported",
        reason: ai.unsupported_reason.clone(),
        model_name: String::new(),
        download_size_mb: 0,
        download_source: String::new(),
        license_note: String::new(),
        install_job_id: None,
        model_path: ai.model_dir.to_string_lossy().into_owned(),
    };
    let Some(spec) = ai.spec() else { return Ok(s) };
    s.model_name = spec.display_name.to_string();
    s.download_size_mb = spec.download_bytes.div_ceil(1_000_000);
    s.download_source = spec.download_source.to_string();
    s.license_note = spec.license_note.to_string();
    if ai.installed() {
        if ai.analyzer().is_some() {
            s.available = true;
            s.state = "ready";
            s.reason = "พร้อมวิเคราะห์ใบหน้าในเครื่องนี้".into();
        } else {
            let detail = ai.load_error.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
            s.reason = format!("โหลดตัววิเคราะห์ใบหน้าไม่สำเร็จ ({detail})");
        }
        return Ok(s);
    }
    s.install_job_id = app
        .db()
        .query_row(
            &format!(
                "SELECT id FROM jobs WHERE kind = 'model' AND dedup_key = ?1 AND state IN {ACTIVE_STATES} LIMIT 1"
            ),
            [format!("model:{}", spec.id)],
            |r| r.get(0),
        )
        .optional()?;
    if s.install_job_id.is_some() {
        s.state = "installing";
        s.reason = "กำลังดาวน์โหลดตัววิเคราะห์ใบหน้า เพิ่มและดูรูปได้ระหว่างรอ".into();
    } else {
        s.state = "not_installed";
        s.reason = "ดาวน์โหลดตัววิเคราะห์ใบหน้าครั้งเดียว แล้วแอปจะหาใบหน้าในรูปให้เอง".into();
    }
    Ok(s)
}

/// เริ่มงานดาวน์โหลดโมเดล (หรือคืนงานเดิมที่ยังทำอยู่)
pub fn install(app: &App) -> Result<JobSnapshot> {
    let spec = app.ai.spec().ok_or_else(|| AppError::new("MODEL_NOT_READY", app.ai.unsupported_reason.clone()))?;
    let id = {
        let conn = app.db();
        let existing: Option<String> = conn
            .query_row(
                &format!(
                    "SELECT id FROM jobs WHERE kind = 'model' AND dedup_key = ?1 AND state IN {ACTIVE_STATES} LIMIT 1"
                ),
                [format!("model:{}", spec.id)],
                |r| r.get(0),
            )
            .optional()?;
        match existing {
            Some(id) => {
                // งานที่พัก/ติดอยู่ให้เดินต่อเมื่อผู้ใช้กดติดตั้งอีกครั้ง
                conn.execute(
                    "UPDATE jobs SET state = 'queued' WHERE id = ?1 AND state IN ('paused', 'blocked')",
                    [&id],
                )?;
                id
            }
            None => {
                let (id, now) = (util::new_id(), util::now());
                conn.execute(
                    "INSERT INTO jobs(id, kind, state, stage, title, dedup_key, total, total_known, created_at, updated_at)
                     VALUES (?1, 'model', 'queued', 'download', ?2, ?3, ?4, 1, ?5, ?5)",
                    params![id, format!("ดาวน์โหลดตัววิเคราะห์ใบหน้า ({})", spec.display_name), format!("model:{}", spec.id), spec.download_bytes.div_ceil(1_000_000) as i64, now],
                )?;
                db::bump_revision(&conn)?;
                id
            }
        }
    };
    app.worker.wake();
    app.notify(&["jobs"]);
    jobs::get(&app.db(), &id)
}

/// งานติดตั้งโมเดล: ดาวน์โหลด (ทำต่อจากเดิมได้) → แตกเฉพาะไฟล์ที่ใช้ → ตรวจ checksum → วิเคราะห์รูปในคลังต่อ
/// ใช้ตัวดาวน์โหลดและตัวแตกไฟล์ของระบบ ส่ง argument ตรง ๆ ไม่ผ่าน shell: `curl` + `unzip` บน macOS,
/// `curl.exe` + `tar.exe` (bsdtar อ่าน zip ได้) ใน System32 บน Windows 10 รุ่น 1803 ขึ้นไป
pub(crate) fn run_install(ctx: &JobCtx) -> Result<Outcome> {
    let ai = ctx.ai();
    let spec = ai.spec().ok_or_else(|| AppError::new("MODEL_NOT_READY", "build นี้ไม่มีตัววิเคราะห์ใบหน้า"))?;
    std::fs::create_dir_all(&ai.model_dir)?;
    let archive = ai.model_dir.join("download.part");
    let total_mb = spec.download_bytes.div_ceil(1_000_000) as i64;

    if !ai.installed() {
        ctx.stage("download")?;
        if let Some(stopped) = download(ctx, &spec.download_url, &archive, total_mb)? {
            return Ok(stopped);
        }

        ctx.stage("verify")?;
        // แตกเฉพาะไฟล์ที่ใช้ (ชุดโมเดลวางไฟล์ไว้ที่รากของ zip)
        #[cfg(not(windows))]
        let mut unzip = {
            let mut c = platform::system_tool("unzip");
            c.args(["-o", "-j", "-q"]).arg(&archive).arg("-d").arg(&ai.model_dir);
            c
        };
        #[cfg(windows)]
        let mut unzip = {
            let mut c = platform::system_tool("tar");
            c.arg("-xf").arg(&archive).arg("-C").arg(&ai.model_dir);
            c
        };
        let out = unzip.args(spec.files.iter().map(|f| f.name)).output().map_err(AppError::internal)?;
        if !out.status.success() {
            let _ = std::fs::remove_file(&archive);
            return Err(AppError::new("MODEL_NOT_READY", "ไฟล์ที่ดาวน์โหลดมาเสียหาย กรุณาลองดาวน์โหลดใหม่")
                .retryable()
                .next("install_model"));
        }
        if let Err(e) = ai.verify_and_mark() {
            let _ = std::fs::remove_file(&archive);
            return Err(e);
        }
        let _ = std::fs::remove_file(&archive);
    }
    // โมเดลพร้อมแล้ว: วิเคราะห์รูปที่มีอยู่ในคลังต่อเลย ผู้ใช้ไม่ต้องกดอะไรอีก
    enqueue_analysis(ctx.conn, None)?;
    Ok(Outcome::Done)
}

/// ดาวน์โหลด `url` ลง `dest` ด้วยตัวดาวน์โหลดของระบบ (ทำต่อจากที่ได้ไว้แล้ว) พร้อมรายงานความคืบหน้าเป็น MB
/// · Some(ผล) = ผู้ใช้พัก/ยกเลิก หรือดาวน์โหลดไม่สำเร็จ (งานควรจบด้วยผลนั้น) · None = ได้ไฟล์ครบแล้ว
pub(crate) fn download(ctx: &JobCtx, url: &str, dest: &Path, total_mb: i64) -> Result<Option<Outcome>> {
    let size_mb = |p: &Path| std::fs::metadata(p).map(|m| (m.len() / 1_000_000) as i64).unwrap_or(0);
    let mut child = platform::system_tool("curl")
        .args(["--location", "--fail", "--silent", "--show-error", "--continue-at", "-", "--retry", "3", "--output"])
        .arg(dest)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| AppError::internal(format!("เรียกตัวดาวน์โหลดของระบบไม่ได้: {e}")))?;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(AppError::internal)? {
            break status;
        }
        let c = ctx.control()?;
        if c != Control::Continue {
            let _ = child.kill();
            let _ = child.wait();
            // ไฟล์ที่ได้มาแล้วเก็บไว้ให้ดาวน์โหลดต่อ ยกเว้นผู้ใช้สั่งยกเลิก
            if c == Control::Cancel {
                let _ = std::fs::remove_file(dest);
            }
            return Ok(Some(JobCtx::outcome_for(c)));
        }
        ctx.progress(total_mb, size_mb(dest).min(total_mb), 0, 0, true)?;
        std::thread::sleep(Duration::from_millis(400));
    };
    if !status.success() {
        let mut detail = String::new();
        if let Some(mut e) = child.stderr.take() {
            let _ = e.read_to_string(&mut detail);
        }
        return Ok(Some(Outcome::Blocked(format!(
            "ดาวน์โหลดไม่สำเร็จ ตรวจการเชื่อมต่ออินเทอร์เน็ตแล้วสั่งทำต่อ ({})",
            detail.trim().chars().take(160).collect::<String>()
        ))));
    }
    ctx.progress(total_mb, total_mb, 0, 0, true)?;
    Ok(None)
}

/// SHA-256 ของไฟล์ (ตัวอักษรฐานสิบหก)
pub(crate) fn sha256_file(path: &Path) -> Result<String> {
    let mut reader = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(util::hex(&hasher.finalize()))
}

/// เข้าคิววิเคราะห์ใบหน้าของกิจกรรมที่ยังมีรูปค้าง (ทั้งคลัง หรือกิจกรรมเดียว); คืน job IDs
pub fn enqueue_analysis(conn: &Connection, event_id: Option<&str>) -> Result<Vec<String>> {
    let events: Vec<(String, String)> = conn
        .prepare(
            "SELECT e.id, e.title FROM events e WHERE e.catalog_state = 'active' AND (?1 IS NULL OR e.id = ?1) AND EXISTS (
               SELECT 1 FROM event_photos ep JOIN photos p ON p.id = ep.photo_id
               JOIN photo_revisions r ON r.id = p.current_revision_id
               WHERE ep.event_id = e.id AND r.face_status = 'not_analyzed')
             ORDER BY e.event_date IS NULL, e.event_date DESC, e.id",
        )?
        .query_map([event_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    events.iter().map(|(id, title)| jobs::enqueue_catalog(conn, id, title)).collect()
}

pub fn analyze(app: &App, event_id: Option<&str>) -> Result<Vec<String>> {
    if app.ai.analyzer().is_none() {
        return Err(AppError::new("MODEL_NOT_READY", "ยังไม่ได้ติดตั้งตัววิเคราะห์ใบหน้า").next("install_model"));
    }
    let ids = {
        let conn = app.db();
        // ผู้ใช้สั่งสแกนเอง = ต้องการวิเคราะห์ใบหน้าของกิจกรรมนี้ (รวมรูปที่เพิ่มภายหลัง) แม้ตอนเพิ่มโฟลเดอร์เลือก "แต่งก่อน"
        conn.execute(
            "UPDATE sources SET analyze_faces = 1
             WHERE id IN (SELECT source_id FROM event_source_bindings WHERE ?1 IS NULL OR event_id = ?1)",
            [event_id],
        )?;
        let ids = enqueue_analysis(&conn, event_id)?;
        db::bump_revision(&conn)?;
        ids
    };
    app.worker.wake();
    app.notify(&["jobs"]);
    Ok(ids)
}

pub fn to_blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

pub fn from_blob(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()
}

/// กรอบสองกรอบเป็นใบหน้าเดียวกันเมื่อทับกันตั้งแต่เท่านี้ (ตอนบันทึกผลวิเคราะห์ และตอนผู้ใช้วาดกรอบเอง)
pub(crate) const SAME_FACE_IOU: f64 = 0.5;

pub(crate) fn iou(a: &BBox, b: &BBox) -> f64 {
    let (x1, y1) = (a.x.max(b.x), a.y.max(b.y));
    let (x2, y2) = ((a.x + a.w).min(b.x + b.w), (a.y + a.h).min(b.y + b.h));
    let inter = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
    let union = a.w * a.h + b.w * b.h - inter;
    if union <= 0.0 {
        0.0
    } else {
        inter / union
    }
}

/// กรอบที่ทับกันน้อยกว่า [`SAME_FACE_IOU`] แต่จุดกลางอยู่ในกรอบของกันและกัน: ใบหน้าเดียวกันที่กรอบหนึ่งกว้างกว่า
/// (กรอบที่วาดเอง กรอบที่พามาจากรูปต้นทางที่เอียง หรือตัวตรวจคนละรุ่น)
const LOOSE_FACE_IOU: f64 = 0.2;

/// จับคู่กรอบสองชุดแบบหนึ่งต่อหนึ่ง คู่ที่ทับกันมากสุดก่อน — คืนลำดับใน `b` ของแต่ละกรอบใน `a`
pub(crate) fn pair_boxes(a: &[BBox], b: &[BBox]) -> Vec<Option<usize>> {
    let inside = |outer: &BBox, of: &BBox| {
        let (x, y) = (of.x + of.w / 2.0, of.y + of.h / 2.0);
        (outer.x..=outer.x + outer.w).contains(&x) && (outer.y..=outer.y + outer.h).contains(&y)
    };
    let mut close: Vec<(f64, usize, usize)> = vec![];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            let overlap = iou(x, y);
            if overlap >= SAME_FACE_IOU || (overlap >= LOOSE_FACE_IOU && inside(x, y) && inside(y, x)) {
                close.push((overlap, i, j));
            }
        }
    }
    close.sort_by(|p, q| q.0.total_cmp(&p.0).then((p.1, p.2).cmp(&(q.1, q.2))));
    let (mut out, mut used) = (vec![None; a.len()], vec![false; b.len()]);
    for (_, i, j) in close {
        if out[i].is_none() && !used[j] {
            (out[i], used[j]) = (Some(j), true);
        }
    }
    out
}

/// บันทึกผลวิเคราะห์ของ revision หนึ่ง: ใบหน้าที่ตรงกับกรอบที่ผู้ใช้วาดไว้แล้วได้เวกเตอร์เพิ่ม (ไม่สร้างกรอบซ้ำ
/// และไม่แตะคำยืนยัน) ที่เหลือเป็นใบหน้าใหม่แบบ origin = detector
/// `crops` (ลำดับเดียวกับ `faces`; ว่างได้) คือภาพครอปที่ทำไว้ตอนวิเคราะห์ เก็บลง cache ให้คิวตรวจสอบแสดงได้ทันที
pub(crate) fn save_analysis(
    conn: &Connection,
    cache_dir: &Path,
    revision_id: &str,
    space: &str,
    faces: &[DetectedFace],
    crops: &[Vec<u8>],
) -> Result<()> {
    let existing: Vec<(String, BBox)> = conn
        .prepare("SELECT id, bbox_x, bbox_y, bbox_w, bbox_h FROM faces WHERE photo_revision_id = ?1 AND status <> 'superseded'")?
        .query_map([revision_id], |r| Ok((r.get(0)?, BBox { x: r.get(1)?, y: r.get(2)?, w: r.get(3)?, h: r.get(4)? })))?
        .collect::<rusqlite::Result<_>>()?;
    let now = util::now();
    let boxes = |list: &mut dyn Iterator<Item = BBox>| list.collect::<Vec<_>>();
    let known = pair_boxes(&boxes(&mut faces.iter().map(|f| f.bbox)), &boxes(&mut existing.iter().map(|e| e.1)));
    for (i, face) in faces.iter().enumerate() {
        let b = face.bbox;
        if !(b.w > 0.0 && b.h > 0.0) {
            continue;
        }
        let face_id = match known[i] {
            Some(at) => existing[at].0.clone(),
            None => {
                let id = util::new_id();
                conn.execute(
                    "INSERT INTO faces(id, photo_revision_id, origin, bbox_x, bbox_y, bbox_w, bbox_h, score, created_at)
                     VALUES (?1, ?2, 'detector', ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![id, revision_id, b.x, b.y, b.w, b.h, face.score, now],
                )?;
                // cache เป็นของที่สร้างใหม่ได้: เขียนไม่สำเร็จไม่ถือว่าวิเคราะห์ล้มเหลว (ครอปจะถูกสร้างตอนถูกขอ)
                if let Some(crop) = crops.get(i) {
                    let _ = crate::media::write_cache_file(&crate::face_crop_path(cache_dir, &id), crop);
                }
                id
            }
        };
        conn.execute(
            "INSERT INTO face_embeddings(face_id, space, vector) VALUES (?1, ?2, ?3)
             ON CONFLICT(face_id) DO UPDATE SET space = excluded.space, vector = excluded.vector",
            params![face_id, space, to_blob(&face.embedding)],
        )?;
    }
    // ใบหน้าเพิ่งเปลี่ยน: รูปที่วัดเพื่อคัดไว้แล้วต้องดูตาใหม่ (DECISIONS ข้อ 37)
    conn.execute("UPDATE photo_quality SET eyes = NULL, eyes_version = NULL WHERE revision_id = ?1", [revision_id])?;
    conn.execute("UPDATE photo_revisions SET face_status = 'done' WHERE id = ?1", [revision_id])?;
    db::bump_identity(conn)?;
    Ok(())
}
