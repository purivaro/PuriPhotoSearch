//! ภาพตัวอย่างสดของหน้าแต่งภาพ (DECISIONS ข้อ 30): Rust วาดด้วยฟังก์ชันชุดเดียวกับภาพที่บันทึก แล้วส่งพิกเซลให้หน้าเว็บ
//!
//! ภาพต้นทางของรูปที่กำลังแต่ง (asset `original` หรือ `rawframe` แบบเดียวกับที่หน้าเว็บเคยถอดเอง ด้านยาวไม่เกิน
//! [`SOURCE_EDGE`]) ถอดครั้งเดียวแล้วเก็บไว้ · แต่ละเฟรมสุ่มส่วนที่เห็น (`view` ของกรอบหลังปรับเอียง) ตามขนาด canvas แล้วทำ
//! แสงสี → Texture/Clarity/Dehaze → ปรับเฉพาะส่วน ด้วย [`crate::adjust::apply_pixels`] และ [`crate::masks::apply_showing`]
//! ตัวเดียวกับไฟล์ที่ส่งออก · ทุกขั้นแบ่งแถวให้ทุกแกน
//!
//! หลอดดูดสี (สมดุลแสงขาวจากจุดสีเทา) และปรับอัตโนมัติคิดจากภาพต้นทางเดียวกันนี้
//!
//! ช่องขยาย 100% ([`loupe`] — DECISIONS ข้อ 49) ใช้ภาพเต็มขนาดของรูปแทน: ส่วนเล็ก ๆ ของภาพที่จะบันทึก พิกเซลต่อพิกเซล

use crate::adjust::{Adjust, Profile};
use crate::edit::{EditSettings, Geometry, Rect};
use crate::error::{AppError, Result};
use crate::App;
use image::RgbImage;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

/// ด้านยาวสูงสุดของภาพต้นทาง (เท่าที่หน้าแต่งภาพเคยใช้)
pub const SOURCE_EDGE: u32 = 2400;
/// ขนาด canvas และช่องขยายสูงสุดต่อด้านที่วาดให้
const MAX_CANVAS: u32 = 8192;
/// ภาพย่อของแผงฟิลเตอร์ในคำขอเดียว: จำนวนแบบ และด้านยาวของแต่ละภาพ
const MAX_LOOKS: usize = 64;
const MAX_LOOK_EDGE: u32 = 640;
const FULL: Rect = Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };

/// ภาพต้นทางของหน้าแต่งภาพ: ไฟล์ของรูป หรือภาพจาก RAW คู่ในกรอบของ JPEG (DECISIONS ข้อ 26)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Original,
    Rawframe,
}

impl SourceKind {
    fn asset(self) -> &'static str {
        match self {
            SourceKind::Original => "original",
            SourceKind::Rawframe => "rawframe",
        }
    }
}

/// คำขอภาพหนึ่งเฟรม
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub photo_id: String,
    pub source: SourceKind,
    pub settings: EditSettings,
    /// ขนาด canvas (พิกเซล)
    pub width: u32,
    pub height: u32,
    /// ส่วนของกรอบหลังปรับเอียง (ยังไม่ตัด) ที่ canvas แสดง: แท็บตัดและหมุน = ทั้งกรอบ · แท็บอื่น = กรอบตัด
    pub view: Rect,
    /// canvas คือกรอบที่ตัดแล้วทั้งกรอบ (คิด Vignette) — แท็บตัดและหมุนไม่ใช่
    #[serde(default)]
    pub whole: bool,
    /// false = ภาพก่อนปรับ (กดค้างดูภาพก่อน)
    #[serde(default = "yes")]
    pub adjust: bool,
    /// แสดงบริเวณของ Mask นี้เป็นสีแดงทับ
    #[serde(default)]
    pub show: Option<String>,
    /// ภาพย่อของแผงฟิลเตอร์ (DECISIONS ข้อ 97): แทนฟิลเตอร์ของรูป วาดภาพเดียวกันใส่แต่ละแบบในรายการนี้ ต่อกันตามลำดับ
    /// (แต่งภาพครั้งเดียว แล้วใส่ฟิลเตอร์ทีละแบบ) · ว่าง = ภาพเดียวตามปกติ
    #[serde(default)]
    pub looks: Vec<crate::filters::Filter>,
}

fn yes() -> bool {
    true
}

/// จุดบนส่วนที่เห็น (สัดส่วนของ canvas) สำหรับหลอดดูดสี
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointRequest {
    pub photo_id: String,
    pub source: SourceKind,
    pub settings: EditSettings,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
}

/// ภาพต้นทางที่ถอดไว้แล้ว + ภาพย่อทีละครึ่ง (ใช้เมื่อ canvas เล็กกว่าภาพมาก ไม่ให้ภาพแตกเป็นรอยหยัก)
pub(crate) struct Source {
    key: (String, SourceKind, String),
    profile: Profile,
    levels: Mutex<Vec<Arc<RgbImage>>>,
    /// ช่องขยาย 100%: ภาพที่แต่งแล้วทั้งภาพล่าสุด (ค่าที่แต่งเป็น JSON, พิกเซล RGBA) — ใช้เมื่อการแต่งต้องคิดจากทั้งภาพ
    whole: Mutex<Option<(String, Arc<Vec<u8>>)>>,
}

impl Source {
    fn level(&self, k: usize) -> Arc<RgbImage> {
        let mut levels = self.levels.lock().unwrap_or_else(|e| e.into_inner());
        while levels.len() <= k {
            let next = halve(levels.last().expect("ระดับแรกมีเสมอ"));
            levels.push(Arc::new(next));
        }
        levels[k].clone()
    }

    fn size(&self) -> (u32, u32) {
        self.level(0).dimensions()
    }
}

/// ย่อครึ่งด้วยค่าเฉลี่ย 2×2 (พิกเซลท้ายที่ไม่ครบคู่ใช้เท่าที่มี)
fn halve(img: &RgbImage) -> RgbImage {
    let (w, h) = img.dimensions();
    let (nw, nh) = (w.div_ceil(2).max(1), h.div_ceil(2).max(1));
    let src = img.as_raw();
    let mut out = vec![0u8; (nw * nh * 3) as usize];
    out.par_chunks_mut((nw * 3) as usize).enumerate().for_each(|(y, line)| {
        let (y0, y1) = (2 * y as u32, (2 * y as u32 + 1).min(h - 1));
        for x in 0..nw {
            let (x0, x1) = (2 * x, (2 * x + 1).min(w - 1));
            for c in 0..3 {
                let at = |xx: u32, yy: u32| src[((yy * w + xx) * 3) as usize + c] as u32;
                line[(x * 3) as usize + c] = ((at(x0, y0) + at(x1, y0) + at(x0, y1) + at(x1, y1) + 2) / 4) as u8;
            }
        }
    });
    RgbImage::from_raw(nw, nh, out).expect("ขนาดตรง")
}

/// ภาพต้นทางของรูป (ถอดครั้งแรกแล้วเก็บไว้ รูปที่กำลังแต่งรูปเดียว)
fn source(app: &App, photo_id: &str, kind: SourceKind) -> Result<Arc<Source>> {
    let (revision, path) = {
        let conn = app.db();
        let revision: String = conn
            .query_row("SELECT current_revision_id FROM photos WHERE id = ?1", [photo_id], |r| r.get(0))
            .map_err(|_| AppError::not_found("รูป"))?;
        (revision, crate::catalog::photo_path(&conn, photo_id)?)
    };
    let key = (photo_id.to_string(), kind, revision);
    if let Some(s) = app.editor_source.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|s| s.key == key) {
        return Ok(s.clone());
    }
    let asset = crate::assets::resolve(app, &format!("{}/{photo_id}", kind.asset()))?;
    let img = crate::media::decode_upright(&asset.bytes, SOURCE_EDGE)?.into_rgb8();
    let (w, h) = img.dimensions();
    // ขนาดเดียวกับที่หน้าเว็บเคยย่อ: ด้านยาวไม่เกิน SOURCE_EDGE
    let scale = (SOURCE_EDGE as f64 / w.max(h) as f64).min(1.0);
    let (nw, nh) = (((w as f64 * scale).round() as u32).max(1), ((h as f64 * scale).round() as u32).max(1));
    let img = if (nw, nh) == (w, h) {
        img
    } else {
        image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Lanczos3)
    };
    // RAW (ภาพต้นทางเป็นโทนตั้งต้นของ RAW) คิดแสงสีด้วยสูตรของ RAW — DECISIONS ข้อ 25
    let profile = if kind == SourceKind::Rawframe || crate::raw::is_raw_path(std::path::Path::new(&path)) {
        Profile::Raw
    } else {
        Profile::Display
    };
    let source = Arc::new(Source { key, profile, levels: Mutex::new(vec![Arc::new(img)]), whole: Mutex::new(None) });
    *app.editor_source.lock().unwrap_or_else(|e| e.into_inner()) = Some(source.clone());
    // เปลี่ยนรูปแล้ว: ภาพเต็มขนาดของรูปก่อนหน้าไม่ใช้อีก
    let mut full = app.editor_full.lock().unwrap_or_else(|e| e.into_inner());
    if full.as_ref().is_some_and(|f| f.key != source.key) {
        *full = None;
    }
    Ok(source)
}

