//! แต่งภาพแบบไม่แตะไฟล์ (DECISIONS ข้อ 17) — แนวเดียวกับ Lightroom
//!
//! ค่าที่แต่งเก็บต่อรูปในตาราง `photo_edits` ไฟล์ต้นฉบับไม่ถูกแตะ ภาพที่แต่งสร้างเมื่อแสดง (เก็บใน cache) และตอนส่งออก
//! ลำดับ: หมุนตาม EXIF → หมุนทีละ 90° → ปรับเอียง (ตัดมุมที่ว่างออกเอง คงสัดส่วนเดิม) → ตัด
//!
//! ใบหน้าเก็บพิกัดบนภาพเดิมเสมอ การแต่งจึงไม่ทำให้ข้อมูลใบหน้า ชื่อ หรือคำยืนยันเปลี่ยน
//! ตอนแสดงแปลงกรอบไปยังภาพที่แต่งด้วย [`Geometry`] (สูตรเดียวกับ `editGeometry.ts` ฝั่ง UI)

use crate::error::{AppError, Result};
use crate::faces::BBox;
use crate::retouch::Look;
use crate::{catalog, db, media, util, App};
use image::{DynamicImage, ImageBuffer, Pixel};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// สี่เหลี่ยมเป็นสัดส่วน 0–1
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

const FULL: Rect = Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EditSettings {
    /// หมุนตามเข็มนาฬิกาทีละ 90° (0, 90, 180, 270)
    pub rotate: u16,
    /// ปรับเอียง เป็นองศาตามเข็มนาฬิกา (−45 ถึง 45)
    pub straighten: f64,
    /// กรอบตัด เป็นสัดส่วนของภาพหลังหมุนและปรับเอียง — None = ไม่ตัด
    pub crop: Option<Rect>,
    /// แสงและสี (ทำหลังตัด/หมุน)
    pub adjust: crate::adjust::Adjust,
    /// ปรับเฉพาะส่วน (DECISIONS ข้อ 28) — ทำหลังแสงและสีของทั้งภาพ ตามลำดับ
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<crate::masks::Mask>,
    /// รีทัชใบหน้า (DECISIONS ข้อ 31): ผิวเนียน ลดริ้วรอย หน้าเรียว หน้าผอม
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retouch: Option<crate::retouch::Retouch>,
    /// ลบคน/สิ่งของ (DECISIONS ข้อ 42) — ทำก่อนทุกอย่างบนภาพเดิม
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removals: Vec<crate::remove::Removal>,
    /// ฟิลเตอร์ (DECISIONS ข้อ 97) — ทำหลังทุกอย่าง
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<crate::filters::Filter>,
    /// แต่งจากไฟล์ RAW คู่ของรูป (DECISIONS ข้อ 26) — แอปตั้งเองตอนบันทึก ไม่ใช่ค่าที่ผู้ใช้ปรับ
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub from_raw: bool,
}

pub const MAX_STRAIGHTEN: f64 = 45.0;
/// กรอบตัดเล็กสุด (สัดส่วนของแต่ละด้าน)
const MIN_CROP: f64 = 0.02;
const EPS: f64 = 1e-6;

impl EditSettings {
    pub fn validate(&self) -> Result<()> {
        self.adjust.validate()?;
        crate::masks::validate(&self.masks)?;
        crate::remove::validate(&self.removals)?;
        if let Some(r) = &self.retouch {
            r.validate()?;
        }
        if let Some(f) = &self.filter {
            f.validate()?;
        }
        if ![0, 90, 180, 270].contains(&self.rotate) {
            return Err(AppError::invalid("หมุนได้ทีละ 90 องศาเท่านั้น"));
        }
        if !self.straighten.is_finite() || self.straighten.abs() > MAX_STRAIGHTEN + EPS {
            return Err(AppError::invalid("ปรับเอียงได้ไม่เกิน 45 องศา"));
        }
        if let Some(c) = self.crop {
            let ok = [c.x, c.y, c.w, c.h].iter().all(|v| v.is_finite())
                && c.x >= -EPS
                && c.y >= -EPS
                && c.w >= MIN_CROP
                && c.h >= MIN_CROP
                && c.x + c.w <= 1.0 + EPS
                && c.y + c.h <= 1.0 + EPS;
            if !ok {
                return Err(AppError::invalid("กรอบตัดไม่ถูกต้อง"));
            }
        }
        Ok(())
    }

    /// ไม่ได้แต่งอะไรเลย (เก็บแบบนี้ = ลบการแต่ง)
    pub fn is_identity(&self) -> bool {
        self.is_geometry_identity()
            && self.adjust.is_neutral()
            && !self.has_masks()
            && !self.has_retouch()
            && self.removals.is_empty()
            && !self.has_filter()
    }

    /// มีฟิลเตอร์ที่มีผล
    pub fn has_filter(&self) -> bool {
        self.filter.as_ref().is_some_and(crate::filters::Filter::is_active)
    }

    /// มีรีทัชใบหน้าที่มีผล
    pub fn has_retouch(&self) -> bool {
        self.retouch.as_ref().is_some_and(crate::retouch::Retouch::is_active)
    }

    /// มีการปรับเฉพาะส่วนที่มีผล
    pub fn has_masks(&self) -> bool {
        self.masks.iter().any(crate::masks::Mask::is_active)
    }

    /// มีตัวผอม — ต้องแนบภาพน้ำหนักและฉากหลังที่เติมของรูปก่อนสร้างภาพ ([`crate::subject::prepare`])
    pub fn has_body(&self) -> bool {
        self.retouch.as_ref().is_some_and(|r| r.body > 0.0)
    }

    /// มีเครื่องมือแต่งหน้าที่ใช้จุดบนใบหน้า (DECISIONS ข้อ 98) — ต้องหาจุดของทุกหน้าก่อนสร้างภาพ
    pub fn has_face_tools(&self) -> bool {
        self.retouch.as_ref().is_some_and(crate::retouch::Retouch::needs_shapes)
    }

    /// ต้องแนบสิ่งที่ AI หาจากรูปก่อนสร้างภาพ ([`crate::subject::prepare`])
    pub(crate) fn needs_prepare(&self) -> bool {
        self.has_subject()
            || self.has_body()
            || self.has_people()
            || self.has_sky()
            || self.has_face_tools()
            || !self.removals.is_empty()
    }

    /// มี Mask ส่วนของคน (ผม ผิว เสื้อผ้า — AI) — ต้องแนบภาพน้ำหนักของส่วนของคนก่อนสร้างภาพ
    pub fn has_people(&self) -> bool {
        self.masks.iter().any(|m| matches!(m.area, crate::masks::Area::People { .. }))
    }

    /// มี Mask ท้องฟ้า (AI — DECISIONS ข้อ 44)
    pub fn has_sky(&self) -> bool {
        self.masks.iter().any(|m| matches!(m.area, crate::masks::Area::Sky { .. }))
    }

