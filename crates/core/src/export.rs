//! ส่งออกสำเนา (Blueprint หมวด 13.1–13.2)
//! คัดลอก bytes ของต้นฉบับไปปลายทาง หรือสร้างสำเนาที่ย่อขนาดเป็น JPEG เมื่อผู้ใช้เลือก
//! ไม่ย้าย/แก้/ลบต้นฉบับ และไม่เขียนทับไฟล์ปลายทางที่มีอยู่

use crate::error::{AppError, Result};
use crate::import::{remember, replay};
use crate::jobs::{self, Control, JobCtx, JobSnapshot, Outcome};
use crate::naming::{self, Folder, Naming};
use crate::watermark::WatermarkSpec;
use crate::{catalog, db, event_export, event_root, media, util, App};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const PLAN_TTL: Duration = Duration::from_secs(30 * 60);
const MAX_EXPLICIT: usize = 100_000;

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SelectionSpec {
    #[serde(rename_all = "camelCase")]
    Explicit { photo_ids: Vec<String> },
    #[serde(rename_all = "camelCase")]
    Snapshot {
        selection_token: String,
        #[serde(default)]
        excluded_photo_ids: Vec<String>,
    },
}

/// ความละเอียดของสำเนา
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Resize {
    #[default]
    Original,
    /// ด้านยาวไม่เกิน `px` พิกเซล
    LongEdge { px: u32 },
    /// แบบเดิมก่อนที่ความละเอียดกับขนาดไฟล์จะตั้งพร้อมกันได้ (งานที่บันทึกไว้แล้ว) = `Original` + `Sizing::max_bytes`
    MaxBytes { bytes: u64 },
}

/// ขนาดและคุณภาพของสำเนา (เก็บใน `export_runs.resize` / `shrink_runs.resize` เป็น JSON ก้อนเดียวกับความละเอียด)
/// — ไม่เลือกอะไรเลย = คัดลอกไฟล์เดิมทุกไบต์ · รูปที่เล็กพออยู่แล้วก็คัดลอกไฟล์เดิม
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sizing {
    #[serde(flatten)]
    pub resize: Resize,
    /// คุณภาพ JPEG ของสำเนาที่บันทึกใหม่ (None = ค่าเดิมของแอป `media::EXPORT_QUALITY`) · ไม่ใช้เมื่อจำกัดขนาดไฟล์
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<u8>,
    /// ขนาดไฟล์ไม่เกินกี่ไบต์ต่อรูป ใช้คู่กับความละเอียดได้ — แอปปรับคุณภาพให้เอง (DECISIONS ข้อ 105)
    #[serde(default, rename = "maxBytes", skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
}

impl Sizing {
    pub(crate) fn validate(self) -> Result<()> {
        if self.long_edge().is_some_and(|px| !(320..=10_000).contains(&px)) {
            return Err(AppError::invalid("ด้านยาวต้องอยู่ระหว่าง 320 ถึง 10,000 พิกเซล"));
        }
        // KB/MB ฐาน 1024 ตรงกับที่ UI แสดงขนาดไฟล์
        if self.limit().is_some_and(|bytes| !(50 * 1024..=100 * 1024 * 1024).contains(&bytes)) {
            return Err(AppError::invalid("ขนาดไฟล์ต้องอยู่ระหว่าง 50 KB ถึง 100 MB"));
        }
        if self.quality.is_some_and(|q| !(40..=100).contains(&q)) {
            return Err(AppError::invalid("คุณภาพต้องอยู่ระหว่าง 40 ถึง 100"));
        }
        Ok(())
    }

    pub(crate) fn long_edge(self) -> Option<u32> {
        match self.resize {
            Resize::LongEdge { px } => Some(px),
            _ => None,
        }
    }

    pub(crate) fn limit(self) -> Option<u64> {
        match self.resize {
            Resize::MaxBytes { bytes } => Some(bytes),
            _ => self.max_bytes,
        }
    }

    fn jpeg_quality(self) -> u8 {
        self.quality.unwrap_or(media::EXPORT_QUALITY)
    }

    /// วิธีบันทึกใหม่ตามที่เลือกไว้ทั้งความละเอียดและขนาดไฟล์
    fn fit(self) -> media::Fit {
        match (self.long_edge(), self.limit()) {
            (edge, Some(bytes)) => media::Fit::MaxBytes { edge: edge.unwrap_or(u32::MAX), bytes },
            (Some(px), None) => media::Fit::LongEdge(px),
            (None, None) => media::Fit::Original,
        }
    }

    /// วิธีย่อของรูปนี้ หรือ None เมื่อคัดลอกไฟล์เดิมได้เลย (ไม่ได้เลือกย่อ หรือรูปเล็กพออยู่แล้ว)
    /// `width`/`height` เป็น 0 เมื่อยังไม่รู้ขนาดภาพ: ถือว่าต้องย่อ (ตัวย่อไม่ขยายรูปที่เล็กกว่า)
    pub(crate) fn fit_for(self, size: u64, width: u32, height: u32) -> Option<media::Fit> {
        let too_wide = self.long_edge().is_some_and(|px| width == 0 || height == 0 || width.max(height) > px);
        let too_big = self.limit().is_some_and(|bytes| size > bytes);
        (too_wide || too_big).then(|| self.fit())
    }

    /// เลือกคุณภาพต่ำกว่าปกติ = ต้องการไฟล์เล็กลง: บันทึกใหม่ทุกรูป แม้รูปที่ไม่ต้องย่อ
    /// (คุณภาพปกติขึ้นไป: รูปที่ไม่ต้องย่อคัดลอกไฟล์เดิม บันทึกซ้ำมีแต่เสียรายละเอียด)
    fn recompress(self) -> bool {
        self.limit().is_none() && self.jpeg_quality() < media::EXPORT_QUALITY
    }

    /// วิธีเขียนสำเนาของรูปนี้ (None = คัดลอกไฟล์เดิมทุกไบต์) — `reencode`: ใส่ลายน้ำ แต่งแล้ว หรือ RAW ต้องบันทึกใหม่เสมอ
    /// (ขนาดไฟล์ที่จำกัดไว้ใช้กับไฟล์ที่บันทึกใหม่ด้วย แม้ต้นฉบับจะเล็กกว่านั้นอยู่แล้ว)
    /// ใช้ทั้งตอนวางแผนและตอนทำ นามสกุลที่วางแผนไว้จึงตรงกับไฟล์ที่เขียน
    fn fit_with(self, reencode: bool, size: u64, width: u32, height: u32) -> Option<media::Fit> {
        self.fit_for(size, width, height).or((reencode || self.recompress()).then(|| match self.fit() {
            media::Fit::LongEdge(_) => media::Fit::Original,
            fit => fit,
        }))
    }
}

/// ตัวเลือกของการส่งออกหนึ่งครั้ง
#[derive(Debug, Clone, Default)]
pub struct Options {
    pub sizing: Sizing,
    pub watermark: Option<WatermarkSpec>,
    /// โฟลเดอร์ใต้ปลายทาง (ไม่ใช้กับการส่งออกแยกตามบุคคล ซึ่งมีโฟลเดอร์ละคนอยู่แล้ว)
    pub folder: Folder,
    /// None = ใช้ชื่อไฟล์เดิม
    pub naming: Option<Naming>,
}

/// สำเนาที่ย่อเป็น JPEG เสมอ: ใช้นามสกุลเดิมถ้าเป็น JPEG อยู่แล้ว ไม่งั้นเปลี่ยนเป็น .jpg
fn jpeg_name(filename: &str) -> String {
    let (stem, ext) = split_name(filename);
    if ext.eq_ignore_ascii_case(".jpg") || ext.eq_ignore_ascii_case(".jpeg") {
        filename.to_string()
    } else {
        format!("{stem}.jpg")
    }
}

/// ขนาดไฟล์โดยประมาณของสำเนา: จำนวนพิกเซลของสำเนา × ไบต์ต่อพิกเซลของ JPEG ที่คุณภาพนั้น (ไม่เกินขนาดต้นฉบับ
/// และไม่เกินขนาดที่จำกัดไว้)
pub(crate) fn estimate_bytes(fit: Option<media::Fit>, quality: u8, size: u64, width: u32, height: u32) -> u64 {
    let (px, quality, limit) = match fit {
        None => return size,
        Some(media::Fit::MaxBytes { edge, bytes }) => (edge, media::LIMIT_QUALITY_MAX, size.min(bytes)),
        Some(media::Fit::LongEdge(px)) => (px, quality, size),
        Some(media::Fit::Original) => (u32::MAX, quality, size),
    };
    if width == 0 || height == 0 {
        return limit;
    }
    let scale = (px as f64 / width.max(height) as f64).min(1.0);
    let pixels = width as f64 * height as f64 * scale * scale;
    ((pixels * media::BYTES_PER_PIXEL_GUESS * quality_ratio(quality)) as u64).min(limit)
}