/// ภาพเต็มขนาดของรูป (ช่องขยาย 100%): ไฟล์ของรูปถอดทุกพิกเซล · RAW ล้างเต็มขนาดเป็นโทนตั้งต้น · แต่งจาก RAW คู่ =
/// ภาพจาก RAW ในกรอบของ JPEG เต็มขนาด — ภาพเดียวกับที่ไฟล์ส่งออกเริ่มต้น (ไม่ใช่ภาพย่อที่ตัวอย่างสดใช้) · เก็บไว้รูปเดียว
fn full_source(app: &App, photo_id: &str, kind: SourceKind) -> Result<Arc<Source>> {
    let (revision, path) = {
        let conn = app.db();
        let revision: String = conn
            .query_row("SELECT current_revision_id FROM photos WHERE id = ?1", [photo_id], |r| r.get(0))
            .map_err(|_| AppError::not_found("รูป"))?;
        (revision, crate::catalog::photo_path(&conn, photo_id)?)
    };
    let key = (photo_id.to_string(), kind, revision);
    if let Some(s) = app.editor_full.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|s| s.key == key) {
        return Ok(s.clone());
    }
    let (img, profile) = match kind {
        SourceKind::Rawframe => {
            crate::pair::ensure_start(app, photo_id)?;
            let (base, _) = { crate::assets::raw_frame_base(&app.db(), photo_id)? };
            let raw = crate::media::read_file(&base.raw_path).map_err(|_| AppError::source_unavailable())?;
            let plain = EditSettings { from_raw: true, ..Default::default() };
            (crate::pair::render(&raw, &base, &plain, u32::MAX)?, Profile::Raw)
        }
        SourceKind::Original => {
            let path = std::path::Path::new(&path);
            let bytes = crate::media::read_file(path).map_err(|_| AppError::source_unavailable())?;
            (crate::media::decode_upright(&bytes, u32::MAX)?.into_rgb8(), crate::assets::profile_of(path))
        }
    };
    let source = Arc::new(Source { key, profile, levels: Mutex::new(vec![Arc::new(img)]), whole: Mutex::new(None) });
    *app.editor_full.lock().unwrap_or_else(|e| e.into_inner()) = Some(source.clone());
    Ok(source)
}

/// ปิดช่องขยาย 100% ของรูป: คืนหน่วยความจำของภาพเต็มขนาด (ถ้าช่องของรูปอื่นเปิดไปแล้ว ไม่แตะ)
pub fn close_loupe(app: &App, photo_id: &str) {
    let mut full = app.editor_full.lock().unwrap_or_else(|e| e.into_inner());
    if full.as_ref().is_some_and(|f| f.key.0 == photo_id) {
        *full = None;
    }
}

/// เรขาคณิตของส่วนที่เห็น: ภาพต้นทาง → หมุน/เอียงตามที่แต่ง → ส่วน `view`
fn view_geometry(src: (u32, u32), s: &EditSettings, view: Rect) -> Geometry {
    Geometry::new(
        src.0,
        src.1,
        &EditSettings { rotate: s.rotate, straighten: s.straighten, crop: Some(view), ..Default::default() },
    )
}