    /// มี Mask ตัวคน (AI) — ต้องแนบภาพน้ำหนักของรูปก่อนสร้างภาพ ([`crate::subject::prepare`])
    pub fn has_subject(&self) -> bool {
        self.masks.iter().any(|m| matches!(m.area, crate::masks::Area::Subject { .. }))
    }

    /// ไม่ได้ตัด หมุน หรือปรับเอียง (ขนาดและตำแหน่งของภาพเท่าเดิม)
    pub fn is_geometry_identity(&self) -> bool {
        self.rotate == 0 && self.straighten == 0.0 && self.crop.is_none_or(|c| c == FULL)
    }

    /// ภาพที่ได้เท่ากัน (กรอบตัดเต็มภาพ = ไม่ตัด)
    pub(crate) fn same_as(&self, other: &EditSettings) -> bool {
        let crop = |s: &EditSettings| s.crop.filter(|c| *c != FULL);
        self.rotate == other.rotate
            && self.straighten == other.straighten
            && crop(self) == crop(other)
            && self.adjust == other.adjust
            && self.masks == other.masks
            && self.retouch.as_ref().filter(|r| r.is_active()) == other.retouch.as_ref().filter(|r| r.is_active())
            && self.removals == other.removals
            && self.filter.as_ref().filter(|f| f.is_active()) == other.filter.as_ref().filter(|f| f.is_active())
            && self.from_raw == other.from_raw
    }
}

/// จุดตั้งต้นของการแต่งของรูป (DECISIONS ข้อ 26)
/// - รูปที่มีคู่ RAW ใช้ได้และยังไม่แต่ง (หรือแต่งจาก RAW ไว้): แต่งจาก RAW · ค่าที่นับว่า "ไม่ได้แต่ง" คือค่าจาก Lightroom
/// - การแต่งเดิมที่ทำกับ JPEG ยังเป็นของ JPEG แม้ภายหลังพบคู่ RAW (ค่าเดิมมีความหมายเท่าเดิม)
/// - รูปที่เป็นไฟล์ RAW เอง (ไม่มี JPEG คู่): ค่าที่นับว่า "ไม่ได้แต่ง" คือค่าตั้งต้นของ RAW แบบ Lightroom
///   ([`crate::raw::start_settings`] — ข้อ 50) · การแต่งที่บันทึกไว้ก่อนมีข้อนี้คงค่าเดิมทุกตัว
pub(crate) struct Origin {
    pub from_raw: bool,
    /// บันทึกค่านี้ = ลบการแต่ง (กลับเป็นไฟล์ของรูปตามเดิม) · None = ไม่รู้ตอนนี้ (ไฟล์ RAW ไม่พร้อม) จึงไม่ลบให้
    pub start: Option<EditSettings>,
}

pub(crate) fn origin(conn: &Connection, photo_id: &str, stored: Option<&EditSettings>) -> Result<Origin> {
    if is_raw_photo(conn, photo_id)? {
        return Ok(Origin { from_raw: false, start: Some(crate::raw::start_settings()) });
    }
    if stored.is_some_and(|s| !s.from_raw) {
        return Ok(Origin { from_raw: false, start: Some(EditSettings::default()) });
    }
    Ok(match (crate::pair::raw_edit(conn, photo_id)?, stored) {
        (crate::pair::RawEdit::Ready(base), _) => Origin { from_raw: true, start: Some(base.start.clone()) },
        (_, Some(_)) => Origin { from_raw: true, start: None },
        (_, None) => Origin { from_raw: false, start: Some(EditSettings::default()) },
    })
}

/// รูปนี้เป็นไฟล์ RAW เอง (ไม่ใช่ JPEG ที่มี RAW คู่) — ดูจากชื่อไฟล์ของรูป แบบเดียวกับที่คลังบอก UI
pub(crate) fn is_raw_photo(conn: &Connection, photo_id: &str) -> Result<bool> {
    let filename: Option<String> = conn
        .query_row("SELECT filename FROM photo_locations WHERE photo_id = ?1", [photo_id], |r| r.get(0))
        .optional()?;
    Ok(filename.is_some_and(|f| crate::raw::is_raw_path(Path::new(&f))))
}

impl Origin {
    /// ค่าปัจจุบันของรูป: ที่แต่งไว้ หรือค่าตั้งต้น
    pub fn current(&self, stored: Option<&EditSettings>) -> EditSettings {
        stored.cloned().or_else(|| self.start.clone()).unwrap_or_default()
    }

    /// ค่าที่จะบันทึก (ตั้ง `from_raw` ตามจุดตั้งต้น) — None = เท่ากับไม่ได้แต่ง ให้ลบการแต่ง
    pub fn to_store(&self, mut settings: EditSettings) -> Option<EditSettings> {
        settings.from_raw = self.from_raw;
        let unedited = match &self.start {
            // จุดตั้งต้นที่ไม่ใช่ "ไม่ปรับอะไรเลย" (RAW คู่ = ค่าจาก Lightroom · ไฟล์ RAW = ค่าตั้งต้นของ RAW):
            // "ไม่ปรับอะไรเลย" จึงเป็นการแต่งอย่างหนึ่ง (เช่นปิดความคมตั้งต้น) ต้องเก็บไว้
            Some(start) if self.from_raw || !start.is_identity() => settings.same_as(start),
            Some(_) => settings.is_identity(),
            None => false,
        };
        (!unedited).then_some(settings)
    }
}

/// การแปลงพิกัดระหว่างภาพเดิม (หลังหมุนตาม EXIF) กับภาพที่แต่ง ทุกพิกัดเป็นสัดส่วน 0–1
pub struct Geometry {
    /// ขนาดภาพหลังหมุนทีละ 90° (พิกเซล)
    w: f64,
    h: f64,
    quarter: u16,
    cos: f64,
    sin: f64,
    /// กรอบหลังปรับเอียง = ภาพหลังหมุน × scale (สี่เหลี่ยมใหญ่สุดที่อยู่ในภาพที่เอียงได้ทั้งหมด สัดส่วนเดิม)
    scale: f64,
    crop: Rect,
}

impl Geometry {
    /// `width`×`height` = ขนาดภาพเดิมหลังหมุนตาม EXIF
    pub fn new(width: u32, height: u32, s: &EditSettings) -> Geometry {
        let (w, h) = if s.rotate % 180 == 90 { (height, width) } else { (width, height) };
        let (w, h) = (w.max(1) as f64, h.max(1) as f64);
        let (sin, cos) = s.straighten.to_radians().sin_cos();
        let (sa, ca) = (sin.abs(), cos.abs());
        let scale = (w / (w * ca + h * sa)).min(h / (w * sa + h * ca));
        Geometry { w, h, quarter: s.rotate, cos, sin, scale, crop: s.crop.unwrap_or(FULL) }
    }