/// ขนาดไฟล์เทียบกับคุณภาพ 90 (ค่าที่ `BYTES_PER_PIXEL_GUESS` วัดไว้) — วัดจากรูปงานจริง 20 รูปที่ด้านยาว 2048 px
fn quality_ratio(quality: u8) -> f64 {
    const TABLE: [(f64, f64); 8] =
        [(40.0, 0.4), (50.0, 0.44), (60.0, 0.49), (70.0, 0.56), (80.0, 0.7), (90.0, 1.0), (95.0, 1.45), (100.0, 2.6)];
    let q = (quality as f64).clamp(TABLE[0].0, TABLE[TABLE.len() - 1].0);
    let at = TABLE.windows(2).find(|w| q <= w[1].0).expect("q อยู่ในช่วงของตาราง");
    at[0].1 + (at[1].1 - at[0].1) * (q - at[0].0) / (at[1].0 - at[0].0)
}

struct PlanItem {
    photo_id: String,
    revision_id: String,
    filename: String,
    source_path: String,
    size: u64,
    /// None = ต้นฉบับไม่พร้อม จึงไม่มีไฟล์ปลายทาง · มีโฟลเดอร์ย่อย: path ใต้ปลายทางคั่นด้วย "/" เช่น "คุณกานต์/IMG_0001.jpg"
    planned_name: Option<String>,
    /// โฟลเดอร์ย่อยของรูปนี้ ("คุณกานต์/" หรือว่างเมื่อวางที่ปลายทางตรง ๆ) — ให้รายงานบอกโฟลเดอร์ของรูปที่ต้นฉบับไม่พร้อมได้
    dir: String,
}

pub struct PlanData {
    /// โฟลเดอร์ปลายทาง · ส่งออกเป็นกิจกรรม: โฟลเดอร์ปี ซึ่งยังไม่มีก็ได้ (สร้างตอนเริ่ม)
    destination: PathBuf,
    /// ส่งออกเป็นกิจกรรม (DECISIONS ข้อ 104) — None = ส่งออกสำเนา
    event: Option<event_export::Target>,
    sizing: Sizing,
    watermark: Option<WatermarkSpec>,
    items: Vec<PlanItem>,
    /// จำนวนโฟลเดอร์บุคคลของแผน (0 = ส่งออกแบบเดิม ทุกไฟล์อยู่ที่ปลายทาง)
    folders: usize,
    created: Instant,
}