/// สุ่มส่วนที่เห็นของภาพต้นทางลง canvas `w`×`h` (RGBA) แบบ bilinear จากระดับย่อที่ใกล้ขนาด canvas
/// · หน้าเรียว/หน้าผอมและตัวผอมของ `retouch` ใส่ตอนสุ่ม (ภาพที่บันทึกทำบนภาพเดิมก่อนตัด/หมุน — จุดต้นทางเดียวกัน)
fn sample(
    src: &Source,
    g: &Geometry,
    w: usize,
    h: usize,
    retouch: Option<&crate::retouch::Retouch>,
    removals: &[crate::remove::Removal],
) -> Vec<u8> {
    let (sw, sh) = src.size();
    // พิกเซลของภาพต้นทางต่อหนึ่งพิกเซลของ canvas (วัดตามแนวนอนและแนวตั้งที่กลางภาพ)
    let at = |x: f64, y: f64| {
        let (u, v) = g.inverse(x / w as f64, y / h as f64);
        (u * sw as f64, v * sh as f64)
    };
    let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
    let (a, b, c) = (at(cx, cy), at(cx + 1.0, cy), at(cx, cy + 1.0));
    let step = ((b.0 - a.0).hypot(b.1 - a.1)).min((c.0 - a.0).hypot(c.1 - a.1));
    let level = if step > 1.0 { (step.log2().floor() as usize).min(8) } else { 0 };
    let img = src.level(level);
    let (lw, lh) = img.dimensions();
    let raw = img.as_raw();
    let original = |u: f64, v: f64| -> [f64; 3] {
        let fx = (u * lw as f64 - 0.5).clamp(0.0, (lw - 1) as f64);
        let fy = (v * lh as f64 - 0.5).clamp(0.0, (lh - 1) as f64);
        let (x0, y0) = (fx.floor() as u32, fy.floor() as u32);
        let (x1, y1) = ((x0 + 1).min(lw - 1), (y0 + 1).min(lh - 1));
        let (tx, ty) = (fx - x0 as f64, fy - y0 as f64);
        let px = |xx: u32, yy: u32, c: usize| raw[((yy * lw + xx) * 3) as usize + c] as f64;
        std::array::from_fn(|c| {
            let top = px(x0, y0, c) * (1.0 - tx) + px(x1, y0, c) * tx;
            let bottom = px(x0, y1, c) * (1.0 - tx) + px(x1, y1, c) * tx;
            top * (1.0 - ty) + bottom * ty
        })
    };
    // ลบคน/สิ่งของ (DECISIONS ข้อ 42) ทำบนภาพเดิมก่อน — ตัวผอมนำสีจากภาพหลังลบ
    let fetch = |u: f64, v: f64| crate::remove::apply(removals, u, v, original(u, v), crate::body::Space::Bytes, 255.0);
    // ตัวผอม (DECISIONS ข้อ 41) ใช้ได้เมื่อแนบภาพน้ำหนักและฉากหลังที่เติมไว้แล้ว
    let body = retouch.and_then(crate::retouch::Retouch::body_plan);
    let moved = retouch.and_then(|r| r.warp(sw as f64 / sh as f64));
    let mut out = vec![0u8; w * h * 4];
    out.par_chunks_mut(w * 4).enumerate().for_each(|(y, line)| {
        for x in 0..w {
            let (u, v) = g.inverse((x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64);
            let (u, v) = moved.as_ref().map_or((u, v), |m| m.face_point(u, v));
            let value = match body {
                Some((amount, plan)) => plan.sample(amount, u, v, crate::body::Space::Bytes, 255.0, fetch),
                None => fetch(u, v),
            };
            for c in 0..3 {
                line[x * 4 + c] = value[c].round().clamp(0.0, 255.0) as u8;
            }
            line[x * 4 + 3] = 255;
        }
    });
    out
}

fn check_view(v: &Rect) -> Result<()> {
    let ok = [v.x, v.y, v.w, v.h].iter().all(|x| x.is_finite())
        && v.w > 0.0
        && v.h > 0.0
        && v.x >= -1e-6
        && v.y >= -1e-6
        && v.x + v.w <= 1.0 + 1e-6
        && v.y + v.h <= 1.0 + 1e-6;
    if ok {
        Ok(())
    } else {
        Err(AppError::invalid("ส่วนที่แสดงของภาพไม่ถูกต้อง"))
    }
}

/// ภาพตัวอย่างหนึ่งเฟรม: พิกเซล RGBA ขนาด `width`×`height`
pub fn render(app: &App, req: &Request) -> Result<Vec<u8>> {
    if req.width == 0 || req.height == 0 || req.width > MAX_CANVAS || req.height > MAX_CANVAS {
        return Err(AppError::invalid("ขนาดภาพตัวอย่างไม่ถูกต้อง"));
    }
    check_view(&req.view)?;
    req.settings.validate()?;
    if req.looks.len() > MAX_LOOKS || (!req.looks.is_empty() && req.width.max(req.height) > MAX_LOOK_EDGE) {
        return Err(AppError::invalid("ขอภาพย่อของฟิลเตอร์มากเกินไป"));
    }
    req.looks.iter().try_for_each(crate::filters::Filter::validate)?;
    let src = source(app, &req.photo_id, req.source)?;
    if req.settings.needs_prepare() {
        // Mask ตัวคน / ตัวผอม / ลบคน: ใช้ภาพน้ำหนักและฉากที่เติมไว้แล้ว (หน้าแต่งภาพสั่งคิดก่อนด้วย prepare_subject / prepare_removals)
        // — ยังไม่มี = ยังไม่เห็นผลของส่วนนั้น · ฉากหลังที่เติมเป็นของภาพต้นทางที่ใช้อยู่ (ไฟล์ของรูป หรือภาพจาก RAW คู่)
        let mut req = req.clone();
        req.settings.from_raw = req.source == SourceKind::Rawframe;
        crate::subject::prepare(app, &req.photo_id, &mut req.settings, false);
        return Ok(render_from(&src, &req));
    }
    Ok(render_from(&src, req))
}

/// เส้นแปรงที่เพิ่งระบายบนภาพที่เห็น (DECISIONS ข้อ 69)
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointsRequest {
    pub photo_id: String,
    pub source: SourceKind,
    pub settings: EditSettings,
    /// จุดของเส้น — สัดส่วนบนกรอบของภาพเดิม ตามที่ UI แปลงจากจอ (ยังไม่รู้ว่ารีทัชขยับเนื้อภาพ)
    pub points: Vec<[f64; 2]>,
}

/// จุดที่ระบายบนภาพที่เห็น → จุดบนภาพเดิมของเนื้อภาพตรงนั้น: รีทัช (หน้าเรียว/หน้าผอม ตัวผอม) ขยับเนื้อภาพไปแล้ว เส้นที่เก็บต้องเป็นจุด
/// บนภาพเดิม จึงอยู่ใต้แปรงพอดีและตามตัวคนไปเมื่อเปลี่ยนระดับภายหลัง ([`crate::retouch::Warp::origin`]) ·
/// ใช้สิ่งที่คิดไว้แล้วเท่ากับตัวอย่างสดที่ผู้ใช้เห็น (ตัวผอมที่ยังเตรียมรูปไม่เสร็จ = ภาพยังไม่ขยับ จุดจึงไม่ขยับ)
pub fn brush_points(app: &App, req: &PointsRequest) -> Result<Vec<[f64; 2]>> {
    if req.points.len() > crate::brush::MAX_POINTS || req.points.iter().flatten().any(|v| !v.is_finite()) {
        return Err(AppError::invalid("จุดของเส้นที่ระบายไม่ถูกต้อง"));
    }
    req.settings.validate()?;
    if !req.settings.has_retouch() {
        return Ok(req.points.clone());
    }
    let (sw, sh) = source(app, &req.photo_id, req.source)?.size();
    let mut settings = req.settings.clone();
    settings.from_raw = req.source == SourceKind::Rawframe;
    crate::subject::prepare(app, &req.photo_id, &mut settings, false);
    let moved = settings.retouch.as_ref().and_then(|r| r.warp(sw as f64 / sh as f64));
    let Some(moved) = moved else { return Ok(req.points.clone()) };
    Ok(req.points.iter().map(|&[u, v]| <[f64; 2]>::from(moved.origin(u, v))).collect())
}

/// ภาพตัวอย่างจากภาพต้นทางในหน่วยความจำ — เหมือน [`render`] โดยไม่อ่านฐานข้อมูล (เทสต์ `tests/preview_parity.rs`)
#[doc(hidden)]
pub fn render_image(src: &RgbImage, profile: Profile, req: &Request) -> Vec<u8> {
    render_from(&memory_source(src, profile), req)
}

fn memory_source(src: &RgbImage, profile: Profile) -> Source {
    Source {
        key: (String::new(), SourceKind::Original, String::new()),
        profile,
        levels: Mutex::new(vec![Arc::new(src.clone())]),
        whole: Mutex::new(None),
    }
}

// ───────────────────────── ช่องขยาย 100% ─────────────────────────

/// คำขอช่องขยาย 100% (DECISIONS ข้อ 49): ส่วน `width`×`height` พิกเซลของภาพที่แต่งเต็มขนาด รอบจุด (`x`, `y`)
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoupeRequest {
    pub photo_id: String,
    pub source: SourceKind,
    pub settings: EditSettings,
    /// จุดกลางของช่อง เป็นสัดส่วนของภาพที่ตัดแล้ว
    pub x: f64,
    pub y: f64,
    /// ขนาดช่อง เป็นพิกเซลของภาพเต็มขนาด
    pub width: u32,
    pub height: u32,
    /// false = ภาพก่อนปรับ
    #[serde(default = "yes")]
    pub adjust: bool,
}

/// ส่วนของภาพที่แต่งเต็มขนาด พิกเซลต่อพิกเซล
pub struct Loupe {
    /// RGBA ขนาด `width`×`height`
    pub pixels: Vec<u8>,
    /// ขนาดที่ได้ (เล็กกว่าที่ขอเมื่อภาพเล็กกว่าช่อง)
    pub width: u32,
    pub height: u32,
    /// มุมซ้ายบนของช่องในภาพที่แต่งเต็มขนาด (ชิดขอบแล้วไม่เลยออกนอกภาพ)
    pub x: u32,
    pub y: u32,
    /// ขนาดของภาพที่แต่งเต็มขนาด
    pub full: (u32, u32),
}

impl Loupe {
    /// หัว 24 ไบต์ (กว้าง สูง x y กว้างเต็ม สูงเต็ม — u32 little-endian) ตามด้วยพิกเซล
    pub fn into_bytes(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(24 + self.pixels.len());
        for v in [self.width, self.height, self.x, self.y, self.full.0, self.full.1] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend(self.pixels);
        out
    }
}

/// ช่องขยาย 100% ของรูป จากภาพเต็มขนาด
pub fn loupe(app: &App, req: &LoupeRequest) -> Result<Loupe> {
    if req.width == 0 || req.height == 0 || req.width > MAX_CANVAS || req.height > MAX_CANVAS {
        return Err(AppError::invalid("ขนาดช่องขยายไม่ถูกต้อง"));
    }
    if !req.x.is_finite() || !req.y.is_finite() {
        return Err(AppError::invalid("ตำแหน่งของช่องขยายไม่ถูกต้อง"));
    }
    req.settings.validate()?;
    let src = full_source(app, &req.photo_id, req.source)?;
    let mut req = req.clone();
    req.settings.from_raw = req.source == SourceKind::Rawframe;
    // ภาพน้ำหนักของ Mask ตัวคน/ท้องฟ้า และฉากที่เติมไว้ (เหมือน [`render`]) — ยังไม่ครบ = อย่าเก็บภาพทั้งภาพไว้ใช้ซ้ำ
    let complete = crate::subject::prepare(app, &req.photo_id, &mut req.settings, false);
    Ok(loupe_from(&src, &req, complete))
}

/// ภาพเต็มขนาดในหน่วยความจำสำหรับช่องขยาย 100% — เหมือน [`loupe`] โดยไม่อ่านฐานข้อมูล (เครื่องมือวัด
/// `examples/denoise_probe.rs`)
#[doc(hidden)]
pub struct LoupeSource(Source);

impl LoupeSource {
    pub fn new(img: RgbImage, profile: Profile) -> Self {
        LoupeSource(Source {
            key: (String::new(), SourceKind::Original, String::new()),
            profile,
            levels: Mutex::new(vec![Arc::new(img)]),
            whole: Mutex::new(None),
        })
    }

    pub fn loupe(&self, req: &LoupeRequest) -> Loupe {
        loupe_from(&self.0, req, true)
    }
}

/// วาดเฉพาะส่วนที่ขอ พร้อมขอบเผื่อเท่าที่พิกเซลรอบ ๆ มีผล (ลดนอยส์ ความคม Texture Clarity) แล้วตัดขอบทิ้ง —
/// ผลเท่ากับตัดส่วนเดียวกันจากภาพที่วาดทั้งภาพ · การแต่งที่คิดจากทั้งภาพหรือทั้งใบหน้า (Dehaze ปรับเฉพาะส่วน รีทัช) วาดทั้งภาพ
/// แล้วเก็บไว้ (`keep`) ให้เลื่อนช่องได้ทันที
fn loupe_from(src: &Source, req: &LoupeRequest, keep: bool) -> Loupe {
    let s = &req.settings;
    let (sw, sh) = src.size();
    let og = Geometry::new(sw, sh, s);
    let (rw, rh) = if s.rotate % 180 == 90 { (sh, sw) } else { (sw, sh) };
    let crop = s.crop.unwrap_or(FULL);
    // ขนาดและตำแหน่งของภาพที่บันทึก แบบเดียวกับ `edit::render_geometry` (ไม่เอียง = ตัดตามพิกเซลตรง ๆ)
    let (ow, oh) = og.output_size();
    let aligned = s.straighten == 0.0;
    let (x0, y0) = if aligned {
        (((crop.x * rw as f64).round() as u32).min(rw - 1), ((crop.y * rh as f64).round() as u32).min(rh - 1))
    } else {
        (0, 0)
    };
    let (ow, oh) = if aligned { (ow.min(rw - x0), oh.min(rh - y0)) } else { (ow, oh) };
    let long = og.frame_long(ow, oh);
    // ช่องที่ขอ ชิดขอบภาพ
    let (pw, ph) = (req.width.min(ow), req.height.min(oh));
    let place = |c: f64, p: u32, o: u32| (c * o as f64 - p as f64 / 2.0).round().clamp(0.0, (o - p) as f64) as u32;
    let (px0, py0) = (place(req.x, pw, ow), place(req.y, ph, oh));
    let a = &s.adjust;
    let local = s.has_masks() || s.has_retouch();
    let margin = match crate::local::reach(a, long) {
        Some(px) if req.adjust && !local => Some(px + crate::denoise::reach(long, &a.denoise)),
        _ if !req.adjust => Some(0),
        _ => None,
    };
    // ส่วนที่วาด (พิกเซลของภาพที่บันทึก)
    let (mx, my, mw, mh) = match margin {
        Some(m) => {
            let m = m as u32;
            // จุดเริ่มตรงขอบบล็อกของ Texture/Clarity: ผลเท่ากับคิดทั้งภาพทุกบิต
            let grid = if req.adjust { crate::local::grid(a, long) as u32 } else { 1 };
            let (ax, ay) = (px0.saturating_sub(m) / grid * grid, py0.saturating_sub(m) / grid * grid);
            let (bx, by) = ((px0 + pw).saturating_add(m).min(ow), (py0 + ph).saturating_add(m).min(oh));
            (ax, ay, bx - ax, by - ay)
        }
        None => (0, 0, ow, oh),
    };
    let draw = || -> Vec<u8> {
        let view = if aligned {
            Rect {
                x: (x0 + mx) as f64 / rw as f64,
                y: (y0 + my) as f64 / rh as f64,
                w: mw as f64 / rw as f64,
                h: mh as f64 / rh as f64,
            }
        } else {
            Rect {
                x: crop.x + mx as f64 / ow as f64 * crop.w,
                y: crop.y + my as f64 / oh as f64 * crop.h,
                w: mw as f64 / ow as f64 * crop.w,
                h: mh as f64 / oh as f64 * crop.h,
            }
        };
        let g = view_geometry((sw, sh), s, view);
        let (w, h) = (mw as usize, mh as usize);
        let retouch = s.retouch.as_ref().filter(|_| req.adjust);
        let removals: &[_] = if req.adjust { &s.removals } else { &[] };
        let mut px = sample(src, &g, w, h, retouch, removals);
        if req.adjust {
            let at = crate::adjust::Placement {
                long,
                x: mx as usize,
                y: my as usize,
                width: ow as usize,
                height: oh as usize,
            };
            crate::adjust::apply_pixels_placed(&mut px, w, h, 4, a, src.profile, at);
            crate::retouch::smooth_faces(&mut px, w, h, 4, &g, retouch);
            crate::beauty::apply(&mut px, w, h, 4, &g, retouch);
            crate::masks::apply(&mut px, w, h, 4, &g, &s.masks, retouch);
            crate::filters::apply(&mut px, w, h, 4, s.filter.as_ref(), Some(at));
        }
        px
    };
    let drawn: Arc<Vec<u8>> = if margin.is_none() {
        let key = serde_json::to_string(s).unwrap_or_default();
        let mut whole = src.whole.lock().unwrap_or_else(|e| e.into_inner());
        match whole.as_ref().filter(|(k, _)| *k == key) {
            Some((_, px)) => px.clone(),
            None => {
                // ทิ้งภาพเดิมก่อนวาดใหม่ ไม่ถือสองภาพพร้อมกัน
                *whole = None;
                let px = Arc::new(draw());
                if keep {
                    *whole = Some((key, px.clone()));
                }
                px
            }
        }
    } else {
        Arc::new(draw())
    };
    let (dx, dy) = ((px0 - mx) as usize, (py0 - my) as usize);
    let mut pixels = vec![0u8; (pw * ph * 4) as usize];
    for (row, line) in pixels.chunks_exact_mut(pw as usize * 4).enumerate() {
        let i = ((dy + row) * mw as usize + dx) * 4;
        line.copy_from_slice(&drawn[i..i + pw as usize * 4]);
    }
    Loupe { pixels, width: pw, height: ph, x: px0, y: py0, full: (ow, oh) }
}

/// ส่วนที่ไม่ต้องใช้ฐานข้อมูล (เทสต์เทียบกับ [`crate::edit::render_with`] ได้ตรง ๆ)
fn render_from(src: &Source, req: &Request) -> Vec<u8> {
    let (w, h) = (req.width as usize, req.height as usize);
    let g = view_geometry(src.size(), &req.settings, req.view);
    // "ก่อนปรับ" = ภาพเดิมไม่มีการแต่งใด ๆ รวมรีทัชใบหน้า
    let retouch = req.settings.retouch.as_ref().filter(|_| req.adjust);
    let removals: &[_] = if req.adjust { &req.settings.removals } else { &[] };
    let mut px = sample(src, &g, w, h, retouch, removals);
    if req.adjust {
        // รัศมีของ Texture/Clarity/Dehaze และขอบเผื่อของ Mask คิดจากทั้งกรอบ (ส่วนที่เห็นเป็นแค่บางส่วน)
        let long = g.frame_long(req.width, req.height);
        let mut a = req.settings.adjust.clone();
        if !req.whole {
            a.vignette = Default::default();
        }
        crate::adjust::apply_pixels(&mut px, w, h, 4, &a, src.profile, long);
        crate::retouch::smooth_faces(&mut px, w, h, 4, &g, retouch);
        crate::beauty::apply(&mut px, w, h, 4, &g, retouch);
        // กำลังแสดงบริเวณเป็นสีแดงทับ: ยังไม่ใส่ฟิลเตอร์ สีแดงจึงเป็นสีแดงเสมอ (ขาวดำจะกลืนหาย)
        crate::masks::apply_showing(&mut px, w, h, 4, &g, &req.settings.masks, retouch, req.show.as_deref());
        let at = req.whole.then_some(crate::adjust::Placement { long, x: 0, y: 0, width: w, height: h });
        if !req.looks.is_empty() {
            let mut out = Vec::with_capacity(px.len() * req.looks.len());
            for look in &req.looks {
                let from = out.len();
                out.extend_from_slice(&px);
                crate::filters::apply(&mut out[from..], w, h, 4, Some(look), at);
            }
            return out;
        }
        if req.show.is_none() {
            crate::filters::apply(&mut px, w, h, 4, req.settings.filter.as_ref(), at);
        }
    }
    px
}

/// ส่วนที่ตัดแล้วแบบไม่ปรับแสงสี ด้านยาว `edge` พิกเซล (หลอดดูดสีและปรับอัตโนมัติ)
fn plain(src: &Source, s: &EditSettings, edge: u32) -> (Vec<u8>, usize, usize) {
    let (sw, sh) = src.size();
    let (rw, rh) = if s.rotate % 180 == 90 { (sh, sw) } else { (sw, sh) };
    let crop = s.crop.unwrap_or(FULL);
    let aspect = (rw as f64 / rh as f64) * crop.w / crop.h;
    let (w, h) = if aspect >= 1.0 {
        (edge, ((edge as f64 / aspect).round() as u32).max(1))
    } else {
        (((edge as f64 * aspect).round() as u32).max(1), edge)
    };
    let g = view_geometry((sw, sh), s, crop);
    (sample(src, &g, w as usize, h as usize, s.retouch.as_ref(), &s.removals), w as usize, h as usize)
}

/// ปัดแบบ `Math.round` ของ JavaScript (ครึ่งปัดขึ้น) ให้ค่าที่เสนอเท่าเดิมกับก่อนย้ายมา Rust
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// หลอดดูดสี: อุณหภูมิสีและโทนสีที่ทำให้จุด (x, y) ของส่วนที่ตัดแล้วเป็นสีเทา (เฉลี่ย 5×5 พิกเซลบนภาพด้านยาว 800)
pub fn white_balance(app: &App, req: &PointRequest) -> Result<serde_json::Value> {
    req.settings.validate()?;
    let src = source(app, &req.photo_id, req.source)?;
    let (px, w, h) = plain(&src, &req.settings, 800);
    let x0 = (js_round(req.x * w as f64) as i64 - 2).clamp(0, (w as i64 - 5).max(0)) as usize;
    let y0 = (js_round(req.y * h as f64) as i64 - 2).clamp(0, (h as i64 - 5).max(0)) as usize;
    let mut sum = [0f64; 3];
    let mut n = 0f64;
    for y in y0..(y0 + 5).min(h) {
        for x in x0..(x0 + 5).min(w) {
            for (c, s) in sum.iter_mut().enumerate() {
                *s += px[(y * w + x) * 4 + c] as f64;
            }
            n += 1.0;
        }
    }
    let rgb = sum.map(|v| v / n);
    let (temperature, tint) = crate::adjust::neutral_white_balance(rgb, src.profile);
    Ok(serde_json::json!({ "temperature": js_round(temperature), "tint": js_round(tint) }))
}

/// ค่าที่ปรับอัตโนมัติเสนอ
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct AutoLight {
    pub exposure: f64,
    pub shadows: f64,
    pub whites: f64,
    pub blacks: f64,
}

/// ปรับอัตโนมัติจากส่วนที่ตัดแล้ว (DECISIONS ข้อ 74) · `settings.adjust` คือจุดตั้งต้น — ค่าทั้งสี่เปลี่ยนจากจุดตั้งต้นเฉพาะที่จำเป็น
/// แถบอื่นที่ปรับไว้นับรวมด้วย
pub fn auto(app: &App, req: &PointRequest) -> Result<AutoLight> {
    req.settings.validate()?;
    let src = source(app, &req.photo_id, req.source)?;
    // ด้านยาว 640: ใบหน้าของรูปหมู่ยังมีพิกเซลพอให้วัด
    let (px, w, h) = plain(&src, &req.settings, 640);
    let g = view_geometry(src.size(), &req.settings, req.settings.crop.unwrap_or(FULL));
    let boxes: Vec<_> = face_boxes(&app.db(), &req.photo_id)?.into_iter().filter_map(|b| g.map_box(b)).collect();
    Ok(auto_light(&px, &face_pixels(&px, w, h, &boxes), &req.settings.adjust, src.profile))
}

/// ปรับอัตโนมัติแบบเดียวกับ [`auto`] จากภาพทั้งภาพในหน่วยความจำ (ไม่ตัด ไม่หมุน) — งาน "แต่งให้เลย" ([`crate::auto_edit`])
pub(crate) fn auto_values(img: &RgbImage, faces: &[crate::faces::BBox], start: &Adjust, profile: Profile) -> AutoLight {
    let (px, w, h) = plain(&memory_source(img, profile), &EditSettings::default(), 640);
    auto_light(&px, &face_pixels(&px, w, h, faces), start, profile)
}

/// กรอบใบหน้าของรูปบนภาพเดิม (ก่อนตัด/หมุน)
pub(crate) fn face_boxes(conn: &rusqlite::Connection, photo_id: &str) -> Result<Vec<crate::faces::BBox>> {
    let mut stmt = conn.prepare(
        "SELECT f.bbox_x, f.bbox_y, f.bbox_w, f.bbox_h FROM faces f JOIN photos p ON p.current_revision_id = f.photo_revision_id
         WHERE p.id = ?1 AND f.status = 'active'",
    )?;
    let rows = stmt
        .query_map([photo_id], |r| Ok(crate::faces::BBox { x: r.get(0)?, y: r.get(1)?, w: r.get(2)?, h: r.get(3)? }))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// AI ช่วยจัดองค์ประกอบ (DECISIONS ข้อ 38): ความเอียงจากภาพต้นทาง + กรอบตัดที่เสนอบนภาพที่หมุน/ปรับเอียงตาม `settings`
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompositionRequest {
    pub photo_id: String,
    pub source: SourceKind,
    pub settings: EditSettings,
    /// สัดส่วนที่ล็อกไว้ (กว้าง/สูง ของภาพผล) — ไม่ส่ง = เสนอสัดส่วนเดิมก่อน แล้วสัดส่วนอื่น
    #[serde(default)]
    pub ratio: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Composition {
    /// ค่าปรับเอียงที่เสนอ (องศา ตามเข็มนาฬิกา แบบ `EditSettings::straighten`) — None = หลักฐานไม่ชัด ไม่เสนอ
    pub straighten: Option<f64>,
    pub tilt: Option<crate::compose::Tilt>,
    pub crops: Vec<crate::compose::CropSuggestion>,
}

pub fn composition(app: &App, req: &CompositionRequest) -> Result<Composition> {
    req.settings.validate()?;
    let src = source(app, &req.photo_id, req.source)?;
    let tilt = crate::compose::detect_tilt(&src.level(0));
    // ภาพเล็กพอสำหรับเลือกกรอบ (แผนที่ความเด่นใช้ด้านยาว 192)
    let mut k = 0;
    while src.level(k + 1).width().max(src.level(k + 1).height()) >= 480 {
        k += 1;
    }
    let small = src.level(k);
    let frame_settings = EditSettings { crop: None, ..req.settings.clone() };
    let frame =
        crate::edit::render_geometry(image::DynamicImage::ImageRgb8((*small).clone()), &frame_settings).into_rgb8();
    let g = Geometry::new(small.width(), small.height(), &frame_settings);
    let faces: Vec<[f64; 4]> = face_boxes(&app.db(), &req.photo_id)?
        .into_iter()
        .filter_map(|b| g.map_box(b))
        .map(|b| [b.x, b.y, b.w, b.h])
        .collect();
    let crops = crate::compose::suggest_crops(&frame, &faces, req.ratio.filter(|r| r.is_finite() && *r > 0.0));
    let straighten = tilt.map(|t| (-t.degrees).clamp(-crate::edit::MAX_STRAIGHTEN, crate::edit::MAX_STRAIGHTEN));
    Ok(Composition { straighten, tilt, crops })
}

/// พิกเซลของใบหน้าหลักในภาพ (ช่วงกลางของกรอบ ไม่เอาผมกับฉากหลัง) — ใบหน้าที่เล็กกว่าใบใหญ่สุดมาก (คนข้างหลัง) ไม่นับ
/// และใบใหญ่สุดที่เล็กเกินจะวัดได้ = เหมือนไม่มีใบหน้า
fn face_pixels(rgba: &[u8], w: usize, h: usize, boxes: &[crate::faces::BBox]) -> Vec<Vec<[u8; 3]>> {
    let largest = boxes.iter().map(|b| b.w * b.h).fold(0.0, f64::max);
    let span = |start: f64, size: f64, n: usize| {
        let at = |v: f64| ((v * n as f64) as usize).min(n);
        at(start + size * 0.2)..at(start + size * 0.8)
    };
    boxes
        .iter()
        .filter(|b| b.w * b.h >= largest * 0.35)
        .map(|b| {
            let (xs, ys) = (span(b.x, b.w, w), span(b.y, b.h, h));
            ys.flat_map(|y| xs.clone().map(move |x| (y * w + x) * 4))
                .map(|i| [rgba[i], rgba[i + 1], rgba[i + 2]])
                .collect()
        })
        .filter(|px: &Vec<_>| px.len() >= 24)
        .collect()
}

/// ปรับอัตโนมัติ (DECISIONS ข้อ 74) — ตัวเลขมาจากการเทียบไฟล์จากกล้องกับฉบับที่เจ้าของผลิตภัณฑ์แต่งเสร็จ: แสงของใบหน้าเป็นตัวกำหนด
/// และช่วงที่พอดีแล้วไม่แตะ
///
/// - **จุดดำ** ลงเฉพาะภาพที่จืด (ส่วนมืดสุดยังสว่างกว่า 22%)
/// - **ค่าแสงและเงา** หน้ามืดกว่า 53% เพิ่มไปทาง 60% · สว่างกว่า 80% ลดไปทาง 75% · ระหว่างนั้นไม่แตะ แม้ทั้งภาพจะสว่างเพราะชุดขาว
///   หรือฉากขาว · ไม่มีใบหน้า: เพิ่มเฉพาะภาพที่มืด (ค่ากลางต่ำกว่า 30%) ไม่ลดเลย · ค่าแสงหยุดก่อนที่ส่วนขาวจะไหม้เพิ่ม ที่เหลือใช้แถบเงา
///   ซึ่งไม่ขยับส่วนขาว
/// - **จุดขาว** เพิ่มเฉพาะภาพที่ส่วนสว่างสุดยังหม่น
fn auto_light(rgba: &[u8], faces: &[Vec<[u8; 3]>], start: &Adjust, profile: Profile) -> AutoLight {
    let all: Vec<[u8; 3]> = rgba.as_chunks::<4>().0.iter().step_by(16).map(|p| [p[0], p[1], p[2]]).collect();
    let look = |a: &Adjust| Look::new(&all, faces, a, profile);
    let mut a = start.clone();
    if !all.is_empty() {
        if look(&a).at(0.005) > 0.22 {
            a = until(&a, 12, |a, i| a.blacks = (start.blacks - 5.0 * i).max(-100.0), |a| look(a).at(0.005) <= 0.16);
        }

        let now = look(&a);
        // ความสว่างที่ใช้ตัดสิน: ใบหน้า หรือค่ากลางของทั้งภาพเมื่อไม่มีใบหน้า
        let level = |l: &Look| l.face.unwrap_or_else(|| l.at(0.5));
        let (low, goal) = if now.face.is_some() { (0.53, 0.60) } else { (0.30, 0.36) };
        if level(&now) < low {
            // ทั้งภาพสว่างพออยู่แล้ว (หน้าผิวเข้ม หรือยืนในร่ม): เพิ่มได้ครึ่งเดียว
            let (stops, shadows) = if now.at(0.5) >= 0.5 { (10, 3) } else { (20, 6) };
            let base = a.clone();
            for i in 1..=stops {
                let next = Adjust { exposure: ev(start.exposure + 0.05 * f64::from(i)), ..base.clone() };
                let seen = look(&next);
                if seen.blown > now.blown + 0.01 {
                    break;
                }
                a = next;
                if level(&seen) >= goal {
                    break;
                }
            }
            if level(&look(&a)) < goal {
                a = until(
                    &a,
                    shadows,
                    |a, i| a.shadows = (start.shadows + 5.0 * i).min(100.0),
                    |a| level(&look(a)) >= goal,
                );
            }
        } else if now.face.is_some_and(|f| f > 0.80) {
            a = until(&a, 20, |a, i| a.exposure = ev(start.exposure - 0.05 * i), |a| level(&look(a)) <= 0.75);
        }

        // ลดค่าแสงแล้วส่วนขาวเป็นสีเทา = คืนส่วนขาว
        let (dull, white) = if a.exposure < start.exposure { (0.95, 0.95) } else { (0.85, 0.92) };
        if look(&a).at(0.995) < dull {
            a = until(&a, 12, |a, i| a.whites = (start.whites + 5.0 * i).min(100.0), |a| look(a).at(0.995) >= white);
        }
    }
    AutoLight { exposure: a.exposure, shadows: a.shadows, whites: a.whites, blacks: a.blacks }
}

/// เลื่อนแถบหนึ่งทีละขั้นจนถึงเป้า (ไม่เกิน `steps` ขั้น)
fn until(from: &Adjust, steps: u32, set: impl Fn(&mut Adjust, f64), done: impl Fn(&Adjust) -> bool) -> Adjust {
    let mut a = from.clone();
    for i in 1..=steps {
        set(&mut a, f64::from(i));
        if done(&a) {
            break;
        }
    }
    a
}

/// ค่าแสงทศนิยมสองตำแหน่งในช่วงที่แถบรับได้
fn ev(v: f64) -> f64 {
    ((v * 100.0).round() / 100.0).clamp(-crate::adjust::MAX_EXPOSURE, crate::adjust::MAX_EXPOSURE)
}

/// ความสว่างของภาพเมื่อปรับแสงด้วยค่าชุดหนึ่ง (0–1)
struct Look {
    hist: [u32; 256],
    count: u32,
    /// ค่ากลางของใบหน้าหลัก (หลายหน้า = หน้าที่อยู่กลาง)
    face: Option<f64>,
    /// สัดส่วนของภาพที่ขาวจนไม่เหลือรายละเอียด
    blown: f64,
}

impl Look {
    fn new(all: &[[u8; 3]], faces: &[Vec<[u8; 3]>], a: &Adjust, profile: Profile) -> Self {
        let t = a.curves_for(profile);
        let hist = |px: &[[u8; 3]]| {
            let mut h = [0u32; 256];
            for &[r, g, b] in px {
                let luma = 0.2126 * t[0][r as usize] + 0.7152 * t[1][g as usize] + 0.0722 * t[2][b as usize];
                h[(luma * 255.0).round().clamp(0.0, 255.0) as usize] += 1;
            }
            h
        };
        let mut medians: Vec<f64> = faces.iter().map(|px| percentile(&hist(px), px.len() as u32, 0.5)).collect();
        medians.sort_by(f64::total_cmp);
        let whole = hist(all);
        let count = all.len() as u32;
        Look {
            face: medians.get(medians.len() / 2).copied(),
            blown: f64::from(whole[251..].iter().sum::<u32>()) / f64::from(count),
            hist: whole,
            count,
        }
    }

    fn at(&self, p: f64) -> f64 {
        percentile(&self.hist, self.count, p)
    }
}

fn percentile(hist: &[u32; 256], count: u32, p: f64) -> f64 {
    let mut seen = 0;
    for (v, n) in hist.iter().enumerate() {
        seen += n;
        if f64::from(seen) >= f64::from(count) * p {
            return v as f64 / 255.0;
        }
    }
    1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::DynamicImage;

    fn test_source(w: u32, h: u32, profile: Profile) -> Source {
        let img = RgbImage::from_raw(w, h, crate::local::test_image(w as usize, h as usize)).unwrap();
        Source {
            key: ("p".into(), SourceKind::Original, "r".into()),
            profile,
            levels: Mutex::new(vec![Arc::new(img)]),
            whole: Mutex::new(None),
        }
    }

    fn request(settings: EditSettings, width: u32, height: u32, view: Rect) -> Request {
        Request {
            photo_id: "p".into(),
            source: SourceKind::Original,
            settings,
            width,
            height,
            view,
            whole: true,
            adjust: true,
            show: None,
            looks: vec![],
        }
    }

    #[test]
    fn at_full_size_the_preview_is_the_saved_image_pixel_for_pixel() {
        // ภาพต้นทางเต็มขนาด ไม่ตัด/หมุน และหมุนทีละ 90° (พิกเซลตรงกันพอดี ไม่ต้องสุ่มใหม่): ภาพตัวอย่าง = edit::render_with ทุกบิต
        let src = test_source(48, 32, Profile::Display);
        let img = DynamicImage::ImageRgb8((*src.level(0)).clone());
        let adjust = Adjust {
            exposure: 0.4,
            contrast: 20.0,
            texture: -40.0,
            clarity: 30.0,
            dehaze: 15.0,
            saturation: 10.0,
            ..Default::default()
        };
        let mask = crate::masks::Mask {
            id: "m".into(),
            area: crate::masks::Area::Faces { boxes: vec![[0.3, 0.2, 0.35, 0.5]], skin: false },
            adjust: Adjust { exposure: 0.6, texture: -40.0, ..Default::default() },
            amount: 100.0,
            invert: false,
            strokes: vec![],
        };
        for rotate in [0, 90, 180, 270] {
            let s = EditSettings { rotate, adjust: adjust.clone(), masks: vec![mask.clone()], ..Default::default() };
            let saved = crate::edit::render_with(img.clone(), &s, Profile::Display).into_rgba8();
            let shown = render_from(&src, &request(s.clone(), saved.width(), saved.height(), FULL));
            assert_eq!(shown, saved.into_raw(), "หมุน {rotate}");
        }
    }

    /// ภาพทดสอบที่มีนอยส์ (ลดนอยส์และความคมมีงานทำ)
    fn noisy_source(w: u32, h: u32, profile: Profile) -> Source {
        let mut px = crate::local::test_image(w as usize, h as usize);
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        for v in px.iter_mut() {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let n = ((state >> 33) % 23) as i32 - 11;
            *v = (*v as i32 + n).clamp(0, 255) as u8;
        }
        Source {
            key: ("p".into(), SourceKind::Original, "r".into()),
            profile,
            levels: Mutex::new(vec![Arc::new(RgbImage::from_raw(w, h, px).unwrap())]),
            whole: Mutex::new(None),
        }
    }

    fn loupe_request(settings: EditSettings, x: f64, y: f64) -> LoupeRequest {
        LoupeRequest {
            photo_id: "p".into(),
            source: SourceKind::Original,
            settings,
            x,
            y,
            width: 200,
            height: 160,
            adjust: true,
        }
    }

    /// ส่วนเดียวกันของภาพที่บันทึก (RGBA)
    fn cut(saved: &image::RgbaImage, l: &Loupe) -> Vec<u8> {
        image::imageops::crop_imm(saved, l.x, l.y, l.width, l.height).to_image().into_raw()
    }

    fn detail_settings() -> Adjust {
        Adjust {
            exposure: 0.3,
            contrast: 15.0,
            saturation: 10.0,
            texture: 30.0,
            clarity: 25.0,
            vignette: crate::adjust::Vignette { amount: -60.0, ..Default::default() },
            sharpen: crate::adjust::Sharpen { amount: 80.0, radius: 3.0, detail: 50.0, masking: 0.0 },
            denoise: crate::adjust::Denoise { luminance: 60.0, detail: 50.0, color: 50.0 },
            ..Default::default()
        }
    }

    #[test]
    fn the_loupe_is_the_same_part_of_the_saved_image_pixel_for_pixel() {
        // ลดนอยส์ ความคม Texture Clarity Vignette — วาดเฉพาะส่วนพร้อมขอบเผื่อ = ตัดส่วนเดียวกันจากภาพที่บันทึกทั้งภาพ ทุกบิต
        // ทั้งกลางภาพ มุมภาพ ภาพที่ตัด (กรอบตัดไม่ลงพิกเซลพอดี) และภาพที่หมุน
        for profile in [Profile::Display, Profile::Raw] {
            let src = noisy_source(1200, 800, profile);
            let img = DynamicImage::ImageRgb8((*src.level(0)).clone());
            let crops = [None, Some(Rect { x: 0.1037, y: 0.0521, w: 0.7013, h: 0.8108 })];
            for (rotate, crop) in [(0, crops[0]), (0, crops[1]), (90, crops[1]), (180, crops[0]), (270, crops[1])] {
                let s = EditSettings { rotate, crop, adjust: detail_settings(), ..Default::default() };
                let saved = crate::edit::render_with(img.clone(), &s, profile).into_rgba8();
                for (x, y) in [(0.5, 0.5), (0.0, 0.0), (1.0, 1.0), (0.31, 0.77), (0.93, 0.08)] {
                    let got = loupe_from(&src, &loupe_request(s.clone(), x, y), true);
                    assert_eq!(got.full, saved.dimensions(), "ขนาดภาพที่บันทึก");
                    assert_eq!((got.width, got.height), (200, 160));
                    assert!(got.pixels == cut(&saved, &got), "{profile:?} หมุน {rotate} ตัด {crop:?} จุด ({x}, {y})");
                }
                assert!(src.whole.lock().unwrap().is_none(), "ไม่ต้องวาดทั้งภาพ");
            }
        }
        // แต่ละอย่างเดี่ยว ๆ: ขอบเผื่อของมันเองต้องพอ (ไม่ได้อาศัยขอบเผื่อของอย่างอื่น)
        let src = noisy_source(1200, 800, Profile::Display);
        let img = DynamicImage::ImageRgb8((*src.level(0)).clone());
        let all = detail_settings();
        let alone = [
            Adjust { denoise: all.denoise, ..Default::default() },
            Adjust { sharpen: all.sharpen, ..Default::default() },
            Adjust { texture: all.texture, ..Default::default() },
            Adjust { clarity: all.clarity, ..Default::default() },
        ];
        for adjust in alone {
            let s = EditSettings { adjust, ..Default::default() };
            let saved = crate::edit::render_with(img.clone(), &s, Profile::Display).into_rgba8();
            let got = loupe_from(&src, &loupe_request(s.clone(), 0.5, 0.5), true);
            assert!(got.pixels == cut(&saved, &got), "{:?}", s.adjust);
        }
    }

    #[test]
    fn the_loupe_draws_the_whole_image_when_an_edit_needs_it_and_reuses_it() {
        // Dehaze (สีของหมอกจากทั้งภาพ) และปรับเฉพาะส่วนที่ใบหน้า: วาดทั้งภาพแล้วตัด — ตรงกับภาพที่บันทึก และเลื่อนช่องไม่วาดใหม่
        let src = noisy_source(900, 600, Profile::Display);
        let img = DynamicImage::ImageRgb8((*src.level(0)).clone());
        let mask = crate::masks::Mask {
            id: "m".into(),
            area: crate::masks::Area::Faces { boxes: vec![[0.3, 0.2, 0.35, 0.5]], skin: false },
            adjust: Adjust { exposure: 0.6, texture: -40.0, ..Default::default() },
            amount: 100.0,
            invert: false,
            strokes: vec![],
        };
        let cases = [
            EditSettings { adjust: Adjust { dehaze: 40.0, ..detail_settings() }, ..Default::default() },
            EditSettings { adjust: detail_settings(), masks: vec![mask], ..Default::default() },
            // ฟิลเตอร์ที่มีขอบภาพมืด: ขอบคิดจากทั้งกรอบ ไม่ใช่จากช่องที่ขยาย
            EditSettings { filter: Some(filter("hongkong", 80.0)), ..Default::default() },
        ];
        for s in cases {
            let saved = crate::edit::render_with(img.clone(), &s, Profile::Display).into_rgba8();
            let first = loupe_from(&src, &loupe_request(s.clone(), 0.4, 0.45), true);
            assert!(first.pixels == cut(&saved, &first));
            if s.adjust.is_neutral() {
                continue;
            }
            let kept = src.whole.lock().unwrap().as_ref().map(|(_, px)| px.clone()).expect("เก็บภาพทั้งภาพไว้");
            let second = loupe_from(&src, &loupe_request(s.clone(), 0.9, 0.1), true);
            assert!(second.pixels == cut(&saved, &second));
            let again = src.whole.lock().unwrap().as_ref().map(|(_, px)| px.clone()).unwrap();
            assert!(Arc::ptr_eq(&kept, &again), "เลื่อนช่อง = ใช้ภาพเดิม");
        }
        // ภาพน้ำหนักของ Mask ยังไม่พร้อม (keep = false): ไม่เก็บไว้ใช้ซ้ำ
        *src.whole.lock().unwrap() = None;
        let s = EditSettings { adjust: Adjust { dehaze: 40.0, ..Default::default() }, ..Default::default() };
        loupe_from(&src, &loupe_request(s, 0.5, 0.5), false);
        assert!(src.whole.lock().unwrap().is_none());
    }

    #[test]
    fn the_loupe_shows_the_plain_image_before_and_fits_small_or_tilted_images() {
        let src = noisy_source(1200, 800, Profile::Display);
        let img = DynamicImage::ImageRgb8((*src.level(0)).clone());
        // ภาพก่อนปรับ = พิกเซลของภาพเดิม
        let s = EditSettings { adjust: detail_settings(), ..Default::default() };
        let before = loupe_from(&src, &LoupeRequest { adjust: false, ..loupe_request(s, 0.5, 0.5) }, true);
        assert!(before.pixels == cut(&img.to_rgba8(), &before));
        // ภาพที่ตัดเหลือเล็กกว่าช่อง: ได้ทั้งภาพที่ตัด
        let s = EditSettings { crop: Some(Rect { x: 0.5, y: 0.5, w: 0.1, h: 0.1 }), ..Default::default() };
        let small = loupe_from(&src, &loupe_request(s.clone(), 0.5, 0.5), true);
        let saved = crate::edit::render_with(img.clone(), &s, Profile::Display).into_rgba8();
        assert_eq!(((small.width, small.height), (small.x, small.y)), ((120, 80), (0, 0)));
        assert!(small.pixels == saved.into_raw());
        // ปรับเอียง: ภาพที่บันทึกสุ่มสีใหม่ (bilinear) — ช่องขยายสุ่มจุดเดียวกัน ต่างได้แค่การปัดเศษ
        let s = EditSettings { straighten: 3.5, adjust: detail_settings(), ..Default::default() };
        let saved = crate::edit::render_with(img, &s, Profile::Display).into_rgba8();
        let tilted = loupe_from(&src, &loupe_request(s, 0.6, 0.4), true);
        let want = cut(&saved, &tilted);
        let worst = tilted.pixels.iter().zip(&want).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(worst <= 2, "ปรับเอียง: ต่างมากสุด {worst} ระดับ");
    }

    fn filter(id: &str, amount: f64) -> crate::filters::Filter {
        crate::filters::Filter { id: id.into(), amount }
    }

    #[test]
    fn filter_thumbnails_are_the_same_picture_as_choosing_each_filter() {
        let src = test_source(48, 32, Profile::Display);
        // ฟิลเตอร์ที่รูปใช้อยู่ไม่ปนเข้าไปในภาพย่อของแบบอื่น
        let adjust = Adjust { exposure: 0.4, saturation: 20.0, ..Default::default() };
        let s = EditSettings { adjust, filter: Some(filter("old-photo", 100.0)), ..Default::default() };
        let looks = vec![filter("film-warm", 0.0), filter("hongkong", 80.0), filter("mono-bold", 100.0)];
        let all = render_from(&src, &Request { looks: looks.clone(), ..request(s.clone(), 48, 32, FULL) });
        assert_eq!(all.len(), 3 * 48 * 32 * 4);
        for (one, look) in all.chunks(48 * 32 * 4).zip(looks) {
            let chosen = EditSettings { filter: Some(look.clone()), ..s.clone() };
            assert!(one == render_from(&src, &request(chosen, 48, 32, FULL)), "{}", look.id);
        }
    }

    #[test]
    fn a_cropped_view_shows_exactly_the_cropped_part() {
        // ตัดครึ่งซ้ายพอดีพิกเซล: canvas 24×32 ของส่วนที่ตัด = ภาพเต็มที่ตัดแล้ว (ก่อนปรับ)
        let src = test_source(48, 32, Profile::Display);
        let crop = Rect { x: 0.0, y: 0.0, w: 0.5, h: 1.0 };
        let s = EditSettings { crop: Some(crop), ..Default::default() };
        let mut req = request(s, 24, 32, crop);
        req.adjust = false;
        let shown = render_from(&src, &req);
        let full = crate::local::test_image(48, 32);
        for y in 0..32 {
            for x in 0..24 {
                assert_eq!(
                    &shown[(y * 24 + x) * 4..(y * 24 + x) * 4 + 3],
                    &full[(y * 48 + x) * 3..(y * 48 + x) * 3 + 3]
                );
            }
        }
    }

    #[test]
    fn crop_mode_has_no_vignette_and_before_shows_the_plain_image() {
        let src = test_source(48, 32, Profile::Display);
        let a =
            Adjust { vignette: crate::adjust::Vignette { amount: -80.0, ..Default::default() }, ..Default::default() };
        let s = EditSettings { adjust: a, ..Default::default() };
        let plain_px = render_from(&src, &Request { adjust: false, ..request(s.clone(), 48, 32, FULL) });
        let crop_mode = render_from(&src, &Request { whole: false, ..request(s.clone(), 48, 32, FULL) });
        assert_eq!(crop_mode, plain_px, "แท็บตัดและหมุนไม่ใส่ Vignette");
        let framed = render_from(&src, &request(s, 48, 32, FULL));
        assert!(framed[0] < plain_px[0], "แท็บแสงและสีใส่ Vignette (มุมมืดลง)");
    }

    #[test]
    fn showing_an_area_tints_it_red_even_before_any_adjustment() {
        let src = test_source(48, 32, Profile::Display);
        let mask = crate::masks::Mask {
            id: "m".into(),
            area: crate::masks::Area::Faces { boxes: vec![[0.3, 0.2, 0.35, 0.5]], skin: false },
            adjust: Adjust::default(),
            amount: 100.0,
            invert: false,
            strokes: vec![],
        };
        let s = EditSettings { masks: vec![mask], ..Default::default() };
        let plain_px = render_from(&src, &request(s.clone(), 48, 32, FULL));
        let shown = render_from(&src, &Request { show: Some("m".into()), ..request(s, 48, 32, FULL) });
        let i = (16 * 48 + 22) * 4;
        assert!(shown[i] > plain_px[i] && shown[i + 1] < plain_px[i + 1], "กลางบริเวณเป็นสีแดงขึ้น");
        assert_eq!(&shown[..4], &plain_px[..4], "นอกบริเวณเท่าเดิม");
    }

    #[test]
    fn a_small_canvas_uses_a_smoothly_reduced_image() {
        // canvas เล็กกว่าภาพ 8 เท่า: ภาพลายตารางละเอียดต้องออกมาเป็นสีเฉลี่ย ไม่ใช่จุดใดจุดหนึ่งของลาย
        let img = RgbImage::from_fn(256, 256, |x, y| {
            if (x + y) % 2 == 0 {
                image::Rgb([255, 255, 255])
            } else {
                image::Rgb([0, 0, 0])
            }
        });
        let src = Source {
            key: ("p".into(), SourceKind::Original, "r".into()),
            profile: Profile::Display,
            levels: Mutex::new(vec![Arc::new(img)]),
            whole: Mutex::new(None),
        };
        let shown = render_from(&src, &Request { adjust: false, ..request(EditSettings::default(), 32, 32, FULL) });
        assert!(shown.as_chunks::<4>().0.iter().all(|p| (120..=136).contains(&p[0])), "{:?}", &shown[..8]);
    }

    /// ภาพทดสอบของปรับอัตโนมัติ: เฉดเทาตามสัดส่วนที่ให้ (ค่า 0–255, สัดส่วน)
    fn greys(parts: &[(u8, f64)]) -> Vec<u8> {
        parts.iter().flat_map(|&(v, share)| [v, v, v, 255].repeat((share * 16000.0) as usize)).collect()
    }
    fn face(v: u8) -> Vec<Vec<[u8; 3]>> {
        vec![vec![[v, v, v]; 200]]
    }
    /// ค่าที่ออกมาของเฉด `v` เมื่อใช้ค่าที่เสนอ
    fn lit(v: u8, a: AutoLight, profile: Profile) -> f64 {
        let AutoLight { exposure, shadows, whites, blacks } = a;
        Adjust { exposure, shadows, whites, blacks, ..Default::default() }.curves_for(profile)[0][v as usize]
    }
    const UNTOUCHED: AutoLight = AutoLight { exposure: 0.0, shadows: 0.0, whites: 0.0, blacks: 0.0 };

    #[test]
    fn auto_light_leaves_bright_pictures_of_people_in_white_alone() {
        // ชุดขาวและฉากสว่างเต็มภาพ หน้าสว่างพอดี — สูตรเดิมลดแสงราว 0.8 EV
        let white = greys(&[(20, 0.02), (150, 0.18), (190, 0.4), (235, 0.38), (250, 0.02)]);
        for faces in [face(160), vec![]] {
            for profile in [Profile::Display, Profile::Raw] {
                assert_eq!(auto_light(&white, &faces, &Adjust::default(), profile), UNTOUCHED, "{profile:?}");
            }
        }
    }

    #[test]
    fn auto_light_follows_the_face_not_the_whole_picture() {
        let scene = greys(&[(20, 0.02), (90, 0.5), (140, 0.4), (200, 0.07), (250, 0.01)]);
        for profile in [Profile::Display, Profile::Raw] {
            let auto = |v| auto_light(&scene, &face(v), &Adjust::default(), profile);
            // หน้ามืด: สว่างขึ้นถึงเป้า
            let up = auto(112);
            assert!(up.exposure > 0.0 && (0.59..0.64).contains(&lit(112, up, profile)), "{profile:?} {up:?}");
            // หน้าสว่างเกิน: ลดลง แต่ไม่ลดจนหม่น
            let down = auto(220);
            assert!(down.exposure < 0.0 && (0.71..0.80).contains(&lit(220, down, profile)), "{profile:?} {down:?}");
            assert_eq!(auto(160), UNTOUCHED, "{profile:?}");
        }
    }

    #[test]
    fn auto_light_brightens_dark_pictures_without_blowing_out_the_whites() {
        let auto = |px: &[u8], faces: &[Vec<[u8; 3]>]| auto_light(px, faces, &Adjust::default(), Profile::Display);
        let dark = greys(&[(5, 0.1), (45, 0.6), (120, 0.28), (170, 0.02)]);
        assert!(auto(&dark, &[]).exposure >= 0.5);
        // หน้ามืดหน้าฉากขาวสว่าง (ย้อนแสง): ค่าแสงหยุดก่อนที่ฉากขาวจะไหม้ ที่เหลือยกด้วยแถบเงา
        let backlit = greys(&[(5, 0.1), (60, 0.5), (225, 0.4)]);
        let a = auto(&backlit, &face(80));
        assert!(a.exposure > 0.0 && a.shadows > 0.0 && lit(225, a, Profile::Display) < 251.0 / 255.0, "{a:?}");
        assert!(lit(80, a, Profile::Display) > 80.0 / 255.0 + 0.08, "{a:?}");
        // ทั้งภาพสว่างพออยู่แล้ว หน้ามืด (ผิวเข้ม หรืออยู่ในร่ม): เพิ่มได้ครึ่งเดียว
        let fine = greys(&[(5, 0.1), (140, 0.7), (170, 0.2)]);
        let a = auto(&fine, &face(60));
        assert_eq!((a.exposure, a.shadows), (0.5, 15.0));
    }

    #[test]
    fn auto_light_stretches_flat_pictures_and_starts_from_the_values_it_is_given() {
        // ภาพจืด: ส่วนสว่างสุด 0.8 ส่วนมืดสุด 0.24
        let flat = greys(&[(62, 0.1), (130, 0.8), (205, 0.1)]);
        let a = auto_light(&flat, &[], &Adjust::default(), Profile::Display);
        assert!(a.exposure == 0.0 && a.shadows == 0.0, "{a:?}");
        assert!(a.whites > 0.0 && a.whites <= 60.0 && a.blacks < 0.0 && a.blacks >= -60.0, "{a:?}");
        // จุดตั้งต้นของไฟล์ RAW คู่ (ค่าจาก Lightroom): ภาพพอดีแล้วจึงคงค่าเดิมไว้ ไม่ใช่กลับเป็นศูนย์
        let good = greys(&[(20, 0.02), (90, 0.5), (140, 0.4), (235, 0.08)]);
        let lightroom = Adjust { exposure: 0.35, shadows: 20.0, whites: 12.0, blacks: -8.0, ..Default::default() };
        let kept = AutoLight { exposure: 0.35, shadows: 20.0, whites: 12.0, blacks: -8.0 };
        assert_eq!(auto_light(&good, &face(140), &lightroom, Profile::Raw), kept);
        assert_eq!(auto_light(&[], &[], &lightroom, Profile::Raw), kept);
    }

    #[test]
    fn face_pixels_take_the_middle_of_the_main_faces_only() {
        // ภาพ 100×50: ซ้ายดำ ขวาขาว
        let px: Vec<u8> =
            (0..5000).flat_map(|i| if i % 100 < 50 { [0, 0, 0, 255] } else { [255, 255, 255, 255] }).collect();
        let at = |x, y, w, h| crate::faces::BBox { x, y, w, h };
        let main = at(0.5, 0.2, 0.2, 0.4);
        let got = face_pixels(&px, 100, 50, &[main, at(0.1, 0.2, 0.05, 0.1)]);
        assert_eq!(got.len(), 1, "ใบเล็กข้างหลังไม่นับ");
        assert!(got[0].len() == 12 * 12 && got[0].iter().all(|p| *p == [255; 3]), "{}", got[0].len());
        assert!(face_pixels(&px, 100, 50, &[at(0.1, 0.2, 0.03, 0.06)]).is_empty(), "ใบหน้าเล็กเกินจะวัด");
        assert!(face_pixels(&px, 100, 50, &[at(0.95, 0.9, 0.05, 0.1), main]).iter().all(|f| !f.is_empty()));
    }

    #[test]
    fn white_balance_gives_the_values_the_editor_gave_before() {
        // ค่าเดียวกับ neutralize ของหน้าเว็บก่อนย้ายมา Rust (คิดด้วย adjust.ts เดิม)
        let wb = |rgb: [f64; 3], profile| {
            let (t, ti) = crate::adjust::neutral_white_balance(rgb, profile);
            (js_round(t), js_round(ti))
        };
        assert_eq!(wb([150.0, 160.0, 200.0], Profile::Display), (100.0, -42.0));
        assert_eq!(wb([180.0, 200.0, 170.0], Profile::Display), (-25.0, 100.0));
        assert_eq!(wb([200.0, 180.0, 150.0], Profile::Display), (-100.0, 25.0));
        assert_eq!(wb([120.0, 130.0, 160.0], Profile::Display), (100.0, -26.0));
        assert_eq!(wb([90.0, 100.0, 95.0], Profile::Display), (23.0, 76.0));
        assert_eq!(wb([150.0, 160.0, 200.0], Profile::Raw), (100.0, -48.0));
        assert_eq!(wb([200.0, 180.0, 150.0], Profile::Raw), (-100.0, -3.0));
    }
}