    /// ด้านยาวของกรอบก่อนตัด เป็นพิกเซลของภาพที่แต่งขนาด `width`×`height` — รัศมีของ Texture/Clarity/Dehaze และขอบเผื่อของ
    /// Mask คิดจากค่านี้ ตัดภาพแล้วผลไม่เปลี่ยน (ตัวอย่างสดคิดแบบเดียวกัน: [`crate::preview`])
    /// ขนาดภาพเดิมก่อนหมุนทีละ 90° ของการแต่ง (พิกเซลของภาพที่วาด) — สัดส่วนกว้าง:สูงของภาพเดิม
    pub fn source_size(&self) -> (f64, f64) {
        if self.quarter % 180 == 90 {
            (self.h, self.w)
        } else {
            (self.w, self.h)
        }
    }

    pub fn frame_long(&self, width: u32, height: u32) -> f64 {
        (width as f64 / self.crop.w).max(height as f64 / self.crop.h)
    }

    /// ขนาดของภาพที่แต่ง (พิกเซล)
    pub fn output_size(&self) -> (u32, u32) {
        let px = |v: f64| (v.round() as u32).max(1);
        (px(self.crop.w * self.scale * self.w), px(self.crop.h * self.scale * self.h))
    }

    fn quarter_forward(&self, u: f64, v: f64) -> (f64, f64) {
        match self.quarter {
            90 => (1.0 - v, u),
            180 => (1.0 - u, 1.0 - v),
            270 => (v, 1.0 - u),
            _ => (u, v),
        }
    }

    fn quarter_inverse(&self, u: f64, v: f64) -> (f64, f64) {
        match self.quarter {
            90 => (v, 1.0 - u),
            180 => (1.0 - u, 1.0 - v),
            270 => (1.0 - v, u),
            _ => (u, v),
        }
    }

    /// จุดบนภาพเดิม → จุดบนภาพที่แต่ง
    pub fn forward(&self, u: f64, v: f64) -> (f64, f64) {
        let (u, v) = self.quarter_forward(u, v);
        let (px, py) = ((u - 0.5) * self.w, (v - 0.5) * self.h);
        let (rx, ry) = (px * self.cos - py * self.sin, px * self.sin + py * self.cos);
        let (fu, fv) = (rx / (self.scale * self.w) + 0.5, ry / (self.scale * self.h) + 0.5);
        ((fu - self.crop.x) / self.crop.w, (fv - self.crop.y) / self.crop.h)
    }

    /// จุดบนภาพที่แต่ง → จุดบนภาพหลังหมุนทีละ 90° (ก่อนปรับเอียง)
    fn to_rotated(&self, a: f64, b: f64) -> (f64, f64) {
        let (fu, fv) = (self.crop.x + a * self.crop.w, self.crop.y + b * self.crop.h);
        let (rx, ry) = ((fu - 0.5) * self.scale * self.w, (fv - 0.5) * self.scale * self.h);
        let (px, py) = (rx * self.cos + ry * self.sin, -rx * self.sin + ry * self.cos);
        (px / self.w + 0.5, py / self.h + 0.5)
    }

    /// จุดบนภาพที่แต่ง → จุดบนภาพเดิม
    pub fn inverse(&self, a: f64, b: f64) -> (f64, f64) {
        let (u, v) = self.to_rotated(a, b);
        self.quarter_inverse(u, v)
    }

    /// กรอบใบหน้าบนภาพเดิม → บนภาพที่แต่ง (กรอบตั้งตรงที่ครอบมุมทั้งสี่ ตัดส่วนที่ล้นออก)
    /// None = เหลือในภาพที่แต่งไม่ถึงครึ่ง (ถูกตัดออก)
    pub fn map_box(&self, b: BBox) -> Option<BBox> {
        let pts = corners(b).map(|(u, v)| self.forward(u, v));
        let (x0, y0, x1, y1) = bounds(&pts);
        let full = (x1 - x0) * (y1 - y0);
        let (cx0, cy0, cx1, cy1) = (x0.clamp(0.0, 1.0), y0.clamp(0.0, 1.0), x1.clamp(0.0, 1.0), y1.clamp(0.0, 1.0));
        let visible = (cx1 - cx0).max(0.0) * (cy1 - cy0).max(0.0);
        (full > 0.0 && visible >= full * 0.5).then_some(BBox { x: cx0, y: cy0, w: cx1 - cx0, h: cy1 - cy0 })
    }

    /// กรอบที่วาดบนภาพที่แต่ง → กรอบบนภาพเดิม (ใช้เก็บใบหน้าที่ผู้ใช้วาดเอง)
    pub fn unmap_box(&self, b: BBox) -> BBox {
        let pts = corners(b).map(|(a, c)| self.inverse(a, c));
        let (x0, y0, x1, y1) = bounds(&pts);
        let (x0, y0, x1, y1) = (x0.clamp(0.0, 1.0), y0.clamp(0.0, 1.0), x1.clamp(0.0, 1.0), y1.clamp(0.0, 1.0));
        BBox { x: x0, y: y0, w: (x1 - x0).max(0.0), h: (y1 - y0).max(0.0) }
    }
}

fn corners(b: BBox) -> [(f64, f64); 4] {
    [(b.x, b.y), (b.x + b.w, b.y), (b.x, b.y + b.h), (b.x + b.w, b.y + b.h)]
}

fn bounds(pts: &[(f64, f64); 4]) -> (f64, f64, f64, f64) {
    pts.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |(x0, y0, x1, y1), &(x, y)| {
        (x0.min(x), y0.min(y), x1.max(x), y1.max(y))
    })
}

/// ภาพที่แต่งจากภาพเดิมที่หมุนตาม EXIF แล้ว (ขนาดใดก็ได้ — พิกัดเป็นสัดส่วน)
pub fn render(img: DynamicImage, s: &EditSettings) -> DynamicImage {
    render_with(img, s, crate::adjust::Profile::Display)
}

/// เหมือน [`render`] ตามชนิดของภาพต้นทาง (RAW: `img` เป็นภาพ 8 บิตของโทนตั้งต้น)
pub fn render_with(img: DynamicImage, s: &EditSettings, profile: crate::adjust::Profile) -> DynamicImage {
    let g = Geometry::new(img.width(), img.height(), s);
    // หน้าเรียว/หน้าผอมทำบนภาพเดิมก่อนตัด/หมุน (DECISIONS ข้อ 31)
    let framed = render_geometry(crate::retouch::warp_image(img, s), s);
    let long = g.frame_long(framed.width(), framed.height());
    with_local_edits(crate::adjust::apply_profile_in_frame(framed, &s.adjust, profile, long), &g, s)
}