/// โฟลเดอร์ของบุคคลหนึ่งคนในแผนส่งออกแยกตามบุคคล
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanFolder {
    pub person_id: String,
    /// path ใต้ปลายทาง คั่นด้วย "/" เช่น "งานอบรม AI/คุณกานต์"
    pub path: String,
    /// รูปของคนนี้ในขอบเขตที่เลือก (เท่ากับตัวเลขบนการ์ด)
    pub input_count: usize,
    /// ในจำนวนนั้น รูปที่ต้นฉบับพร้อมและจะถูกส่งออก
    pub planned_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleName {
    pub source: String,
    pub output: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPlan {
    pub plan_id: String,
    pub destination: String,
    pub input_count: usize,
    pub planned_output_count: usize,
    pub unavailable_inputs: usize,
    pub renamed_count: usize,
    pub estimated_bytes: u64,
    /// ขนาดรวมของต้นฉบับที่จะส่งออก ให้เทียบกับขนาดของสำเนาได้
    pub source_bytes: u64,
    /// วิธีสร้างสำเนาของแผนนี้
    pub resize: Sizing,
    /// ไฟล์ที่จะถูกย่อ
    pub resized_count: usize,
    /// ไฟล์ที่คัดลอกไฟล์เดิมทุกไบต์ (ที่เหลือบันทึกใหม่ขนาดเดิม: RAW แต่งแล้ว ใส่ลายน้ำ หรือเลือกคุณภาพต่ำลง)
    pub copied_count: usize,
    /// ลายน้ำของแผนนี้ (ใส่ทุกสำเนา)
    pub watermark: Option<WatermarkSpec>,
    pub sample_names: Vec<SampleName>,
    /// ชื่อโฟลเดอร์งานของรูปที่เลือก (ตัวเลือก “ชื่อเดียวกับโฟลเดอร์งาน” — หลายงาน = โฟลเดอร์ละงาน)
    pub source_folders: Vec<String>,
    /// โฟลเดอร์ใต้ปลายทางที่จะวางสำเนา (ว่าง = วางที่ปลายทางตรง ๆ หรือแยกตามบุคคล)
    pub job_folders: Vec<String>,
    /// ในนั้น โฟลเดอร์ที่มีอยู่แล้ว (เพิ่มไฟล์ต่อ ไม่ทับของเดิม)
    pub existing_folders: usize,
    /// เลขรันที่เริ่มใช้จริงเมื่อต่างจากที่ตั้ง (เลขก่อนหน้ามีไฟล์อยู่แล้ว)
    pub number_from: Option<u32>,
    pub can_start: bool,
    pub blocked_reason: Option<String>,
    /// ส่งออกแยกตามบุคคล: โฟลเดอร์ละคน ตามลำดับที่เลือก (ว่าง = ส่งออกแบบเดิม)
    pub folders: Vec<PlanFolder>,
    /// จำนวนรูปไม่ซ้ำของแผน — รูปที่มีหลายคนที่เลือกถูกนับครั้งเดียวที่นี่ แต่มีสำเนาในโฟลเดอร์ของทุกคน
    pub photo_count: usize,
    /// บุคคลที่เลือกแต่ไม่มีรูปในขอบเขตนี้ (ไม่สร้างโฟลเดอร์ให้)
    pub empty_people: usize,
    /// รูปที่แต่งด้วย AI แต่ยังไม่มีโมเดลที่ต้องใช้ — ส่งออกรูปเหล่านี้ไม่ได้จนกว่าจะติดตั้ง (None = ไม่มี)
    pub needs_models: Option<NeedsModels>,
    /// ส่งออกเป็นกิจกรรม (None = ส่งออกสำเนา)
    pub event: Option<event_export::EventPlan>,
}

/// โมเดลที่ต้องติดตั้งก่อนส่งออก (ตัวแยกตัวคนเสมอ + ที่ตั้งเป็น true) — ตรงกับ args ของ `install_subject_model`
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeedsModels {
    pub photo_count: usize,
    /// ตัวแยกตัวคน
    pub subject: bool,
    pub fill: bool,
    pub parts: bool,
    pub sky: bool,
    /// ตัวหาจุดบนใบหน้า (แต่งหน้า)
    pub eyes: bool,
}

/// รูปใดในแผนที่การแต่งต้องใช้โมเดลที่ยังไม่พร้อม: บอกก่อนเริ่ม แทนที่จะให้ทุกไฟล์ล้มเหลวทีละรูป
fn needs_models(app: &App, edited: &HashSet<String>) -> Result<Option<NeedsModels>> {
    let mut wanted = Vec::new();
    {
        let conn = app.db();
        for id in edited {
            let Some(s) = crate::edit::load(&conn, id)?.map(|e| e.settings) else { continue };
            let fill = s.has_body() || !s.removals.is_empty();
            let subject = fill || s.has_subject() || s.has_people() || s.has_sky();
            if subject || s.has_face_tools() {
                wanted.push([subject, fill, s.has_people(), s.has_sky(), s.has_face_tools()]);
            }
        }
    }
    if wanted.is_empty() {
        return Ok(None);
    }
    let status = crate::subject::status(app)?;
    let missing = |m: &crate::subject::ModelStatus| m.state != "ready";
    let gone = [&status.segment, &status.fill, &status.parts, &status.sky, &status.eyes].map(missing);
    let mut needs = NeedsModels::default();
    for uses in wanted {
        let lacks: [bool; 5] = std::array::from_fn(|k| uses[k] && gone[k]);
        needs.photo_count += lacks.contains(&true) as usize;
        needs.subject |= lacks[0];
        needs.fill |= lacks[1];
        needs.parts |= lacks[2];
        needs.sky |= lacks[3];
        needs.eyes |= lacks[4];
    }
    Ok((needs.photo_count > 0).then_some(needs))
}

fn split_name(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

/// ชื่อไฟล์ปลายทางที่ไม่ชนกับ `taken` (เทียบแบบไม่สนตัวพิมพ์ เพราะดิสก์ Mac ส่วนใหญ่ไม่แยกตัวพิมพ์)
fn unique_name(name: &str, taken: &mut HashSet<String>) -> String {
    let (stem, ext) = split_name(name);
    let mut candidate = name.to_string();
    let mut n = 2;
    while !taken.insert(candidate.to_lowercase()) {
        candidate = format!("{stem} ({n}){ext}");
        n += 1;
    }
    candidate
}

/// ชื่อโฟลเดอร์จากชื่อที่ผู้ใช้ตั้ง (ชื่อบุคคล/กิจกรรม/ที่พิมพ์เอง) ที่ใช้ได้ทั้ง macOS และ Windows:
/// ตัวคั่น path และอักขระต้องห้ามเป็นช่องว่าง · ไม่ขึ้นต้น/ลงท้ายด้วยจุดหรือช่องว่าง ("." ".." จึงเป็นไปไม่ได้) ·
/// ชื่อสงวนของ Windows (CON, NUL, COM1 …) เติม "_" นำหน้า · ยาวไม่เกิน 80 ตัวอักษร · ว่าง = `fallback`
fn folder_name(name: &str, fallback: &str) -> String {
    folder_name_up_to(name, fallback, 80)
}

pub(crate) fn folder_name_up_to(name: &str, fallback: &str, chars: usize) -> String {
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1",
        "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let edge = |c: char| c == '.' || c == ' ';
    let cleaned: String = name.chars().map(|c| if naming::forbidden(c) { ' ' } else { c }).collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = joined.trim_matches(edge).chars().take(chars).collect();
    let mut out = short.trim_end_matches(edge).to_string();
    if out.is_empty() {
        return fallback.to_string();
    }
    let stem = out.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        out.insert(0, '_');
    }
    out
}

/// ชื่อโฟลเดอร์ที่ไม่ชนกับ `taken` (ไม่สนตัวพิมพ์): คนชื่อเดียวกันสองคนได้ "ชื่อ" กับ "ชื่อ (2)" ไม่ถูกรวมเป็นโฟลเดอร์เดียว
fn unique_folder(name: &str, taken: &mut HashSet<String>) -> String {
    let mut candidate = name.to_string();
    let mut n = 2;
    while !taken.insert(candidate.to_lowercase()) {
        candidate = format!("{name} ({n})");
        n += 1;
    }
    candidate
}

/// ชื่อของสิ่งที่ไม่ใช่โฟลเดอร์ใน `dir` — โฟลเดอร์บุคคลใช้ชื่อเหล่านี้ไม่ได้ (โฟลเดอร์ชื่อเดียวกันที่มีอยู่แล้วใช้ต่อได้)
fn file_names(dir: &Path) -> Result<HashSet<String>> {
    let mut names = HashSet::new();
    if dir.is_dir() {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            if !entry.path().is_dir() {
                names.insert(entry.file_name().to_string_lossy().to_lowercase());
            }
        }
    }
    Ok(names)
}

fn existing_names(dir: &Path) -> Result<HashSet<String>> {
    let mut names = HashSet::new();
    for entry in std::fs::read_dir(dir)? {
        names.insert(entry?.file_name().to_string_lossy().to_lowercase());
    }
    Ok(names)
}

pub(crate) struct SourceRow {
    pub photo_id: String,
    pub revision_id: String,
    pub filename: String,
    pub source_path: String,
    pub size: u64,
    /// ขนาดภาพหลังหมุนตาม EXIF (0 = ยังไม่รู้)
    pub width: u32,
    pub height: u32,
    /// แต่งแล้ว (สำเนาต้องสร้างจากภาพที่แต่ง)
    pub edited: bool,
    pub taken_at: Option<String>,
    pub event_id: Option<String>,
}

pub(crate) const ROW: &str =
    "p.id, p.current_revision_id, l.filename, l.os_path, r.size, r.width, r.height, pe.photo_id IS NOT NULL, r.taken_at_local,
        (SELECT ep.event_id FROM event_photos ep WHERE ep.photo_id = p.id)
        FROM photos p JOIN photo_locations l ON l.photo_id = p.id JOIN photo_revisions r ON r.id = p.current_revision_id
        LEFT JOIN photo_edits pe ON pe.photo_id = p.id";

pub(crate) fn source_row(r: &rusqlite::Row) -> rusqlite::Result<SourceRow> {
    Ok(SourceRow {
        photo_id: r.get(0)?,
        revision_id: r.get(1)?,
        filename: r.get(2)?,
        source_path: r.get(3)?,
        size: r.get::<_, i64>(4)? as u64,
        width: r.get(5)?,
        height: r.get(6)?,
        edited: r.get(7)?,
        taken_at: r.get(8)?,
        event_id: r.get(9)?,
    })
}

/// รูปของบุคคลหนึ่งคน (ยืนยันแล้ว + ที่ AI จัดให้ — ชุดเดียวกับตัวเลขบนการ์ด) ทั้งคลัง หรือเฉพาะกิจกรรมเดียว
/// เรียงตามวันถ่ายแล้วชื่อไฟล์ · ผู้เรียกต้องเรียก `review::ensure_matches` ก่อน
fn person_items(conn: &Connection, person_id: &str, event_id: Option<&str>) -> Result<Vec<SourceRow>> {
    let sql = format!(
        "{} SELECT {ROW} WHERE p.id IN (SELECT photo_id FROM mine WHERE ?2 IS NULL OR event_id = ?2) AND {}
         ORDER BY r.taken_at_local IS NULL, r.taken_at_local, l.filename_key, p.id",
        crate::people::person_photos_cte(event_id.is_some()),
        catalog::PHOTO_IN_LIBRARY
    );
    Ok(conn.prepare(&sql)?.query_map(params![person_id, event_id], source_row)?.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn load_items(conn: &Connection, selection: &SelectionSpec) -> Result<Vec<SourceRow>> {
    let map = source_row;
    match selection {
        SelectionSpec::Explicit { photo_ids } => {
            if photo_ids.len() > MAX_EXPLICIT {
                return Err(AppError::invalid("เลือกรูปมากเกินไป ใช้ “เลือกผลค้นหาทั้งหมด” แทน"));
            }
            let mut seen = HashSet::new();
            let mut stmt = conn.prepare(&format!("SELECT {ROW} WHERE p.id = ?1 AND {}", catalog::PHOTO_IN_LIBRARY))?;
            let mut out = vec![];
            for id in photo_ids.iter().filter(|id| seen.insert(id.as_str())) {
                out.push(
                    stmt.query_row([id], map)
                        .optional()?
                        .ok_or_else(|| AppError::not_found("รูป").ids(vec![id.clone()]))?,
                );
            }
            Ok(out)
        }
        SelectionSpec::Snapshot { selection_token, excluded_photo_ids } => {
            if !conn.query_row("SELECT EXISTS(SELECT 1 FROM selections WHERE token = ?1)", [selection_token], |r| {
                r.get::<_, bool>(0)
            })? {
                return Err(
                    AppError::new("PREVIEW_STALE", "ชุดรูปที่เลือกไว้หมดอายุแล้ว กรุณาเลือกผลค้นหาอีกครั้ง").next("refresh_preview")
                );
            }
            let excluded: HashSet<&str> = excluded_photo_ids.iter().map(String::as_str).collect();
            let rows: Vec<SourceRow> = conn
                .prepare(&format!(
                    "SELECT {ROW} JOIN selection_items si ON si.photo_id = p.id WHERE si.token = ?1 AND {} ORDER BY si.ord",
                    catalog::PHOTO_IN_LIBRARY
                ))?
                .query_map([selection_token], map)?
                .collect::<rusqlite::Result<_>>()?;
            Ok(rows.into_iter().filter(|r| !excluded.contains(r.photo_id.as_str())).collect())
        }
    }
}

/// โฟลเดอร์ที่คลังติดตามอยู่ทั้งหมด รวมโฟลเดอร์ปีใต้โฟลเดอร์กิจกรรม (โฟลเดอร์ใหม่ในนั้นเป็นกิจกรรมเอง — ข้อ 103)
fn tracked_folders(conn: &Connection) -> Result<Vec<String>> {
    let mut roots: Vec<String> = conn
        .prepare("SELECT root_path FROM sources WHERE catalog_state = 'active'")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    roots.extend(
        conn.prepare("SELECT folder_path FROM event_source_bindings WHERE active = 1")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?,
    );
    roots.extend(event_root::year_folders(conn)?);
    Ok(roots)
}

/// ปลายทางอยู่ในโฟลเดอร์ที่คลังติดตามอยู่หรือไม่ (กันวงจร คัดลอก → ถูกเพิ่มเข้าคลัง → คัดลอกอีก)
pub(crate) fn inside_tracked_source(conn: &Connection, dest: &Path) -> Result<bool> {
    Ok(tracked_folders(conn)?.iter().any(|root| dest.starts_with(root)))
}

/// path ของโฟลเดอร์ใต้ปลายทาง — มีอยู่แล้ว = ตัวพิมพ์ตามที่อยู่บนดิสก์จริง จะได้เทียบกับโฟลเดอร์ที่คลังติดตามได้
pub(crate) fn folder_path(dest: &Path, dir: &[String]) -> PathBuf {
    let path = dir.iter().fold(dest.to_path_buf(), |p, c| p.join(c));
    if path.is_dir() {
        util::canonical(&path).unwrap_or(path)
    } else {
        path
    }
}

/// ชื่อโฟลเดอร์ที่เก็บรูปของงาน (โฟลเดอร์ที่ผูกกับกิจกรรม ไม่ใช่โฟลเดอร์กล้องข้างใน) · หาไม่ได้ = ชื่อกิจกรรม
pub(crate) struct SourceFolders {
    folders: HashMap<String, (String, Vec<PathBuf>)>,
    edit_jobs: HashSet<String>,
}

impl SourceFolders {
    pub(crate) fn load(conn: &Connection) -> Result<Self> {
        let mut map: HashMap<String, (String, Vec<PathBuf>)> = HashMap::new();
        let mut edit_jobs = HashSet::new();
        let mut stmt = conn.prepare(
            "SELECT e.id, e.title, b.folder_path, e.kind = 'edit' FROM events e
             LEFT JOIN event_source_bindings b ON b.event_id = e.id AND b.active = 1",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let entry = map.entry(r.get(0)?).or_insert((r.get(1)?, vec![]));
            entry.1.extend(r.get::<_, Option<String>>(2)?.map(PathBuf::from));
            if r.get(3)? {
                edit_jobs.insert(r.get(0)?);
            }
        }
        Ok(SourceFolders { folders: map, edit_jobs })
    }

    fn is_edit_job(&self, row: &SourceRow) -> bool {
        row.event_id.as_ref().is_some_and(|id| self.edit_jobs.contains(id))
    }

    fn of(&self, row: &SourceRow) -> String {
        const FALLBACK: &str = "รูปภาพ";
        let Some((title, paths)) = row.event_id.as_ref().and_then(|id| self.folders.get(id)) else {
            return FALLBACK.into();
        };
        let name = paths
            .iter()
            .filter(|p| Path::new(&row.source_path).starts_with(p))
            .max_by_key(|p| p.components().count())
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        folder_name(name.as_deref().unwrap_or(title), FALLBACK)
    }
}

pub(crate) fn check_options(app: &App, options: &Options) -> Result<()> {
    options.sizing.validate()?;
    match &options.watermark {
        Some(w) => w.validate(&app.db()),
        None => Ok(()),
    }
}

/// ตรวจตัวเลือกและปลายทางของแผน: คืน path จริงของปลายทาง
fn check_request(app: &App, destination: &str, options: &Options) -> Result<PathBuf> {
    check_options(app, options)?;
    let dest = util::canonical(destination)
        .map_err(|_| AppError::new("SOURCE_UNAVAILABLE", "ไม่พบโฟลเดอร์ปลายทาง กรุณาเลือกโฟลเดอร์อีกครั้ง"))?;
    if !dest.is_dir() {
        return Err(AppError::invalid("ปลายทางต้องเป็นโฟลเดอร์"));
    }
    Ok(dest)
}

/// รูปชุดหนึ่งที่ลงโฟลเดอร์เดียวกัน: `dir` ว่าง = วางที่ปลายทางตรง ๆ
pub(crate) struct Group {
    pub dir: Vec<String>,
    pub person_id: Option<String>,
    pub rows: Vec<SourceRow>,
}

pub fn preview(app: &App, selection: &SelectionSpec, destination: &str, options: Options) -> Result<ExportPlan> {
    let dest = check_request(app, destination, &options)?;
    let (rows, sources) = {
        let conn = app.db();
        (load_items(&conn, selection)?, SourceFolders::load(&conn)?)
    };
    if rows.is_empty() {
        return Err(AppError::invalid("ยังไม่ได้เลือกรูปที่จะส่งออก"));
    }
    let one = |dir: Vec<String>, rows| vec![Group { dir, person_id: None, rows }];
    let groups = match &options.folder {
        Folder::None => one(vec![], rows),
        Folder::Custom { name } => {
            let name = folder_name(name, "");
            if name.is_empty() {
                return Err(AppError::invalid("ใส่ชื่อโฟลเดอร์ที่จะสร้าง"));
            }
            one(vec![unique_folder(&name, &mut file_names(&dest)?)], rows)
        }
        // โฟลเดอร์ละงาน ตามลำดับที่พบ: คนละงานที่โฟลเดอร์ชื่อเดียวกันไม่ถูกรวมกัน
        Folder::Source => {
            let mut taken = file_names(&dest)?;
            let (mut groups, mut index) = (Vec::<Group>::new(), HashMap::new());
            for row in rows {
                let name = sources.of(&row);
                let at = *index.entry((row.event_id.clone(), name)).or_insert_with_key(|(_, name)| {
                    groups.push(Group { dir: vec![unique_folder(name, &mut taken)], person_id: None, rows: vec![] });
                    groups.len() - 1
                });
                groups[at].rows.push(row);
            }
            groups
        }
    };
    plan(app, dest, sources, groups, 0, options, None)
}

/// แผนส่งออกแยกโฟลเดอร์ตามบุคคล: โฟลเดอร์ละคน ตั้งชื่อตามชื่อบุคคล ใส่ทุกรูปของคนนั้น (ยืนยันแล้ว + ที่ AI จัดให้)
/// `event_id` = เฉพาะรูปในกิจกรรมนั้น และครอบด้วยโฟลเดอร์ชื่อกิจกรรม · รูปที่มีหลายคนที่เลือกมีสำเนาในโฟลเดอร์ของทุกคน
pub fn preview_people(
    app: &App,
    person_ids: &[String],
    event_id: Option<&str>,
    destination: &str,
    options: Options,
) -> Result<ExportPlan> {
    let dest = check_request(app, destination, &options)?;
    crate::review::ensure_matches(app)?;
    let (groups, empty, sources) = {
        let conn = app.db();
        let base = match event_id {
            Some(id) => {
                let title: String = conn
                    .query_row("SELECT title FROM events WHERE id = ?1 AND catalog_state = 'active'", [id], |r| {
                        r.get(0)
                    })
                    .optional()?
                    .ok_or_else(|| AppError::not_found("กิจกรรม"))?;
                vec![unique_folder(&folder_name(&title, "กิจกรรม"), &mut file_names(&dest)?)]
            }
            None => vec![],
        };
        let mut taken = file_names(&base.iter().fold(dest.clone(), |p, c| p.join(c)))?;
        let (mut groups, mut empty, mut seen) = (vec![], 0usize, HashSet::new());
        for id in person_ids.iter().filter(|id| seen.insert(id.as_str())) {
            let name: String = conn
                .query_row(
                    "SELECT display_name FROM persons WHERE id = ?1 AND catalog_state IN ('active', 'archived')",
                    [id],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or_else(|| AppError::not_found("บุคคล").ids(vec![id.clone()]))?;
            let rows = person_items(&conn, id, event_id)?;
            if rows.is_empty() {
                empty += 1;
                continue;
            }
            let mut dir = base.clone();
            dir.push(unique_folder(&folder_name(&name, "ไม่มีชื่อ"), &mut taken));
            groups.push(Group { dir, person_id: Some(id.clone()), rows });
        }
        (groups, empty, SourceFolders::load(&conn)?)
    };
    if groups.is_empty() {
        return Err(AppError::invalid(if event_id.is_some() {
            "บุคคลที่เลือกไม่มีรูปในกิจกรรมนี้"
        } else {
            "บุคคลที่เลือกยังไม่มีรูปในคลัง"
        }));
    }
    plan(app, dest, sources, groups, empty, options, None)
}

/// `event` = ส่งออกเป็นกิจกรรม: ปลายทางอยู่ในคลังได้ (ผู้เรียกตรวจโฟลเดอร์แล้ว) และ `dest` ยังไม่มีก็ได้
pub(crate) fn plan(
    app: &App,
    dest: PathBuf,
    sources: SourceFolders,
    groups: Vec<Group>,
    empty_people: usize,
    Options { sizing, watermark, naming, .. }: Options,
    event: Option<(event_export::Target, event_export::EventPlan)>,
) -> Result<ExportPlan> {
    let tracked = if event.is_some() { vec![] } else { tracked_folders(&app.db())? };
    let in_library = |path: &Path| tracked.iter().any(|root| path.starts_with(root));
    let inside = in_library(&dest);
    let (mut inside_folder, mut job_folders, mut existing_folders) = (None, Vec::new(), 0usize);
    let (mut source_folders, mut number_from, mut copied) = (Vec::<String>::new(), None, 0usize);
    let (mut items, mut samples, mut folders) = (Vec::new(), Vec::<(bool, SampleName)>::new(), Vec::new());
    let (mut planned, mut unavailable, mut renamed, mut resized) = (0usize, 0usize, 0usize, 0usize);
    let (mut bytes, mut source_bytes) = (0u64, 0u64);
    let mut photos = HashSet::new();
    let mut edited_photos = HashSet::new();
    let from_job = groups.iter().flat_map(|g| &g.rows).any(|row| sources.is_edit_job(row));
    for Group { dir, person_id, mut rows } in groups {
        // ชื่อไฟล์ไม่ชนกันภายในโฟลเดอร์เดียวกัน และไม่ทับไฟล์ที่โฟลเดอร์นั้นมีอยู่แล้ว (โฟลเดอร์ยังไม่มี = ยังไม่มีชื่อที่ถูกใช้)
        let folder = folder_path(&dest, &dir);
        let exists = folder.is_dir();
        let mut taken = if exists { existing_names(&folder)? } else { HashSet::new() };
        let prefix: String = dir.iter().map(|c| format!("{c}/")).collect();
        if !dir.is_empty() {
            if inside_folder.is_none() && in_library(&folder) {
                inside_folder = Some(prefix.trim_end_matches('/').to_string());
            }
            if person_id.is_none() {
                job_folders.push(prefix.trim_end_matches('/').to_string());
                existing_folders += exists as usize;
            }
        }
        let mut namer = match naming.as_ref().filter(|_| !rows.is_empty()) {
            Some(n) => {
                n.validate(rows.len())?;
                // เลขรันไล่ตามเวลาที่ถ่าย (ค่าเริ่มต้น) หรือชื่อไฟล์ ไม่ใช่ลำดับที่คลิกเลือก
                rows.sort_by_cached_key(|r| {
                    let taken = (n.order == naming::Order::Taken).then(|| r.taken_at.clone().unwrap_or("9".into()));
                    (taken, r.filename.to_lowercase(), r.photo_id.clone())
                });
                Some(n.namer(rows.len(), &taken))
            }
            None => None,
        };
        let (input_count, before) = (rows.len(), planned);
        for row in rows {
            let job_folder = sources.of(&row);
            let SourceRow {
                photo_id, revision_id, filename, source_path, size, width, height, edited, taken_at, ..
            } = row;
            let planned_name = if Path::new(&source_path).is_file() {
                // RAW และ HEIC ส่งออกเป็น JPEG เสมอ (ผู้รับอาจเปิดไฟล์เดิมไม่ได้) — เหมือนรูปที่แต่ง
                let convert = media::exports_as_jpeg(Path::new(&filename));
                let fit = sizing.fit_with(watermark.is_some() || edited || convert, size, width, height);
                let same_stem = if fit.is_some() { jpeg_name(&filename) } else { filename.clone() };
                let wanted = match &mut namer {
                    Some(namer) => {
                        let (stem, ext) = split_name(&same_stem);
                        let photo = naming::Photo { stem, folder: &job_folder, taken_at: taken_at.as_deref() };
                        format!("{}{}", namer.stem(&photo)?, ext.to_lowercase())
                    }
                    None => same_stem,
                };
                let name = unique_name(&wanted, &mut taken);
                planned += 1;
                if edited {
                    edited_photos.insert(photo_id.clone());
                }
                // HEIC บีบได้เล็กกว่า JPEG มาก สำเนาจึงใหญ่กว่าไฟล์ต้นฉบับได้ (ปกติประมาณไว้ไม่เกินต้นฉบับ)
                let most = if crate::heic::is_heic_path(Path::new(&filename)) { size.saturating_mul(4) } else { size };
                bytes += estimate_bytes(fit, sizing.jpeg_quality(), most, width, height);
                source_bytes += size;
                copied += fit.is_none() as usize;
                resized += sizing.fit_for(size, width, height).is_some() as usize;
                if name != wanted {
                    renamed += 1;
                }
                // ตัวอย่างชื่อ: ให้เห็นรายการที่ถูกเติมเลขท้ายก่อน
                let changed = name != filename;
                if samples.len() < 5 || (changed && samples.iter().filter(|s| s.0).count() < 3) {
                    samples.push((changed, SampleName { source: filename.clone(), output: format!("{prefix}{name}") }));
                }
                Some(format!("{prefix}{name}"))
            } else {
                unavailable += 1;
                None
            };
            if !source_folders.contains(&job_folder) {
                source_folders.push(job_folder);
            }
            photos.insert(photo_id.clone());
            items.push(PlanItem {
                photo_id,
                revision_id,
                filename,
                source_path,
                size,
                planned_name,
                dir: prefix.clone(),
            });
        }
        if let (Some(first), Some(n)) = (namer.and_then(|n| n.first), &naming) {
            let asked = |p: &naming::Part| matches!(p, naming::Part::Number { start, .. } if *start != first);
            number_from = number_from.or(n.parts.iter().any(asked).then_some(first));
        }
        if let Some(person_id) = person_id {
            folders.push(PlanFolder {
                person_id,
                path: prefix.trim_end_matches('/').to_string(),
                input_count,
                planned_count: planned - before,
            });
        }
    }
    samples.sort_by_key(|s| !s.0);
    let samples: Vec<SampleName> = samples.into_iter().take(5).map(|s| s.1).collect();

    let blocked_reason = if from_job && (inside || inside_folder.is_some()) {
        // ตั้งใจให้เป็นกิจกรรมอยู่แล้ว แค่กดคนละปุ่ม
        Some("ปลายทางอยู่ในโฟลเดอร์กิจกรรม ใช้ปุ่ม “ส่งออกเป็นกิจกรรม” ในหน้างานแต่งภาพ หรือเลือกโฟลเดอร์อื่น".to_string())
    } else if inside {
        Some("ปลายทางอยู่ในโฟลเดอร์ที่คลังติดตามอยู่ กรุณาเลือกโฟลเดอร์อื่น เพื่อไม่ให้สำเนาถูกเพิ่มกลับเข้าคลังซ้ำ".to_string())
    } else if items.is_empty() {
        // เฉพาะส่งออกเป็นกิจกรรม: รูปที่ส่งออกไปแล้วและไม่ได้แต่งเพิ่มไม่อยู่ในแผน
        Some("ส่งออกไปที่โฟลเดอร์นี้ครบแล้ว".to_string())
    } else if let Some(folder) = inside_folder {
        Some(format!("โฟลเดอร์ “{folder}” อยู่ในคลังแล้ว ตั้งชื่อโฟลเดอร์อื่น หรือเลือกปลายทางอื่น เพื่อไม่ให้สำเนาถูกเพิ่มกลับเข้าคลังซ้ำ"))
    } else if planned == 0 {
        Some("ต้นฉบับของรูปที่เลือกไม่พร้อมใช้งาน เชื่อมต่อโฟลเดอร์ต้นทางก่อนส่งออก".to_string())
    } else if let Err(e) = probe_writable(dest.ancestors().find(|p| p.is_dir()).unwrap_or(&dest)) {
        Some(e.message)
    } else {
        None
    };

    let plan = ExportPlan {
        plan_id: util::new_id(),
        destination: dest.to_string_lossy().into_owned(),
        input_count: items.len(),
        planned_output_count: planned,
        unavailable_inputs: unavailable,
        renamed_count: renamed,
        estimated_bytes: bytes,
        source_bytes,
        resize: sizing,
        resized_count: resized,
        copied_count: copied,
        watermark: watermark.clone(),
        sample_names: samples,
        source_folders,
        job_folders,
        existing_folders,
        number_from,
        can_start: blocked_reason.is_none(),
        blocked_reason,
        photo_count: photos.len(),
        empty_people,
        needs_models: needs_models(app, &edited_photos)?,
        folders,
        event: event.as_ref().map(|(_, plan)| plan.clone()),
    };
    let mut plans = app.export_plans.lock().unwrap_or_else(|e| e.into_inner());
    plans.retain(|_, p| p.created.elapsed() < PLAN_TTL);
    plans.insert(
        plan.plan_id.clone(),
        PlanData {
            destination: dest,
            event: event.map(|(target, _)| target),
            sizing,
            watermark,
            items,
            folders: plan.folders.len(),
            created: Instant::now(),
        },
    );
    Ok(plan)
}

fn probe_writable(dir: &Path) -> Result<()> {
    let probe = dir.join(format!(".puri-export-probe-{}", util::new_id()));
    OpenOptions::new().write(true).create_new(true).open(&probe)?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

pub fn start(app: &App, plan_id: &str, request_id: &str) -> Result<JobSnapshot> {
    let job_id = {
        let mut conn = app.db();
        if let Some(id) = replay::<String>(&conn, request_id)? {
            return jobs::get(&conn, &id);
        }
        let plan = app
            .export_plans
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(plan_id)
            .filter(|p| p.created.elapsed() < PLAN_TTL)
            .ok_or_else(|| {
                AppError::new("PREVIEW_STALE", "แผนส่งออกหมดอายุแล้ว กรุณาตรวจแผนอีกครั้ง").next("refresh_preview")
            })?;
        let tx = conn.transaction()?;
        let tracked = match &plan.event {
            // ปลายทางอยู่ในคลังได้ แต่ระหว่างที่ดูแผน โฟลเดอร์นั้นอาจถูกเปิดเป็นงานแต่งภาพไปแล้ว
            Some(target) => {
                event_export::check_folder(&tx, Path::new(&target.folder))?;
                std::fs::create_dir_all(&plan.destination)?;
                vec![]
            }
            None => tracked_folders(&tx)?,
        };
        let dirs: HashSet<&str> = plan.items.iter().map(|i| i.dir.as_str()).collect();
        let inside = |dir: &&str| {
            let parts: Vec<String> = dir.split('/').filter(|c| !c.is_empty()).map(String::from).collect();
            let path = folder_path(&plan.destination, &parts);
            tracked.iter().any(|root| path.starts_with(root))
        };
        if dirs.iter().any(inside) {
            return Err(AppError::new("DESTINATION_INSIDE_SOURCE", "ปลายทางอยู่ในโฟลเดอร์ที่คลังติดตามอยู่ กรุณาเลือกโฟลเดอร์อื่น"));
        }
        let (job_id, run_id, now) = (util::new_id(), util::new_id(), util::now());
        let planned = plan.items.iter().filter(|i| i.planned_name.is_some()).count();
        if let Some(w) = &plan.watermark {
            w.validate(&tx)?;
        }
        let mut title =
            match (plan.sizing.long_edge().is_some() || plan.sizing.limit().is_some(), plan.watermark.is_some()) {
                (false, false) => format!("ส่งออกสำเนา {planned} รูป"),
                (true, false) => format!("ส่งออกสำเนาแบบย่อขนาด {planned} รูป"),
                (false, true) => format!("ส่งออกสำเนาใส่ลายน้ำ {planned} รูป"),
                (true, true) => format!("ส่งออกสำเนาแบบย่อขนาดและใส่ลายน้ำ {planned} รูป"),
            };
        if let Some(target) = &plan.event {
            title = format!("ส่งออกเป็นกิจกรรม “{}” {planned} รูป", target.title);
        }
        if plan.folders > 0 {
            title.push_str(&format!(" แยกตามบุคคล {} โฟลเดอร์", plan.folders));
        }
        tx.execute(
            "INSERT INTO jobs(id, kind, state, stage, title, event_id, dedup_key, total, skipped, total_known, created_at, updated_at)
             VALUES (?1, 'export', 'queued', 'copy', ?2, ?3, ?4, ?5, ?6, 1, ?7, ?7)",
            params![
                job_id,
                title,
                plan.event.as_ref().map(|t| &t.job_id),
                format!("export:{run_id}"),
                planned as i64,
                (plan.items.len() - planned) as i64,
                now
            ],
        )?;
        let resize = (plan.sizing != Sizing::default()).then(|| serde_json::to_string(&plan.sizing)).transpose()?;
        let watermark = plan.watermark.as_ref().map(serde_json::to_string).transpose()?;
        let event = plan.event.as_ref().map(serde_json::to_string).transpose()?;
        tx.execute(
            "INSERT INTO export_runs(id, job_id, destination, created_at, resize, watermark, event_target)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![run_id, job_id, plan.destination.to_string_lossy(), now, resize, watermark, event],
        )?;
        for (ord, item) in plan.items.iter().enumerate() {
            tx.execute(
                "INSERT INTO export_items(run_id, ord, photo_id, revision_id, filename, source_path, planned_name, status, source_bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    run_id,
                    ord as i64,
                    item.photo_id,
                    item.revision_id,
                    item.filename,
                    item.source_path,
                    // ต้นฉบับไม่พร้อม: ไม่มีชื่อปลายทาง — เก็บเฉพาะโฟลเดอร์ที่รูปนี้ควรอยู่ (ถ้ามี) ให้รายงานบอกได้ว่าของใคร
                    item.planned_name.clone().or_else(|| (!item.dir.is_empty()).then(|| format!("{}{}", item.dir, item.filename))),
                    if item.planned_name.is_some() { "planned" } else { "unavailable" },
                    item.size as i64
                ],
            )?;
        }
        remember(&tx, request_id, "start_export", &job_id)?;
        db::bump_revision(&tx)?;
        tx.commit()?;
        job_id
    };
    app.worker.wake();
    app.notify(&["jobs", "events"]);
    jobs::get(&app.db(), &job_id)
}

/// rename ที่ไม่เขียนทับไฟล์ปลายทาง (atomic บน APFS/HFS+ ผ่าน `renamex_np(RENAME_EXCL)`)
pub(crate) fn rename_noreplace(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let c =
            |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| std::io::ErrorKind::InvalidInput);
        let (f, t) = (c(from)?, c(to)?);
        // SAFETY: ทั้งสองเป็น C string ที่ปิดท้ายด้วย NUL และมีชีวิตอยู่ตลอดการเรียก
        if unsafe { libc::renamex_np(f.as_ptr(), t.as_ptr(), libc::RENAME_EXCL) } == 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::ENOTSUP) {
            return Err(err);
        }
    }
    // ระบบไฟล์ที่ไม่รองรับ (เช่น exFAT): ตรวจก่อนแล้วค่อย rename
    if to.exists() {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(from, to)
}

struct CopyItem {
    ord: i64,
    photo_id: String,
    revision_id: String,
    filename: String,
    source_path: String,
    planned_name: String,
}

fn revision_changed() -> AppError {
    AppError::new("REVISION_CHANGED", "ไฟล์ต้นฉบับเปลี่ยนหลังจากเพิ่มเข้าคลัง สั่ง “ตรวจรูปใหม่” ก่อนส่งออก").retryable()
}

/// คัดลอก bytes ของต้นฉบับลง `tmp` พร้อม hash ระหว่างคัดลอก แล้วตรวจว่าตรงกับที่คลังรู้จัก
fn write_copy(src: &Path, stamp: media::FileStamp, sha: Option<&str>, tmp: &Path) -> Result<u64> {
    let mut input = File::open(src)?;
    let mut output = OpenOptions::new().write(true).create_new(true).open(tmp)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    let mut total = 0u64;
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        output.write_all(&buf[..n])?;
        total += n as u64;
    }
    if let Ok(modified) = input.metadata().and_then(|m| m.modified()) {
        let _ = output.set_modified(modified);
    }
    output.sync_all()?;
    let same_file = total == stamp.size && media::stamp(src).ok() == Some(stamp);
    if !same_file || sha.is_some_and(|s| s != util::hex(&hasher.finalize())) {
        return Err(revision_changed());
    }
    Ok(total)
}

/// การแต่งของรูปที่จะส่งออก และไฟล์ RAW คู่เมื่อแต่งจาก RAW
pub(crate) struct Edit {
    settings: crate::edit::EditSettings,
    raw: Option<Box<crate::pair::RawBase>>,
}

impl Edit {
    fn load(conn: &Connection, photo_id: &str) -> Result<Option<Edit>> {
        let Some(mut stored) = crate::edit::load(conn, photo_id)? else { return Ok(None) };
        let raw = if stored.settings.from_raw {
            match crate::pair::raw_edit(conn, photo_id)? {
                crate::pair::RawEdit::Ready(base) => Some(base),
                crate::pair::RawEdit::Unusable(why) => return Err(AppError::new("SOURCE_UNAVAILABLE", why)),
                crate::pair::RawEdit::None => {
                    return Err(AppError::new("SOURCE_UNAVAILABLE", "ไม่พบไฟล์ RAW คู่ที่ใช้แต่งรูปนี้"))
                }
            }
        } else {
            None
        };
        if raw.is_some() {
            // ค่าเริ่มต้นเพิ่งคิดใหม่ = ค่าแสงที่แต่งไว้เลื่อนตามแล้ว (pair::store_start)
            stored = crate::edit::load(conn, photo_id)?.unwrap_or(stored);
        }
        Ok(Some(Edit { settings: stored.settings, raw }))
    }
}

fn raw_unavailable(base: &crate::pair::RawBase) -> AppError {
    AppError::new(
        "SOURCE_UNAVAILABLE",
        format!("เปิดไฟล์ RAW คู่ “{}” ไม่ได้ (รูปนี้แต่งจาก RAW) — ต่อไดรฟ์แล้วส่งออกใหม่", util::file_name(&base.raw_path)),
    )
}

/// อ่านต้นฉบับทั้งไฟล์ ตรวจว่าตรงกับที่คลังรู้จัก แล้วเขียนสำเนาที่ย่อแล้วลง `tmp` (เวลาแก้ไขไฟล์เท่าต้นฉบับ)
fn write_resized(
    src: &Path,
    stamp: media::FileStamp,
    sha: Option<&str>,
    (fit, quality): (media::Fit, u8),
    watermark: Option<&media::Watermark>,
    edit: Option<&Edit>,
    tmp: &Path,
) -> Result<u64> {
    let bytes = media::read_file(src)?;
    let same_file = bytes.len() as u64 == stamp.size && media::stamp(src).ok() == Some(stamp);
    if !same_file || sha.is_some_and(|s| s != util::hex(&Sha256::digest(&bytes))) {
        return Err(revision_changed());
    }
    // แต่งจาก RAW คู่: ภาพมาจากไฟล์ RAW (ไม่พร้อม = ส่งออกรูปนี้ไม่ได้ ดีกว่าได้ภาพที่ไม่ได้แต่งโดยไม่รู้ตัว)
    let raw_bytes = match edit.and_then(|e| e.raw.as_deref()) {
        Some(base) => Some(media::read_file(&base.raw_path).map_err(|_| raw_unavailable(base))?),
        None => None,
    };
    let job =
        edit.map(|e| media::ExportEdit { settings: &e.settings, raw: raw_bytes.as_deref().zip(e.raw.as_deref()) });
    let mut jpeg = media::export_jpeg_at(&bytes, fit, quality, watermark, job.as_ref())?;
    // บันทึกใหม่เพื่อลดขนาดอย่างเดียว แต่ไม่เล็กลง (ต้นฉบับบีบไว้มากกว่าแล้ว): ใช้ไฟล์เดิม
    let only_smaller = fit == media::Fit::Original && watermark.is_none() && job.is_none();
    if only_smaller && bytes.starts_with(&[0xFF, 0xD8]) && jpeg.len() >= bytes.len() {
        jpeg = bytes;
    }
    let mut output = OpenOptions::new().write(true).create_new(true).open(tmp)?;
    output.write_all(&jpeg)?;
    if let Ok(modified) = std::fs::metadata(src).and_then(|m| m.modified()) {
        let _ = output.set_modified(modified);
    }
    output.sync_all()?;
    Ok(jpeg.len() as u64)
}

/// ข้อมูลของ revision ที่คลังรู้จัก ใช้ตรวจว่าต้นฉบับไม่เปลี่ยน และตัดสินว่าต้องย่อหรือไม่
pub(crate) struct Revision {
    pub size: i64,
    pub mtime_ns: i64,
    pub sha: Option<String>,
    pub width: u32,
    pub height: u32,
}

pub(crate) fn load_revision(conn: &Connection, revision_id: &str) -> Result<Revision> {
    Ok(conn.query_row(
        "SELECT size, mtime_ns, sha256, width, height FROM photo_revisions WHERE id = ?1",
        [revision_id],
        |r| Ok(Revision { size: r.get(0)?, mtime_ns: r.get(1)?, sha: r.get(2)?, width: r.get(3)?, height: r.get(4)? }),
    )?)
}

/// คืน (ไฟล์ที่สร้าง, จำนวนไบต์ที่เขียน) — ไม่แตะฐานข้อมูล จึงทำหลายรูปพร้อมกันได้
fn copy_one(
    item: &CopyItem,
    rev: &Revision,
    dest: &Path,
    sizing: Sizing,
    watermark: Option<&media::Watermark>,
    edit: Option<&Edit>,
) -> Result<(PathBuf, u64)> {
    let Revision { size, mtime_ns, ref sha, width, height } = *rev;
    let src = Path::new(&item.source_path);
    let stamp = media::stamp(src)?;
    if stamp.size != size as u64 || stamp.mtime_ns != mtime_ns {
        return Err(revision_changed());
    }

    // เขียนไฟล์ชั่วคราวในปลายทางก่อน แล้วค่อยเปลี่ยนเป็นชื่อจริงเมื่อครบ: ไฟล์ชื่อจริงจึงสมบูรณ์เสมอ
    // วิธีย่อตัดสินจากข้อมูลของ revision เดียวกับตอนวางแผน จึงตรงกับนามสกุลที่วางแผนไว้
    let tmp = dest.join(format!(".puri-export-{}.part", util::new_id()));
    let reencode = watermark.is_some() || edit.is_some() || media::exports_as_jpeg(src);
    let written = match sizing.fit_with(reencode, size as u64, width, height) {
        Some(fit) => write_resized(src, stamp, sha.as_deref(), (fit, sizing.jpeg_quality()), watermark, edit, &tmp),
        None => write_copy(src, stamp, sha.as_deref(), &tmp),
    };
    let written = match written {
        Ok(n) => n,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    };

    // ชื่อที่วางแผนไว้อาจมีโฟลเดอร์ย่อย ("คุณกานต์/IMG_0001.jpg") — ต่อ path ทีละชั้น ไม่พึ่งตัวคั่นของระบบ
    // โฟลเดอร์ถูกสร้างเมื่อมีสำเนาแรกที่เขียนสำเร็จเท่านั้น: คนที่ต้นฉบับไม่พร้อมทุกรูปไม่ได้โฟลเดอร์ว่าง
    let (dir, file) = item.planned_name.rsplit_once('/').unwrap_or(("", &item.planned_name));
    let folder = dir.split('/').filter(|c| !c.is_empty()).fold(dest.to_path_buf(), |p, c| p.join(c));
    if !dir.is_empty() {
        if let Err(e) = std::fs::create_dir_all(&folder) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.into());
        }
    }
    let mut name = file.to_string();
    let mut attempt = 2;
    loop {
        let target = folder.join(&name);
        match rename_noreplace(&tmp, &target) {
            Ok(()) => return Ok((target, written)),
            // มีไฟล์ชื่อนี้เกิดขึ้นหลังวางแผน: เติมเลขท้ายต่อ ไม่เขียนทับ
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempt < 10_000 => {
                let (stem, ext) = split_name(file);
                name = format!("{stem} ({attempt}){ext}");
                attempt += 1;
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e.into());
            }
        }
    }
}