/// ผิวเนียน/ลดริ้วรอย (DECISIONS ข้อ 31) แล้วแต่งหน้า (ข้อ 98) แล้วปรับเฉพาะส่วน (ข้อ 28) แล้วฟิลเตอร์ (ข้อ 97) บนภาพที่แต่งแล้วทั้งกรอบ
/// — `g` ของภาพเดิมที่ภาพนี้มาจาก
pub(crate) fn with_local_edits(img: DynamicImage, g: &Geometry, s: &EditSettings) -> DynamicImage {
    if !s.has_masks() && !s.has_retouch() && !s.has_filter() {
        return img;
    }
    let (w, h) = (img.width() as usize, img.height() as usize);
    let edit = |px: &mut [u8], stride: usize| {
        crate::retouch::smooth_faces(px, w, h, stride, g, s.retouch.as_ref());
        crate::beauty::apply(px, w, h, stride, g, s.retouch.as_ref());
        crate::masks::apply(px, w, h, stride, g, &s.masks, s.retouch.as_ref());
        let at = crate::adjust::Placement { long: w.max(h) as f64, x: 0, y: 0, width: w, height: h };
        crate::filters::apply(px, w, h, stride, s.filter.as_ref(), Some(at));
    };
    match img {
        // ภาพที่มีส่วนโปร่งใส (PNG): คงช่อง alpha ไว้ ให้ขั้นส่งออกปูพื้นขาวตามเดิม
        DynamicImage::ImageRgba8(mut rgba) => {
            edit(&mut rgba, 4);
            DynamicImage::ImageRgba8(rgba)
        }
        other => {
            let mut rgb = other.into_rgb8();
            edit(&mut rgb, 3);
            DynamicImage::ImageRgb8(rgb)
        }
    }
}

/// ตัด หมุน ปรับเอียง (ภาพ 8 บิต หรือภาพ RAW แบบทศนิยม)
pub(crate) fn render_geometry(img: DynamicImage, s: &EditSettings) -> DynamicImage {
    if s.is_geometry_identity() {
        return img;
    }
    let g = Geometry::new(img.width(), img.height(), s);
    let img = match s.rotate {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img,
    };
    let (ow, oh) = g.output_size();
    if s.straighten == 0.0 {
        // ไม่เอียง: ตัดตามพิกเซลตรง ๆ ไม่ต้องสุ่มสีใหม่
        let (w, h) = (img.width(), img.height());
        let x = ((g.crop.x * w as f64).round() as u32).min(w - 1);
        let y = ((g.crop.y * h as f64).round() as u32).min(h - 1);
        return img.crop_imm(x, y, ow.min(w - x), oh.min(h - y));
    }
    match img {
        DynamicImage::ImageRgb8(src) => DynamicImage::ImageRgb8(resample(&src, &g, ow, oh)),
        DynamicImage::ImageLuma8(src) => DynamicImage::ImageLuma8(resample(&src, &g, ow, oh)),
        DynamicImage::ImageRgb32F(src) => DynamicImage::ImageRgb32F(resample(&src, &g, ow, oh)),
        other => DynamicImage::ImageRgba8(resample(&other.to_rgba8(), &g, ow, oh)),
    }
}

/// ค่าของหนึ่งช่องสีที่ resample ได้: 8 บิต (ปัดเป็นจำนวนเต็ม) หรือทศนิยม (ภาพ RAW เชิงเส้น)
pub(crate) trait Channel: image::Primitive {
    fn get(self) -> f64;
    fn put(v: f64) -> Self;
}

impl Channel for u8 {
    fn get(self) -> f64 {
        self as f64
    }
    fn put(v: f64) -> u8 {
        v.round() as u8
    }
}

impl Channel for f32 {
    fn get(self) -> f64 {
        self as f64
    }
    fn put(v: f64) -> f32 {
        v as f32
    }
}

/// ทุกพิกเซลของภาพที่แต่งย้อนไปหาจุดบนภาพหลังหมุน แล้วผสมสี่พิกเซลรอบ ๆ (bilinear)
fn resample<P: Pixel>(
    src: &ImageBuffer<P, Vec<P::Subpixel>>,
    g: &Geometry,
    ow: u32,
    oh: u32,
) -> ImageBuffer<P, Vec<P::Subpixel>>
where
    P::Subpixel: Channel,
{
    let n = P::CHANNEL_COUNT as usize;
    let (sw, sh) = (src.width() as usize, src.height() as usize);
    let raw = src.as_raw();
    let mut out = vec![<P::Subpixel as Channel>::put(0.0); ow as usize * oh as usize * n];
    for (j, row) in out.chunks_exact_mut(ow as usize * n).enumerate() {
        let b = (j as f64 + 0.5) / oh as f64;
        for (i, px) in row.chunks_exact_mut(n).enumerate() {
            let (u, v) = g.to_rotated((i as f64 + 0.5) / ow as f64, b);
            let (x, y) =
                ((u * sw as f64 - 0.5).clamp(0.0, (sw - 1) as f64), (v * sh as f64 - 0.5).clamp(0.0, (sh - 1) as f64));
            let (x0, y0) = (x.floor() as usize, y.floor() as usize);
            let (x1, y1) = ((x0 + 1).min(sw - 1), (y0 + 1).min(sh - 1));
            let (fx, fy) = (x - x0 as f64, y - y0 as f64);
            let at = |xx: usize, yy: usize, c: usize| raw[(yy * sw + xx) * n + c].get();
            for (c, value) in px.iter_mut().enumerate() {
                let top = at(x0, y0, c) * (1.0 - fx) + at(x1, y0, c) * fx;
                let bottom = at(x0, y1, c) * (1.0 - fx) + at(x1, y1, c) * fx;
                *value = Channel::put(top * (1.0 - fy) + bottom * fy);
            }
        }
    }
    ImageBuffer::from_raw(ow, oh, out).expect("ขนาด buffer ตรงกับภาพ")
}

// ───────────────────────── เก็บในคลัง / cache ─────────────────────────

/// ด้านยาวของภาพที่แต่งที่ตัวดูภาพใช้ (พอสำหรับจอทั่วไป ภาพเต็มความละเอียดได้ตอนส่งออก)
pub const VIEW_EDGE: u32 = 2560;

pub(crate) struct Stored {
    pub edit_id: String,
    pub settings: EditSettings,
}

pub(crate) fn load(conn: &Connection, photo_id: &str) -> Result<Option<Stored>> {
    let row: Option<(String, String)> = conn
        .query_row("SELECT edit_id, settings FROM photo_edits WHERE photo_id = ?1", [photo_id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    row.map(|(edit_id, json)| Ok(Stored { edit_id, settings: serde_json::from_str(&json)? })).transpose()
}

/// การแปลงพิกัดของรูปที่ revision นี้เป็นของ — None เมื่อไม่ได้ตัด/หมุน หรือยังไม่รู้ขนาดภาพ
pub(crate) fn geometry_for_revision(conn: &Connection, revision_id: &str) -> Result<Option<Geometry>> {
    let row: Option<(u32, u32, Option<String>)> = conn
        .query_row(
            "SELECT r.width, r.height, pe.settings FROM photo_revisions r
             LEFT JOIN photo_edits pe ON pe.photo_id = r.photo_id WHERE r.id = ?1",
            [revision_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(match row {
        Some((w, h, Some(json))) if w > 0 && h > 0 => {
            let settings: EditSettings = serde_json::from_str(&json)?;
            // แต่งแค่แสงสี: ตำแหน่งเท่าเดิม ไม่ต้องแปลงกรอบ
            (!settings.is_geometry_identity()).then(|| Geometry::new(w, h, &settings))
        }
        _ => None,
    })
}

pub(crate) fn cache_path(cache_dir: &Path, photo_id: &str, edit_id: &str, kind: &str) -> PathBuf {
    cache_dir.join("edits").join(format!("{photo_id}-{edit_id}-{kind}.jpg"))
}

/// ภาพที่แต่งย่อให้ด้านยาวไม่เกิน `max_edge` เป็น JPEG — ถอดรหัสต้นฉบับเท่าที่ต้องใช้
/// (`bytes` เป็นต้นฉบับ หรือภาพย่อของแอปซึ่งหมุนตั้งตรงแล้ว ก็ได้ — ภาพย่อของรูป RAW ใช้ `profile` = Raw)
pub(crate) fn preview_jpeg(
    bytes: &[u8],
    s: &EditSettings,
    max_edge: u32,
    quality: u8,
    profile: crate::adjust::Profile,
) -> Result<Vec<u8>> {
    media::encode_jpeg(&render_small(bytes, s, max_edge, profile)?, quality)
}

/// ภาพที่แต่งย่อให้ด้านยาวไม่เกิน `max_edge` — ถอดรหัสต้นฉบับเท่าที่ต้องใช้ (ถอดเผื่อส่วนที่ถูกตัดออก)
/// · ไฟล์ RAW ล้างจากข้อมูลเซนเซอร์ (`profile` ใช้กับภาพ 8 บิตเท่านั้น)
pub(crate) fn render_small(
    bytes: &[u8],
    s: &EditSettings,
    max_edge: u32,
    profile: crate::adjust::Profile,
) -> Result<DynamicImage> {
    if crate::raw::is_raw_bytes(bytes) {
        return Ok(DynamicImage::ImageRgb8(crate::raw::render(bytes, s, max_edge)?));
    }
    let need = match media::upright_dimensions(bytes) {
        Some((w, h)) if w > 0 && h > 0 => {
            let (ow, oh) = Geometry::new(w, h, s).output_size();
            let ratio = ow.max(oh) as f64 / w.max(h) as f64;
            (max_edge as f64 / ratio).ceil() as u32
        }
        _ => u32::MAX,
    };
    let img = render_with(media::decode_upright(bytes, need)?, s, profile);
    Ok(if img.width().max(img.height()) > max_edge { img.thumbnail(max_edge, max_edge) } else { img })
}

/// การแต่งของรูปหนึ่งตอนนี้ (สำหรับผู้ช่วย AI)
pub(crate) struct EditState {
    /// ที่บันทึกไว้ (None = ไม่ได้แต่ง)
    pub stored: Option<EditSettings>,
    /// ค่าปัจจุบัน: ที่บันทึกไว้ หรือค่าที่นับว่าไม่ได้แต่ง
    pub current: EditSettings,
    /// ค่าที่นับว่าไม่ได้แต่ง (รูปคู่ RAW = ค่าจาก Lightroom)
    pub unedited: EditSettings,
}

pub(crate) fn state(app: &App, photo_id: &str) -> Result<EditState> {
    crate::pair::ensure_start(app, photo_id)?;
    let conn = app.db();
    let stored = load(&conn, photo_id)?.map(|s| s.settings);
    let origin = origin(&conn, photo_id, stored.as_ref())?;
    let current = origin.current(stored.as_ref());
    let unedited = origin.start.unwrap_or_default();
    Ok(EditState { stored, current, unedited })
}

/// ภาพของรูปหลังตัด/หมุนตาม `s` แต่ยังไม่ปรับแสงสี ด้านยาวไม่เกิน `max_edge` จากต้นทางที่การแต่งใช้ (ไฟล์ของรูป
/// หรือ RAW คู่) และสูตรแสงสีที่ใช้กับภาพนั้น — ต้นทางไม่พร้อมใช้ภาพย่อของแอปแทน
pub(crate) fn render_base(
    app: &App,
    photo_id: &str,
    s: &EditSettings,
    max_edge: u32,
) -> Result<(DynamicImage, crate::adjust::Profile)> {
    let geometry = EditSettings { adjust: Default::default(), ..s.clone() };
    if s.from_raw {
        crate::pair::ensure_start(app, photo_id)?;
        let raw = { crate::pair::raw_edit(&app.db(), photo_id)? };
        if let crate::pair::RawEdit::Ready(base) = raw {
            if let Ok(bytes) = media::read_file(&base.raw_path) {
                let img = crate::pair::render(&bytes, &base, &geometry, max_edge)?;
                return Ok((DynamicImage::ImageRgb8(img), crate::adjust::Profile::Raw));
            }
        }
    }
    let path = { crate::catalog::photo_path(&app.db(), photo_id)? };
    let profile = crate::assets::profile_of(Path::new(&path));
    let bytes = crate::assets::source_or_plain_thumb(app, photo_id)?;
    Ok((render_small(&bytes, &geometry, max_edge, profile)?, profile))
}

/// ส่วนของการแต่งที่จะวางให้รูปอื่น (แบบ "Paste Settings" ของ Lightroom)
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditParts {
    /// ตัด หมุน ปรับเอียง (แต่ละรูปมักตัดต่างกัน — UI ไม่ติ๊กไว้ก่อน)
    pub geometry: bool,
    /// ค่าแสง คอนทราสต์ ส่วนสว่าง เงา จุดขาว จุดดำ Texture Clarity Dehaze และเส้นโค้งโทน
    pub light: bool,
    /// อุณหภูมิสี โทนสี ความสดของสี ความอิ่มสี และ HSL
    pub color: bool,
    /// ปรับเฉพาะส่วน (DECISIONS ข้อ 28) — บริเวณใบหน้าใช้ใบหน้าของแต่ละรูปเอง
    #[serde(default)]
    pub masks: bool,
    /// รีทัชใบหน้า (DECISIONS ข้อ 31) — ใช้ใบหน้าของแต่ละรูปเอง
    #[serde(default)]
    pub retouch: bool,
    /// เมคอัพ (DECISIONS ข้อ 100) — แยกจากรีทัช: ทุกคนในรูปที่วางได้สีเดียวกัน จึงต้องเลือกเอง
    #[serde(default)]
    pub makeup: bool,
    /// ฟิลเตอร์และความแรง (DECISIONS ข้อ 97)
    #[serde(default)]
    pub filter: bool,
    /// เพิ่ม Mask ของ `from` ให้รูป (แทนอันที่รหัสเดียวกัน) โดยไม่ลบ Mask อื่นของรูป — ใช้ preset ที่มี Mask ตัวคน
    #[serde(default)]
    pub add_masks: bool,
}

impl EditParts {
    /// การแต่งเดิมของรูป แทนเฉพาะส่วนที่เลือกด้วยค่าจาก `from` · `faces` = กรอบใบหน้าของรูปนั้น (บนภาพเดิม) ·
    /// `theirs` = ค่าแต่งหน้าที่ `from` ตั้งแยกไว้ให้คนเดียวกับใบหน้านั้น ([`crate::retouch::Retouch::paste`])
    pub fn merge(
        self,
        mut base: EditSettings,
        from: &EditSettings,
        faces: &[[f64; 4]],
        theirs: &[Option<Look>],
    ) -> EditSettings {
        if self.masks {
            base.masks = from.masks.iter().map(|m| m.on_faces(faces)).collect();
        } else if self.add_masks && !from.masks.is_empty() {
            let added: Vec<_> = from.masks.iter().map(|m| m.on_faces(faces)).collect();
            base.masks = crate::masks::add(&base.masks, &added);
        }
        if self.retouch || self.makeup {
            base.retouch = crate::retouch::Retouch::paste(
                base.retouch.as_ref(),
                from.retouch.as_ref(),
                faces,
                theirs,
                self.retouch,
                self.makeup,
            );
        }
        if self.filter {
            base.filter = from.filter.clone();
        }
        if self.geometry {
            (base.rotate, base.straighten, base.crop) = (from.rotate, from.straighten, from.crop);
        }
        let (a, f) = (&mut base.adjust, &from.adjust);
        if self.light {
            (a.exposure, a.contrast, a.highlights, a.shadows, a.whites, a.blacks) =
                (f.exposure, f.contrast, f.highlights, f.shadows, f.whites, f.blacks);
            (a.texture, a.clarity, a.dehaze) = (f.texture, f.clarity, f.dehaze);
            (a.parametric, a.parametric_split) = (f.parametric, f.parametric_split);
            (a.curve, a.curve_red, a.curve_green, a.curve_blue) =
                (f.curve.clone(), f.curve_red.clone(), f.curve_green.clone(), f.curve_blue.clone());
            (a.levels, a.levels_red, a.levels_green, a.levels_blue) =
                (f.levels, f.levels_red, f.levels_green, f.levels_blue);
            a.vignette = f.vignette;
            a.sharpen = f.sharpen;
            a.denoise = f.denoise;
        }
        if self.color {
            (a.temperature, a.tint, a.vibrance, a.saturation) = (f.temperature, f.tint, f.vibrance, f.saturation);
            (a.hue, a.sat, a.lum) = (f.hue, f.sat, f.lum);
            a.grading = f.grading;
        }
        base
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    /// รูปที่การแต่งเปลี่ยน
    pub updated: usize,
    /// รูปที่ได้ค่าเดิมอยู่แล้ว
    pub unchanged: usize,
    /// รูปที่ยังเตรียมข้อมูลไม่เสร็จ (ไม่รู้ขนาดภาพ) จึงข้าม
    pub not_ready: usize,
}

fn rect(b: &BBox) -> [f64; 4] {
    [b.x, b.y, b.w, b.h]
}

/// ค่าแต่งหน้าที่ตั้งแยกไว้ของแต่ละคนที่ยืนยันชื่อแล้วในรูปต้นทาง (DECISIONS ข้อ 101)
fn looks_by_person(conn: &Connection, photo_id: &str, settings: &EditSettings) -> Result<HashMap<String, Look>> {
    let Some(retouch) = settings.retouch.as_ref().filter(|r| r.own.iter().any(Option::is_some)) else {
        return Ok(HashMap::new());
    };
    let revision: Option<String> = conn
        .query_row("SELECT current_revision_id FROM photos WHERE id = ?1", [photo_id], |r| r.get(0))
        .optional()?
        .flatten();
    let faces = revision.map_or(Ok(vec![]), |r| crate::faces::for_revision(conn, &r))?;
    Ok(faces.into_iter().filter_map(|f| Some((f.person?.id, retouch.own_at(&rect(&f.bbox))?))).collect())
}

/// วางการแต่งให้หลายรูปพร้อมกัน — เก็บค่าอย่างเดียว ภาพที่แต่งสร้างเมื่อถูกเปิดดู ไฟล์ต้นฉบับไม่ถูกแตะ ·
/// `from_photo` = รูปที่คัดลอกการแต่งมา: ค่าแต่งหน้าที่ตั้งแยกไว้ทีละคนตามคนนั้นไป (None = ใช้ค่าของทุกคนอย่างเดียว)
pub fn apply_many(
    app: &App,
    selection: &crate::export::SelectionSpec,
    settings: &EditSettings,
    parts: EditParts,
    from_photo: Option<&str>,
) -> Result<ApplyResult> {
    settings.validate()?;
    if !(parts.geometry
        || parts.light
        || parts.color
        || parts.masks
        || parts.retouch
        || parts.makeup
        || parts.filter
        || parts.add_masks)
    {
        return Err(AppError::invalid("เลือกอย่างน้อยหนึ่งส่วนที่จะวาง"));
    }
    let mut result = ApplyResult { updated: 0, unchanged: 0, not_ready: 0 };
    let mut stale = Vec::new();
    let rows = { crate::export::load_items(&app.db(), selection)? };
    if rows.is_empty() {
        return Err(AppError::invalid("ยังไม่ได้เลือกรูป"));
    }
    // ค่าเริ่มต้นของรูปคู่ RAW คิดก่อน (อ่านไฟล์) ไม่ถือฐานข้อมูลระหว่างนั้น
    for row in &rows {
        crate::pair::ensure_start(app, &row.photo_id)?;
    }
    {
        let conn = app.db();
        let tx = conn.unchecked_transaction()?;
        let people = from_photo.map_or(Ok(HashMap::new()), |id| looks_by_person(&tx, id, settings))?;
        for row in rows {
            if row.width == 0 || row.height == 0 {
                result.not_ready += 1;
                continue;
            }
            let old = load(&tx, &row.photo_id)?;
            let stored = old.as_ref().map(|o| &o.settings);
            let origin = origin(&tx, &row.photo_id, stored)?;
            let base = origin.current(stored);
            let faces = if parts.masks || parts.retouch || parts.makeup || parts.add_masks {
                crate::faces::for_revision(&tx, &row.revision_id)?
            } else {
                vec![]
            };
            let boxes: Vec<_> = faces.iter().map(|f| rect(&f.bbox)).collect();
            let theirs: Vec<_> =
                faces.iter().map(|f| f.person.as_ref().and_then(|p| people.get(&p.id)).copied()).collect();
            let mut next = parts.merge(base.clone(), settings, &boxes, &theirs);
            next.from_raw = origin.from_raw;
            if next == base {
                result.unchanged += 1;
                continue;
            }
            match origin.to_store(next) {
                None => {
                    tx.execute("DELETE FROM photo_edits WHERE photo_id = ?1", [&row.photo_id])?;
                }
                Some(next) => {
                    tx.execute(
                        "INSERT INTO photo_edits(photo_id, edit_id, settings, updated_at) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(photo_id) DO UPDATE SET edit_id = excluded.edit_id, settings = excluded.settings,
                           updated_at = excluded.updated_at",
                        params![row.photo_id, util::new_id(), serde_json::to_string(&next)?, util::now()],
                    )?;
                }
            }
            if let Some(old) = old {
                stale.push((row.photo_id, old.edit_id));
            }
            result.updated += 1;
        }
        db::bump_revision(&tx)?;
        tx.commit()?;
    }
    forget_cached(app, &stale);
    app.notify(&["photos"]);
    Ok(result)
}

/// ลบภาพที่แต่งของการแต่งที่ไม่ใช้แล้ว (รูป, `edit_id`) ออกจาก cache
pub(crate) fn forget_cached(app: &App, edits: &[(String, String)]) {
    for (photo_id, edit_id) in edits {
        for kind in ["thumb", "view"] {
            let _ = std::fs::remove_file(cache_path(&app.cache_dir, photo_id, edit_id, kind));
        }
    }
}

/// บันทึกการแต่งของรูปหนึ่ง (ไม่ได้แต่งอะไร = ลบการแต่ง) — ไฟล์ต้นฉบับไม่ถูกแตะ
pub fn save(app: &App, photo_id: &str, settings: EditSettings) -> Result<catalog::PhotoDetails> {
    settings.validate()?;
    crate::pair::ensure_start(app, photo_id)?;
    store(app, photo_id, |conn, old| Ok(origin(conn, photo_id, old)?.to_store(settings)))
}

/// ลบการแต่ง กลับเป็นไฟล์ของรูปตามเดิม (รูปที่มีคู่ RAW = JPEG ที่ส่งออกไว้)
pub fn reset(app: &App, photo_id: &str) -> Result<catalog::PhotoDetails> {
    store(app, photo_id, |_, _| Ok(None))
}

/// `decide` ได้การแต่งเดิมแล้วคืนค่าที่จะเก็บ (None = ลบการแต่ง)
fn store(
    app: &App,
    photo_id: &str,
    decide: impl FnOnce(&Connection, Option<&EditSettings>) -> Result<Option<EditSettings>>,
) -> Result<catalog::PhotoDetails> {
    {
        let conn = app.db();
        let (w, h): (i64, i64) = conn
            .query_row(
                &format!(
                    "SELECT r.width, r.height FROM photos p JOIN photo_revisions r ON r.id = p.current_revision_id
                     WHERE p.id = ?1 AND {}",
                    catalog::PHOTO_IN_LIBRARY
                ),
                [photo_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| AppError::not_found("รูป"))?;
        if w <= 0 || h <= 0 {
            return Err(AppError::invalid("รูปนี้ยังเตรียมข้อมูลไม่เสร็จ รอสักครู่แล้วลองใหม่"));
        }
        let old = load(&conn, photo_id)?;
        let next = decide(&conn, old.as_ref().map(|o| &o.settings))?;
        let tx = conn.unchecked_transaction()?;
        match next {
            None => {
                tx.execute("DELETE FROM photo_edits WHERE photo_id = ?1", [photo_id])?;
            }
            Some(settings) => {
                tx.execute(
                    "INSERT INTO photo_edits(photo_id, edit_id, settings, updated_at) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(photo_id) DO UPDATE SET edit_id = excluded.edit_id, settings = excluded.settings,
                       updated_at = excluded.updated_at",
                    params![photo_id, util::new_id(), serde_json::to_string(&settings)?, util::now()],
                )?;
            }
        }
        db::bump_revision(&tx)?;
        tx.commit()?;
        // ภาพที่แต่งครั้งก่อนไม่ถูกใช้อีก
        if let Some(old) = old {
            for kind in ["thumb", "view"] {
                let _ = std::fs::remove_file(cache_path(&app.cache_dir, photo_id, &old.edit_id, kind));
            }
        }
    }
    app.notify(&["photos"]);
    catalog::get_photo_details(app, photo_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(rotate: u16, straighten: f64, crop: Option<Rect>) -> EditSettings {
        EditSettings { rotate, straighten, crop, ..Default::default() }
    }

    #[test]
    fn texture_on_a_cropped_photo_uses_the_whole_frame_like_the_live_preview() {
        // ตัดครึ่งซ้ายของภาพ 96×32 → ภาพที่แต่ง 48×32 · ตัวอย่างสดคิดรัศมีจากด้านยาวของทั้งกรอบ (96) ไฟล์ที่บันทึกต้องเหมือนกัน
        // (เทสต์สุ่ม tests/preview_parity.rs จับได้ว่าเคยใช้ด้านยาวของส่วนที่ตัด ผลจึงต่างกันเมื่อตัดภาพ)
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_raw(96, 32, crate::local::test_image(96, 32)).unwrap());
        let mut s = settings(0, 0.0, Some(Rect { x: 0.0, y: 0.0, w: 0.5, h: 1.0 }));
        s.adjust = crate::adjust::Adjust { texture: 80.0, clarity: 60.0, dehaze: 30.0, ..Default::default() };
        let out = render_with(img.clone(), &s, crate::adjust::Profile::Display).into_rgb8();
        assert_eq!(out.dimensions(), (48, 32));
        let mut want = render_geometry(img, &s).into_rgb8();
        crate::local::apply(&mut want, 48, 32, 3, 96.0, &s.adjust);
        assert_eq!(out, want);
        assert_eq!(Geometry::new(96, 32, &s).frame_long(48, 32), 96.0);
    }

    /// ค่าที่จะเก็บตามจุดตั้งต้นของรูป (DECISIONS ข้อ 26, 50)
    #[test]
    fn what_counts_as_unedited_depends_on_where_the_photo_starts() {
        let identity = EditSettings::default();
        let brighter = EditSettings {
            adjust: crate::adjust::Adjust { exposure: 0.5, ..Default::default() },
            ..Default::default()
        };
        // ภาพทั่วไป: ไม่ปรับอะไรเลย = ไม่ได้แต่ง (รวมกรอบตัดเต็มภาพ)
        let jpeg = Origin { from_raw: false, start: Some(identity.clone()) };
        assert!(jpeg.to_store(identity.clone()).is_none());
        assert!(jpeg.to_store(settings(0, 0.0, Some(FULL))).is_none());
        assert_eq!(jpeg.to_store(brighter.clone()), Some(brighter.clone()));
        // ไฟล์ RAW: ค่าตั้งต้นของ RAW = ไม่ได้แต่ง · ไม่ปรับอะไรเลย (ปิดความคมตั้งต้น) = การแต่ง ต้องเก็บ
        let start = crate::raw::start_settings();
        let raw = Origin { from_raw: false, start: Some(start.clone()) };
        assert!(raw.to_store(start.clone()).is_none());
        assert!(raw.to_store(EditSettings { crop: Some(FULL), ..start.clone() }).is_none());
        assert_eq!(raw.to_store(identity.clone()), Some(identity.clone()));
        // การแต่งที่เก็บไว้ก่อนมีค่าตั้งต้น (ไม่มีความคม) คงค่าเดิมทุกตัว ทั้งตอนอ่านและตอนบันทึกซ้ำ
        assert_eq!(raw.current(Some(&brighter)), brighter);
        assert_eq!(raw.to_store(brighter.clone()), Some(brighter.clone()));
        assert_eq!(raw.current(None), start);
        // รูปคู่ RAW: ค่าจาก Lightroom = ไม่ได้แต่ง แม้ค่านั้นจะไม่ปรับอะไรเลย
        let from_raw = |s: &EditSettings| EditSettings { from_raw: true, ..s.clone() };
        let pair = Origin { from_raw: true, start: Some(from_raw(&brighter)) };
        assert!(pair.to_store(brighter.clone()).is_none());
        assert_eq!(pair.to_store(identity.clone()), Some(from_raw(&identity)));
        // ไม่รู้จุดตั้งต้น (ไฟล์ RAW คู่ไม่พร้อม): ไม่ลบการแต่งให้
        assert!(Origin { from_raw: true, start: None }.to_store(identity).is_some());
    }

    /// ฟิลเตอร์อย่างเดียวก็เป็นการแต่ง (DECISIONS ข้อ 97) · ความแรง 0 = ไม่ได้แต่ง · วางส่วนอื่นแล้วฟิลเตอร์ของรูปอยู่ครบ
    #[test]
    fn a_filter_alone_is_an_edit_and_only_its_own_part_replaces_it() {
        let with = |id: &str, amount: f64| EditSettings {
            filter: Some(crate::filters::Filter { id: id.into(), amount }),
            ..Default::default()
        };
        let jpeg = Origin { from_raw: false, start: Some(EditSettings::default()) };
        assert_eq!(jpeg.to_store(with("saffron", 80.0)), Some(with("saffron", 80.0)));
        assert!(jpeg.to_store(with("saffron", 0.0)).is_none());
        assert!(with("saffron", 80.0).is_geometry_identity(), "ฟิลเตอร์ไม่เปลี่ยนกรอบใบหน้า");

        let brighter = EditSettings {
            adjust: crate::adjust::Adjust { exposure: 0.5, ..Default::default() },
            ..with("mono-bold", 100.0)
        };
        let light = EditParts { light: true, color: true, ..Default::default() };
        let merged = light.merge(with("saffron", 80.0), &brighter, &[], &[]);
        assert_eq!((merged.filter, merged.adjust.exposure), (with("saffron", 80.0).filter, 0.5));
        let filter = EditParts { filter: true, ..Default::default() };
        let merged = filter.merge(with("saffron", 80.0), &brighter, &[], &[]);
        assert_eq!((merged.filter, merged.adjust.exposure), (brighter.filter.clone(), 0.0));
        assert_eq!(filter.merge(with("saffron", 80.0), &EditSettings::default(), &[], &[]).filter, None);
    }

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
    }

    #[test]
    fn quarter_turns_move_corners_like_the_picture_turns() {
        // หมุนตามเข็ม 90°: มุมซ้ายบนไปอยู่ขวาบน ภาพแนวนอนกลายเป็นแนวตั้ง
        let g = Geometry::new(400, 300, &settings(90, 0.0, None));
        assert_eq!(g.output_size(), (300, 400));
        assert!(close(g.forward(0.0, 0.0), (1.0, 0.0)));
        assert!(close(g.forward(1.0, 0.0), (1.0, 1.0)));
        let g = Geometry::new(400, 300, &settings(270, 0.0, None));
        assert!(close(g.forward(0.0, 0.0), (0.0, 1.0)));
        let g = Geometry::new(400, 300, &settings(180, 0.0, None));
        assert!(close(g.forward(0.25, 0.1), (0.75, 0.9)));
    }

    #[test]
    fn forward_and_inverse_undo_each_other_in_every_combination() {
        let crop = Some(Rect { x: 0.1, y: 0.2, w: 0.6, h: 0.5 });
        for rotate in [0, 90, 180, 270] {
            for straighten in [0.0, 7.5, -30.0] {
                let g = Geometry::new(640, 480, &settings(rotate, straighten, crop));
                for p in [(0.3, 0.4), (0.5, 0.5), (0.62, 0.71)] {
                    let back = g.inverse(g.forward(p.0, p.1).0, g.forward(p.0, p.1).1);
                    assert!(close(back, p), "rotate {rotate} straighten {straighten}: {p:?} → {back:?}");
                }
            }
        }
    }

    #[test]
    fn straightening_keeps_the_aspect_and_never_shows_empty_corners() {
        let g = Geometry::new(1000, 500, &settings(0, 10.0, None));
        let (w, h) = g.output_size();
        assert!((w as f64 / h as f64 - 2.0).abs() < 0.01, "สัดส่วนเดิม: {w}×{h}");
        assert!(w < 1000);
        // มุมของภาพที่แต่งต้องย้อนไปตกในภาพเดิมทั้งหมด
        for (a, b) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let (u, v) = g.inverse(a, b);
            assert!((-1e-9..=1.0 + 1e-9).contains(&u) && (-1e-9..=1.0 + 1e-9).contains(&v), "{a},{b} → {u},{v}");
        }
    }

    #[test]
    fn faces_follow_the_crop_and_disappear_when_cut_out() {
        let crop = Some(Rect { x: 0.5, y: 0.0, w: 0.5, h: 1.0 });
        let g = Geometry::new(1000, 500, &settings(0, 0.0, crop));
        let right = BBox { x: 0.6, y: 0.2, w: 0.1, h: 0.2 };
        let mapped = g.map_box(right).unwrap();
        assert!(close((mapped.x, mapped.y), (0.2, 0.2)) && (mapped.w - 0.2).abs() < 1e-9);
        assert_eq!(g.map_box(BBox { x: 0.1, y: 0.2, w: 0.1, h: 0.2 }), None, "ใบหน้าครึ่งซ้ายถูกตัดออก");
        // วาดกรอบบนภาพที่แต่ง แล้วเก็บกลับเป็นพิกัดบนภาพเดิม
        let back = g.unmap_box(mapped);
        assert!((back.x - right.x).abs() < 1e-9 && (back.w - right.w).abs() < 1e-9);
    }

    #[test]
    fn rendering_matches_the_geometry() {
        // ภาพ 40×20: ครึ่งซ้ายแดง ครึ่งขวาน้ำเงิน · หมุน 90° แล้วตัดครึ่งบน → เหลือสีแดงล้วน
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(40, 20, |x, _| {
            image::Rgb(if x < 20 { [255, 0, 0] } else { [0, 0, 255] })
        }));
        let s = settings(90, 0.0, Some(Rect { x: 0.0, y: 0.0, w: 1.0, h: 0.5 }));
        let out = render(img.clone(), &s).to_rgb8();
        assert_eq!(out.dimensions(), (20, 20));
        assert!(out.pixels().all(|p| p.0 == [255, 0, 0]));
        // ปรับเอียง: ขนาดตาม Geometry และกลางภาพยังเป็นจุดกลางเดิม
        let s = settings(0, 5.0, None);
        let out = render(img, &s).to_rgb8();
        assert_eq!(out.dimensions(), Geometry::new(40, 20, &s).output_size());
        assert_eq!(out.get_pixel(2, out.height() / 2).0, [255, 0, 0]);
        assert_eq!(out.get_pixel(out.width() - 3, out.height() / 2).0, [0, 0, 255]);
    }
}