pub(crate) fn run(ctx: &JobCtx) -> Result<Outcome> {
    let conn = ctx.conn;
    let (run_id, destination, resize, watermark): (String, String, Option<String>, Option<String>) = conn.query_row(
        "SELECT id, destination, resize, watermark FROM export_runs WHERE job_id = ?1",
        [&ctx.job.id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let sizing: Sizing = resize.as_deref().map(serde_json::from_str).transpose()?.unwrap_or_default();
    let dest = PathBuf::from(destination);
    if !dest.is_dir() {
        return Ok(Outcome::Blocked("โฟลเดอร์ปลายทางไม่พร้อมใช้งาน เชื่อมต่อไดรฟ์แล้วสั่งทำต่อ".into()));
    }
    // โหลดโลโก้ครั้งเดียวต่องาน · ถูกลบไปแล้ว: ไม่ส่งออกสำเนาที่ไม่มีลายน้ำแทนโดยไม่บอก
    let watermark = match watermark.as_deref().map(serde_json::from_str::<WatermarkSpec>).transpose()? {
        Some(spec) => match spec.load(conn)? {
            Some(w) => Some(w),
            None => {
                return Ok(Outcome::Blocked(
                    "ไม่พบลายน้ำที่เลือก (ถูกลบออกจากรายการแล้ว) ยกเลิกงานนี้แล้วส่งออกใหม่พร้อมเลือกลายน้ำ".into(),
                ))
            }
        },
        None => None,
    };
    let watermark = watermark.as_ref();
    let items: Vec<CopyItem> = conn
        .prepare(
            "SELECT ord, photo_id, revision_id, filename, source_path, planned_name FROM export_items
             WHERE run_id = ?1 AND status = 'planned' ORDER BY ord",
        )?
        .query_map([&run_id], |r| {
            Ok(CopyItem {
                ord: r.get(0)?,
                photo_id: r.get(1)?,
                revision_id: r.get(2)?,
                filename: r.get(3)?,
                source_path: r.get(4)?,
                planned_name: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;

    let (mut done, mut failed) = (ctx.job.done, ctx.job.failed);
    let total = done + failed + items.len() as i64;
    let mut last_flush = Instant::now();
    // ทำทีละชุดพร้อมกันหลายรูป (การย่อใช้ CPU มาก) · จำกัดไว้ 4 เพื่อคุมหน่วยความจำของภาพที่ถอดรหัสค้างไว้
    // ฐานข้อมูลอ่าน/เขียนในเธรดนี้เท่านั้น · หยุด/ยกเลิกมีผลหลังชุดที่กำลังทำ
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4);
    for chunk in items.chunks(workers) {
        let c = ctx.control()?;
        if c != Control::Continue {
            ctx.progress(total, done, failed, ctx.job.skipped, true)?;
            return Ok(JobCtx::outcome_for(c));
        }
        // การแต่งที่สำเนานี้ใช้ — จำไว้กับสำเนา เพราะผู้ใช้แต่งต่อหลังส่งออกได้
        let mut edits: Vec<String> = Vec::with_capacity(chunk.len());
        // revision และการแต่ง อ่านในเธรดนี้ (ฐานข้อมูลอยู่เธรดเดียว) ก่อนแบ่งงานย่อ
        let prepared: Vec<Result<(Revision, Option<Edit>)>> = chunk
            .iter()
            .map(|item| {
                let loaded = Edit::load(conn, &item.photo_id);
                edits.push(match &loaded {
                    Ok(Some(e)) => serde_json::to_string(&e.settings).unwrap_or_else(|_| UNEDITED.into()),
                    _ => UNEDITED.into(),
                });
                let mut edit = loaded?;
                // Mask ตัวคน (DECISIONS ข้อ 40) ตัวผอม (ข้อ 41) และลบคน/สิ่งของ (ข้อ 42): คิดภาพน้ำหนักและฉากที่เติมก่อน ทีละรูป
                // — คิดไม่ได้ = ส่งออกรูปนี้ไม่ได้ ดีกว่าได้ภาพที่ขาดส่วนที่แต่งไว้โดยไม่รู้ตัว
                if let Some(e) = edit.as_mut() {
                    let (cache, source, from_raw) =
                        (ctx.cache_dir(), Path::new(&item.source_path), e.settings.from_raw);
                    let base = |edge: u32| {
                        if from_raw {
                            let (base, rev) = crate::assets::raw_frame_base(conn, &item.photo_id)?;
                            crate::subject::base_image(cache, source, Some((&base, &rev)), edge)
                        } else {
                            crate::subject::base_image(cache, source, None, edge)
                        }
                    };
                    let state = &ctx.ai().subject;
                    crate::subject::attach_all(state, cache, &item.revision_id, source, &base, &mut e.settings, true)?;
                }
                Ok((load_revision(conn, &item.revision_id)?, edit))
            })
            .collect();
        let results: Vec<Result<(PathBuf, u64)>> = std::thread::scope(|scope| {
            let handles: Vec<_> = chunk
                .iter()
                .zip(prepared)
                .map(|(item, prepared)| {
                    let dest = &dest;
                    scope.spawn(move || {
                        prepared.and_then(|(rev, edit)| copy_one(item, &rev, dest, sizing, watermark, edit.as_ref()))
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join().unwrap_or_else(|_| Err(AppError::internal("สร้างสำเนารูปนี้ไม่สำเร็จ (ตัวประมวลผลภาพหยุดทำงาน)")))
                })
                .collect()
        });
        for ((item, edit), result) in chunk.iter().zip(edits).zip(results) {
            match result {
                Ok((path, written)) => {
                    done += 1;
                    conn.execute(
                        "UPDATE export_items SET status = 'copied', output_path = ?3, output_bytes = ?4, edit = ?5
                         WHERE run_id = ?1 AND ord = ?2",
                        params![run_id, item.ord, path.to_string_lossy(), written as i64, edit],
                    )?;
                }
                Err(e) => {
                    failed += 1;
                    conn.execute(
                        "UPDATE export_items SET status = 'failed', error = ?3 WHERE run_id = ?1 AND ord = ?2",
                        params![run_id, item.ord, e.message],
                    )?;
                    ctx.error(Some(&item.photo_id), &item.filename, &e)?;
                }
            }
        }
        if last_flush.elapsed() >= Duration::from_millis(250) {
            last_flush = Instant::now();
            ctx.progress(total, done, failed, ctx.job.skipped, true)?;
        }
    }
    ctx.progress(total, done, failed, ctx.job.skipped, true)?;
    event_export::finish(ctx, &run_id)?;
    Ok(Outcome::Done)
}

/// `export_items.edit` ของสำเนาที่ไม่ได้แต่ง
const UNEDITED: &str = "{}";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportItem {
    pub photo_id: String,
    pub filename: String,
    pub status: String,
    pub output_path: Option<String>,
    pub error: Option<String>,
    /// โฟลเดอร์ย่อยใต้ปลายทางของรูปนี้ (ส่งออกแยกตามบุคคล) เช่น "งานอบรม AI/คุณกานต์"
    pub folder: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportReport {
    pub job_id: String,
    pub destination: String,
    pub input_count: usize,
    pub copied: usize,
    pub failed: usize,
    pub unavailable: usize,
    pub cancelled: usize,
    pub resize: Sizing,
    pub watermark: Option<WatermarkSpec>,
    /// ขนาดรวมของต้นฉบับและของสำเนา (เฉพาะรูปที่ส่งออกสำเร็จ)
    pub source_bytes: u64,
    pub output_bytes: u64,
    /// จำนวนโฟลเดอร์ย่อยของงานนี้ (0 = ทุกไฟล์อยู่ที่ปลายทางตรง ๆ)
    pub folder_count: usize,
    /// โฟลเดอร์ที่ “เปิดโฟลเดอร์ปลายทาง” พาไป: โฟลเดอร์ย่อยเมื่อมีโฟลเดอร์เดียวและถูกสร้างแล้ว
    pub output_folder: String,
    /// กิจกรรมที่ได้จากการส่งออกนี้ (ถ้ายังอยู่ในคลัง)
    pub event: Option<event_export::EventRef>,
    pub items: Vec<ReportItem>,
}

/// รายงานผลครบทุกรูปที่เลือก (N inputs): สำเร็จ / ผิดพลาด / ต้นฉบับไม่พร้อม / ถูกยกเลิก
pub fn report(conn: &Connection, job_id: &str) -> Result<ExportReport> {
    let (run_id, destination, resize, watermark): (String, String, Option<String>, Option<String>) = conn
        .query_row("SELECT id, destination, resize, watermark FROM export_runs WHERE job_id = ?1", [job_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .optional()?
        .ok_or_else(|| AppError::not_found("งานส่งออก"))?;
    let resize: Sizing = resize.as_deref().map(serde_json::from_str).transpose()?.unwrap_or_default();
    let watermark: Option<WatermarkSpec> = watermark.as_deref().map(serde_json::from_str).transpose()?;
    // งานที่ทำก่อนมีคอลัมน์ output_bytes คัดลอกไฟล์เดิมเสมอ: ขนาดสำเนาเท่าต้นฉบับ
    // งานที่ทำก่อนมี source_bytes ใช้ขนาดปัจจุบันของ revision (ตรงเว้นแต่ต้นฉบับถูกย่อในที่เดิมภายหลัง)
    let (source_bytes, output_bytes): (i64, i64) = conn.query_row(
        "SELECT COALESCE(SUM(COALESCE(i.source_bytes, r.size)), 0), COALESCE(SUM(COALESCE(i.output_bytes, r.size)), 0)
         FROM export_items i JOIN photo_revisions r ON r.id = i.revision_id
         WHERE i.run_id = ?1 AND i.status = 'copied'",
        [&run_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let items: Vec<ReportItem> = conn
        .prepare(
            "SELECT photo_id, filename, status, output_path, error, planned_name FROM export_items WHERE run_id = ?1 ORDER BY ord",
        )?
        .query_map([&run_id], |r| {
            let planned: Option<String> = r.get(5)?;
            Ok(ReportItem {
                photo_id: r.get(0)?,
                filename: r.get(1)?,
                status: r.get(2)?,
                output_path: r.get(3)?,
                error: r.get(4)?,
                folder: planned.and_then(|p| p.rsplit_once('/').map(|(dir, _)| dir.to_string())),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let count = |s: &str| items.iter().filter(|i| i.status == s).count();
    let folders: HashSet<&str> = items.iter().filter_map(|i| i.folder.as_deref()).collect();
    let output_folder = match folders.iter().next() {
        Some(dir) if folders.len() == 1 => dir.split('/').fold(PathBuf::from(&destination), |p, c| p.join(c)),
        _ => PathBuf::from(&destination),
    };
    let output_folder =
        if output_folder.is_dir() { output_folder.to_string_lossy().into_owned() } else { destination.clone() };
    Ok(ExportReport {
        job_id: job_id.to_string(),
        destination,
        input_count: items.len(),
        copied: count("copied"),
        failed: count("failed"),
        unavailable: count("unavailable"),
        cancelled: count("cancelled"),
        resize,
        watermark,
        source_bytes: source_bytes as u64,
        output_bytes: output_bytes as u64,
        folder_count: folders.len(),
        output_folder,
        event: event_export::result(conn, &run_id)?,
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_are_safe_on_mac_and_windows() {
        let name = |s: &str| folder_name(s, "ไม่มีชื่อ");
        assert_eq!(name("คุณกานต์"), "คุณกานต์");
        assert_eq!(name("ดร.ดาว/ทีม \"ก\""), "ดร.ดาว ทีม ก", "จุดกลางชื่ออยู่ ตัวคั่น path และเครื่องหมายคำพูดเป็นช่องว่าง");
        assert_eq!(name("a\\b:c*d?e<f>g|h"), "a b c d e f g h");
        assert_eq!(name("  คุณ \t มะลิ . "), "คุณ มะลิ", "ไม่ลงท้ายด้วยจุดหรือช่องว่าง (Windows ตัดทิ้งเอง)");
        assert_eq!(name("..hidden"), "hidden");
        for empty in ["", " ", ".", "..", "/", "\\..\\"] {
            assert_eq!(name(empty), "ไม่มีชื่อ", "{empty:?}");
        }
        assert_eq!(name("CON"), "_CON");
        assert_eq!(name("nul.txt"), "_nul.txt");
        assert_eq!(name("com1 . x"), "_com1 . x");
        assert_eq!(name("CONSOLE"), "CONSOLE");
        let long = name(&"ก".repeat(200));
        assert_eq!(long.chars().count(), 80);
        assert_eq!(name(&format!("{}. x", "ก".repeat(79))), "ก".repeat(79), "ตัดความยาวแล้วไม่เหลือจุดท้ายชื่อ");
    }

    #[test]
    fn folders_with_the_same_name_get_a_number() {
        let mut taken = HashSet::from(["สมชาย".to_string()]);
        assert_eq!(unique_folder("สมชาย", &mut taken), "สมชาย (2)");
        assert_eq!(unique_folder("สมชาย", &mut taken), "สมชาย (3)");
        assert_eq!(unique_folder("Dr.Dao", &mut taken), "Dr.Dao");
        assert_eq!(unique_folder("dr.dao", &mut taken), "dr.dao (2)", "ไม่สนตัวพิมพ์ และไม่แทรกเลขก่อนจุดในชื่อ");
    }
}
