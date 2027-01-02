//! ภาพตัวอย่างสดของหน้าแต่งภาพตรงกับภาพที่บันทึก/ส่งออกทุกพิกเซล (DECISIONS ข้อ 29–30)
//!
//! ตัวอย่างสดใช้ฟังก์ชันชุดเดียวกับไฟล์ที่บันทึกแล้ว แต่ทางเดินต่างกัน: canvas เป็น RGBA ส่วนไฟล์เป็น RGB · ตัวอย่างสุ่มส่วนที่เห็นจาก
//! ภาพต้นทางตามขนาด canvas · รัศมีของ Texture/Clarity/Dehaze และเรขาคณิตของ Mask ส่งต่อคนละทาง — เทสต์นี้สุ่มค่าการแต่ง
//! (ทุกแถบ HSL เส้นโค้ง Levels Color Grading Vignette Texture/Clarity/Dehaze หมุนทีละ 90° Mask ใบหน้า และฟิลเตอร์) กับภาพเล็ก ๆ
//! (รวมดำล้วน ขาวล้วน ไล่โทน) [`CASES`] ชุดด้วย seed ตายตัว แล้วเทียบ [`puri_core::preview::render_image`] ที่ขนาดภาพเต็ม
//! กับ [`puri_core::edit::render_with`] ต้องเท่ากันทุกบิต (หมุนทีละ 90° พิกเซลตรงกันพอดี ไม่มีการสุ่มภาพใหม่)
//!
//! ดูชุดที่ไม่ตรง: `PURI_PARITY_ONLY=<ids>` · ลองมากขึ้น: `PURI_PARITY_N=20000`

use image::{DynamicImage, Rgb, RgbImage};
use puri_core::adjust::{Adjust, Denoise, Grading, Levels, Profile, Sharpen, Vignette, Wheel};
use puri_core::brush::Stroke;
use puri_core::edit::{EditSettings, Geometry, Rect};
use puri_core::face_shape::{frontal, Attached, FaceShape};
use puri_core::masks::{Area, Mask};
use puri_core::preview::{render_image, Request, SourceKind};
use puri_core::retouch::{Look, Retouch};

const CASES: u64 = 400;
const SEED: u64 = 20_261_121;

/// SplitMix64 — สุ่มแบบทำซ้ำได้ ไม่ต้องพึ่ง crate
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }

    fn int(&mut self, lo: u32, hi: u32) -> u32 {
        lo + (self.next() % u64::from(hi - lo + 1)) as u32
    }

    fn byte(&mut self) -> u8 {
        (self.next() >> 56) as u8
    }

    /// ค่าของแถบ: บ่อยครั้งเป็น 0 บางครั้งชนขอบ ที่เหลือสุ่ม · ปัดตามช่วงที่แถบเลื่อนได้ (บางครั้งเป็นทศนิยมแบบค่าจาก Lightroom)
    fn slider(&mut self, max: f64, step: f64) -> f64 {
        let r = self.unit();
        let v = if r < 0.4 {
            0.0
        } else if r < 0.5 {
            max
        } else if r < 0.6 {
            -max
        } else {
            self.range(-max, max)
        };
        if self.chance(0.85) {
            (v / step).round() * step
        } else {
            (v * 1000.0).round() / 1000.0
        }
    }
}

fn levels(rng: &mut Rng) -> Levels {
    let in_black = rng.int(0, 120) as f64;
    let in_white = rng.int(in_black as u32 + 2, 255) as f64;
    let out_black = rng.int(0, 120) as f64;
    let out_white = rng.int(out_black as u32 + 1, 255) as f64;
    // แกมมา 0.1–9.99 แบบลอการิทึม (ส่วนใหญ่อยู่แถว 0.5–2)
    let gamma = (10f64.powf(rng.range(-1.0, 0.999)) * 100.0).round() / 100.0;
    Levels { in_black, in_white, gamma: gamma.clamp(0.1, 9.99), out_black, out_white }
}

fn curve(rng: &mut Rng) -> Vec<[f64; 2]> {
    let n = rng.int(2, 6);
    let mut xs: Vec<f64> = (0..n).map(|_| rng.int(0, 255) as f64).collect();
    if rng.chance(0.5) {
        xs[0] = 0.0;
        xs[n as usize - 1] = 255.0;
    }
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    xs.into_iter().map(|x| [x, rng.int(0, 255) as f64]).collect()
}

fn wheel(rng: &mut Rng) -> Wheel {
    if !rng.chance(0.5) {
        return Wheel::default();
    }
    Wheel { hue: rng.int(0, 360) as f64, sat: rng.int(0, 100) as f64, lum: rng.slider(100.0, 1.0) }
}

/// ค่าแสงสีของทั้งภาพ — แต่ละกลุ่มถูกเปิดแบบสุ่ม
fn adjust(rng: &mut Rng) -> Adjust {
    let mut a = Adjust::default();
    if rng.chance(0.7) {
        a.exposure = rng.slider(3.0, 0.05);
        (a.contrast, a.highlights, a.shadows) =
            (rng.slider(100.0, 1.0), rng.slider(100.0, 1.0), rng.slider(100.0, 1.0));
        (a.whites, a.blacks) = (rng.slider(100.0, 1.0), rng.slider(100.0, 1.0));
    }
    if rng.chance(0.6) {
        (a.temperature, a.tint) = (rng.slider(100.0, 1.0), rng.slider(100.0, 1.0));
        (a.vibrance, a.saturation) = (rng.slider(100.0, 1.0), rng.slider(100.0, 1.0));
    }
    if rng.chance(0.35) {
        (a.texture, a.clarity, a.dehaze) = (rng.slider(100.0, 1.0), rng.slider(100.0, 1.0), rng.slider(100.0, 1.0));
    }
    if rng.chance(0.3) {
        for i in 0..8 {
            (a.hue[i], a.sat[i], a.lum[i]) = (rng.slider(100.0, 1.0), rng.slider(100.0, 1.0), rng.slider(100.0, 1.0));
        }
    }
    if rng.chance(0.2) {
        a.parametric = std::array::from_fn(|_| rng.slider(100.0, 1.0));
        if rng.chance(0.5) {
            let s0 = rng.int(5, 40) as f64;
            let s1 = rng.int(s0 as u32 + 1, 70) as f64;
            a.parametric_split = Some([s0, s1, rng.int(s1 as u32 + 1, 95) as f64]);
        }
    }
    if rng.chance(0.25) {
        a.curve = curve(rng);
    }
    for c in [&mut a.curve_red, &mut a.curve_green, &mut a.curve_blue] {
        if rng.chance(0.12) {
            *c = curve(rng);
        }
    }
    if rng.chance(0.2) {
        a.levels = levels(rng);
    }
    for l in [&mut a.levels_red, &mut a.levels_green, &mut a.levels_blue] {
        if rng.chance(0.1) {
            *l = levels(rng);
        }
    }
    if rng.chance(0.2) {
        a.grading = Grading {
            shadows: wheel(rng),
            midtones: wheel(rng),
            highlights: wheel(rng),
            global: wheel(rng),
            blending: rng.int(0, 100) as f64,
            balance: rng.slider(100.0, 1.0),
        };
    }
    if rng.chance(0.2) {
        a.vignette = Vignette {
            amount: rng.slider(100.0, 1.0),
            midpoint: rng.int(0, 100) as f64,
            feather: rng.int(0, 100) as f64,
            roundness: rng.slider(100.0, 1.0),
        };
    }
    if rng.chance(0.2) {
        a.sharpen = Sharpen {
            amount: rng.int(1, 150) as f64,
            radius: rng.int(5, 30) as f64 / 10.0,
            detail: rng.int(0, 100) as f64,
            masking: rng.int(0, 100) as f64,
        };
    }
    a
}

fn denoise(rng: &mut Rng) -> Denoise {
    Denoise {
        luminance: if rng.chance(0.7) { rng.int(1, 100) as f64 } else { 0.0 },
        detail: rng.int(0, 100) as f64,
        color: if rng.chance(0.7) { rng.int(1, 100) as f64 } else { 0.0 },
    }
}

/// ค่าของบริเวณที่ปรับเฉพาะส่วน: แถบที่แผงปรับเฉพาะส่วนมี (บางครั้งทุกอย่างแบบที่ AI/ค่าที่เก็บไว้ส่งมาได้)
fn mask_adjust(rng: &mut Rng) -> Adjust {
    if rng.chance(0.2) {
        return adjust(rng);
    }
    // ลำดับการสุ่มตามลำดับช่อง (ชุดที่ได้ต้องคงเดิม)
    Adjust {
        exposure: rng.slider(3.0, 0.05),
        contrast: rng.slider(100.0, 1.0),
        highlights: rng.slider(100.0, 1.0),
        shadows: rng.slider(100.0, 1.0),
        texture: rng.slider(100.0, 1.0),
        clarity: rng.slider(100.0, 1.0),
        dehaze: rng.slider(100.0, 1.0),
        temperature: rng.slider(100.0, 1.0),
        tint: rng.slider(100.0, 1.0),
        saturation: rng.slider(100.0, 1.0),
        ..Default::default()
    }
}

fn masks(rng: &mut Rng) -> Vec<Mask> {
    if !rng.chance(0.35) {
        return vec![];
    }
    (0..rng.int(1, 2))
        .map(|i| {
            let boxes = (0..rng.int(1, 3))
                .map(|_| [rng.range(-0.1, 0.9), rng.range(-0.1, 0.9), rng.range(0.03, 0.45), rng.range(0.03, 0.5)])
                .collect();
            // ตัวคน (DECISIONS ข้อ 40): ภาพน้ำหนักวงรีนุ่ม ๆ ขนาดไม่เท่าภาพ (แนบไว้แล้วเหมือนตอนแอปสร้างภาพ)
            let area = if rng.chance(0.3) {
                let (mw, mh) = (rng.int(7, 40), rng.int(7, 40));
                let (cx, cy, r) = (rng.range(0.2, 0.8), rng.range(0.2, 0.8), rng.range(0.15, 0.5));
                let map = image::GrayImage::from_fn(mw, mh, |x, y| {
                    let d = ((x as f64 / mw as f64 - cx).powi(2) + (y as f64 / mh as f64 - cy).powi(2)).sqrt() / r;
                    image::Luma([((1.2 - d).clamp(0.0, 1.0) * 255.0) as u8])
                });
                Area::Subject { map: Some(puri_core::subject::SubjectMap::new(map)) }
            } else {
                Area::Faces { boxes, skin: rng.chance(0.6) }
            };
            Mask {
                id: format!("m{i}"),
                area,
                adjust: mask_adjust(rng),
                amount: if rng.chance(0.6) { 100.0 } else { rng.int(0, 100) as f64 },
                invert: rng.chance(0.25),
                strokes: vec![],
            }
        })
        .collect()
}

/// รีทัชใบหน้า: ใบหน้าเดียวกับ Mask (ภาพมีสีผิวตรงนั้น) หรือกรอบสุ่ม · ระดับสำเร็จรูปหรือค่าสุ่ม
fn retouch(rng: &mut Rng, masks: &[Mask]) -> Option<Retouch> {
    if !rng.chance(0.4) {
        return None;
    }
    let mut faces: Vec<[f64; 4]> = masks
        .iter()
        .flat_map(|m| match &m.area {
            Area::Faces { boxes, .. } => boxes.clone(),
            Area::Subject { .. }
            | Area::People { .. }
            | Area::Sky { .. }
            | Area::Linear { .. }
            | Area::Radial { .. }
            | Area::Brush {} => vec![],
        })
        .collect();
    if faces.is_empty() || rng.chance(0.3) {
        faces = (0..rng.int(1, 2))
            .map(|_| [rng.range(-0.05, 0.7), rng.range(-0.05, 0.6), rng.range(0.15, 0.6), rng.range(0.2, 0.7)])
            .collect();
    }
    let amount = |rng: &mut Rng| match rng.int(0, 5) {
        0 | 1 => 0.0,
        2 => 25.0,
        3 => 50.0,
        4 => 80.0,
        _ => rng.int(1, 100) as f64,
    };
    let look = |rng: &mut Rng| Look {
        smooth: amount(rng),
        wrinkles: amount(rng),
        slim: amount(rng),
        thin: amount(rng),
        spots: amount(rng),
        even: amount(rng),
        shine: amount(rng),
        bright: amount(rng),
        under_eye: amount(rng),
        eyes: amount(rng),
        teeth: amount(rng),
        eye_size: amount(rng),
        nose_slim: amount(rng),
        chin_length: amount(rng) * if rng.chance(0.5) { 1.0 } else { -1.0 },
        mouth_size: amount(rng) * if rng.chance(0.5) { 1.0 } else { -1.0 },
        smile: amount(rng),
        lips: amount(rng),
        lip_color: if rng.chance(0.5) { rng.int(1, 0xFF_FFFF) } else { 0 },
        blush: amount(rng),
        blush_color: if rng.chance(0.5) { rng.int(1, 0xFF_FFFF) } else { 0 },
        eye_shadow: amount(rng),
        eye_shadow_color: if rng.chance(0.5) { rng.int(1, 0xFF_FFFF) } else { 0 },
        eye_liner: amount(rng),
        brows: amount(rng),
        contour: amount(rng),
    };
    // บางหน้าหาจุดไม่ได้ · บางคนตั้งค่าต่างจากคนอื่น
    let shapes = faces.iter().map(|b| rng.chance(0.7).then(|| FaceShape(frontal(*b)))).collect();
    let own = faces.iter().map(|_| rng.chance(0.3).then(|| look(rng))).collect();
    Some(Retouch { faces, look: look(rng), own, shapes: Attached(std::sync::Arc::new(shapes)), ..Default::default() })
}

/// ส่วนของคน (DECISIONS ข้อ 43): ภาพน้ำหนักสี่ช่องสุ่ม (แต่ละช่องเป็นวงรีนุ่ม ๆ คนละที่) ขนาดไม่เท่าภาพ + ส่วนที่เลือกสุ่ม (แนบไว้แล้ว)
fn people_mask(rng: &mut Rng, s: &mut EditSettings) {
    if !rng.chance(0.25) || s.masks.len() >= puri_core::masks::MAX_MASKS {
        return;
    }
    use puri_core::parts::Part;
    let (mw, mh) = (rng.int(8, 40), rng.int(8, 40));
    let centres: Vec<(f64, f64, f64)> =
        (0..4).map(|_| (rng.range(0.2, 0.8), rng.range(0.2, 0.8), rng.range(0.15, 0.45))).collect();
    let image = image::RgbaImage::from_fn(mw, mh, |x, y| {
        let (u, v) = ((x as f64 + 0.5) / mw as f64, (y as f64 + 0.5) / mh as f64);
        image::Rgba(std::array::from_fn(|c| {
            let (cx, cy, r) = centres[c];
            let d = ((u - cx).powi(2) + (v - cy).powi(2)).sqrt() / r;
            ((1.2 - d).clamp(0.0, 1.0) * 255.0) as u8
        }))
    });
    let all = [Part::Hair, Part::FaceSkin, Part::BodySkin, Part::Clothes];
    let mut parts: Vec<Part> = all.iter().copied().filter(|_| rng.chance(0.5)).collect();
    if parts.is_empty() {
        parts.push(all[rng.int(0, 3) as usize]);
    }
    s.masks.push(Mask {
        id: "people".into(),
        area: Area::People { parts, map: Some(puri_core::parts::PartsMap::new(image)) },
        adjust: mask_adjust(rng),
        amount: if rng.chance(0.6) { 100.0 } else { rng.int(0, 100) as f64 },
        invert: rng.chance(0.25),
        strokes: vec![],
    });
}

/// ท้องฟ้า (DECISIONS ข้อ 44): ภาพน้ำหนักสุ่ม (ไล่จากบนลงล่างพร้อมขอบหยัก) ขนาดไม่เท่าภาพ (แนบไว้แล้ว)
fn sky_mask(rng: &mut Rng, s: &mut EditSettings) {
    if !rng.chance(0.25) || s.masks.len() >= puri_core::masks::MAX_MASKS {
        return;
    }
    let (mw, mh) = (rng.int(8, 40), rng.int(8, 40));
    let (line, wave) = (rng.range(0.2, 0.8), rng.range(0.0, 0.15));
    let image = image::GrayImage::from_fn(mw, mh, |x, y| {
        let (u, v) = ((x as f64 + 0.5) / mw as f64, (y as f64 + 0.5) / mh as f64);
        let edge = line + wave * (u * 17.0).sin();
        image::Luma([(((edge - v) * 6.0 + 0.5).clamp(0.0, 1.0) * 255.0) as u8])
    });
    s.masks.push(Mask {
        id: "sky".into(),
        area: Area::Sky { map: Some(puri_core::sky::SkyMap::new(image)) },
        adjust: mask_adjust(rng),
        amount: if rng.chance(0.6) { 100.0 } else { rng.int(0, 100) as f64 },
        invert: rng.chance(0.25),
        strokes: vec![],
    });
}

/// ไล่ระดับ / วงกลม (DECISIONS ข้อ 45): ตำแหน่ง ขนาด มุม ขอบนุ่มสุ่ม (บางทีเลยขอบภาพ)
fn gradient_mask(rng: &mut Rng, s: &mut EditSettings) {
    if !rng.chance(0.3) || s.masks.len() >= puri_core::masks::MAX_MASKS {
        return;
    }
    let area = if rng.chance(0.5) {
        let full = [rng.range(-0.2, 1.2), rng.range(-0.2, 1.2)];
        let zero = [full[0] + rng.range(-0.8, 0.8), full[1] + rng.range(-0.8, 0.8)];
        Area::Linear { full, zero }
    } else {
        Area::Radial {
            center: [rng.range(-0.1, 1.1), rng.range(-0.1, 1.1)],
            radius: [rng.range(0.05, 0.7), rng.range(0.05, 0.7)],
            angle: rng.range(-180.0, 180.0),
            feather: if rng.chance(0.2) { 0.0 } else { rng.range(0.0, 100.0) },
        }
    };
    s.masks.push(Mask {
        id: "gradient".into(),
        area,
        adjust: mask_adjust(rng),
        amount: if rng.chance(0.6) { 100.0 } else { rng.int(0, 100) as f64 },
        invert: rng.chance(0.25),
        strokes: vec![],
    });
}

/// แปรง (DECISIONS ข้อ 46): Mask แปรงล้วน หรือเส้นระบายเพิ่ม/ลบบน Mask ที่มีอยู่ · ตำแหน่ง ขนาด ขอบนุ่ม ความเข้มสุ่ม (บางทีเลยขอบภาพ)
fn brush_mask(rng: &mut Rng, s: &mut EditSettings) {
    if !rng.chance(0.3) {
        return;
    }
    let strokes: Vec<Stroke> = (0..rng.int(1, 4))
        .map(|_| {
            let mut p = [rng.range(-0.1, 1.1), rng.range(-0.1, 1.1)];
            let points = (0..rng.int(1, 12))
                .map(|_| {
                    p = [p[0] + rng.range(-0.15, 0.15), p[1] + rng.range(-0.15, 0.15)];
                    p
                })
                .collect();
            Stroke {
                erase: rng.chance(0.3),
                radius: rng.range(0.01, 0.2),
                feather: if rng.chance(0.2) { 0.0 } else { rng.range(0.0, 100.0) },
                flow: if rng.chance(0.5) { 100.0 } else { rng.range(1.0, 100.0) },
                points,
            }
        })
        .collect();
    if !s.masks.is_empty() && rng.chance(0.5) {
        let i = rng.int(0, s.masks.len() as u32 - 1) as usize;
        s.masks[i].strokes = strokes;
        return;
    }
    if s.masks.len() >= puri_core::masks::MAX_MASKS {
        return;
    }
    s.masks.push(Mask {
        id: "brush".into(),
        area: Area::Brush {},
        adjust: mask_adjust(rng),
        amount: if rng.chance(0.6) { 100.0 } else { rng.int(0, 100) as f64 },
        invert: rng.chance(0.25),
        strokes,
    });
}

/// ลบคน/สิ่งของ (DECISIONS ข้อ 42): ภาพที่เติมสุ่มสี + ขอบนุ่ม ครอบส่วนสุ่มของภาพ (แนบไว้แล้ว)
fn removals(rng: &mut Rng, s: &mut EditSettings) {
    if !rng.chance(0.3) {
        return;
    }
    s.removals = (0..rng.int(1, 2))
        .map(|i| {
            let (pw, ph) = (rng.int(6, 30), rng.int(6, 30));
            let (cr, cg) = (rng.int(0, 255) as u8, rng.int(0, 255) as u8);
            let image = image::RgbaImage::from_fn(pw, ph, |x, y| {
                let (u, v) = ((x as f64 + 0.5) / pw as f64 - 0.5, (y as f64 + 0.5) / ph as f64 - 0.5);
                let a = ((0.5 - (u * u + v * v).sqrt()) * 4.0).clamp(0.0, 1.0);
                image::Rgba([cr, cg.wrapping_add((x * 9) as u8), (y * 13 % 256) as u8, (a * 255.0) as u8])
            });
            let region = [rng.range(-0.06, 0.7), rng.range(-0.06, 0.7), rng.range(0.1, 0.5), rng.range(0.1, 0.5)];
            puri_core::remove::Removal {
                id: format!("r{i}"),
                rect: [region[0] + 0.02, region[1] + 0.02, region[2] * 0.6, region[3] * 0.6],
                anchor: None,
                brush: vec![],
                patch: puri_core::remove::Attached(Some(puri_core::remove::Patch::new(region, image))),
            }
        })
        .collect();
}

/// ตัวผอม (DECISIONS ข้อ 41): ภาพน้ำหนักเป็นคนหนึ่งคน (หัวกลม + ลำตัว) ขนาดไม่เท่าภาพ + ฉากหลังที่เติมแบบสุ่ม (แนบไว้แล้ว)
fn body(rng: &mut Rng, s: &mut EditSettings) {
    if !rng.chance(0.3) {
        return;
    }
    let (mw, mh) = (rng.int(20, 60), rng.int(20, 60));
    let (cx, half, top) = (rng.range(0.3, 0.7), rng.range(0.08, 0.25), rng.range(0.05, 0.3));
    let map = image::GrayImage::from_fn(mw, mh, |x, y| {
        let (u, v) = ((x as f64 + 0.5) / mw as f64, (y as f64 + 0.5) / mh as f64);
        let head = ((u - cx).powi(2) + (v - top - 0.08).powi(2)).sqrt() < 0.08;
        let torso = (u - cx).abs() < half && v > top + 0.15;
        image::Luma([if head || torso {
            255
        } else if (u - cx).abs() < half + 0.03 && v > top + 0.15 {
            90
        } else {
            0
        }])
    });
    let fill = image::RgbaImage::from_fn(mw, mh, |x, y| {
        let on = map.get_pixel(x, y)[0] > 8;
        image::Rgba([(x * 7 % 256) as u8, (y * 11 % 256) as u8, 120, if on { 255 } else { 0 }])
    });
    let faces = s.retouch.as_ref().map(|r| r.faces.clone()).unwrap_or_default();
    let plan = puri_core::body::BodyPlan::new(
        puri_core::subject::SubjectMap::new(map),
        puri_core::body::Fill::new(fill),
        &faces,
    );
    let r = s.retouch.get_or_insert_with(Default::default);
    r.body = if rng.chance(0.5) { 80.0 } else { rng.int(1, 100) as f64 };
    r.plan = puri_core::body::Attached(Some(plan));
}

/// หมุนทีละ 90° (ตัด/ปรับเอียงต้องสุ่มภาพใหม่ — ตัวอย่างกับไฟล์จึงต่างกันตามวิธีย่อภาพ ไม่ใช่สูตร)
fn geometry(rng: &mut Rng, s: &mut EditSettings) {
    if rng.chance(0.4) {
        s.rotate = [0, 90, 180, 270][rng.int(0, 3) as usize];
    }
}

/// ภาพต้นทาง — ฉากต่าง ๆ รวมกรณีขอบ · ฉากสุดท้ายมี "ใบหน้า" สีผิวตรงกรอบของ Mask
fn picture(rng: &mut Rng, w: u32, h: u32, faces: &[(f64, f64, f64, f64)]) -> RgbImage {
    let base = [rng.byte(), rng.byte(), rng.byte()];
    let kind = rng.int(0, 7);
    let mut img = match kind {
        0 => RgbImage::from_pixel(w, h, Rgb([0, 0, 0])),
        1 => RgbImage::from_pixel(w, h, Rgb([255, 255, 255])),
        2 => RgbImage::from_fn(w, h, |x, _| {
            let v = (x * 255 / (w - 1)) as u8;
            Rgb([v, v, v])
        }),
        3 => RgbImage::from_fn(w, h, |x, y| {
            let (r, g) = ((x * 255 / (w - 1)) as u8, (y * 255 / (h - 1)) as u8);
            Rgb([r, g, 255 - r / 2 - g / 2])
        }),
        4 => RgbImage::from_pixel(w, h, Rgb(base)),
        5 => {
            let mut img = RgbImage::new(w, h);
            for p in img.pixels_mut() {
                *p = Rgb([rng.byte(), rng.byte(), rng.byte()]);
            }
            img
        }
        6 => {
            // พื้นผิวละเอียดบนสีพื้น (แบบผิว/ผ้า) — ให้ Texture/Clarity มีรายละเอียดให้ทำงาน
            let mut img = RgbImage::new(w, h);
            for (x, y, p) in img.enumerate_pixels_mut() {
                let wave = ((x as f64 * 0.7).sin() * 18.0 + (y as f64 * 0.45).cos() * 12.0) as i32;
                let n = (rng.next() % 17) as i32 - 8;
                *p = Rgb(base.map(|c| (c as i32 + wave + n).clamp(0, 255) as u8));
            }
            img
        }
        _ => RgbImage::from_fn(w, h, |x, y| {
            if x < w / 4 && y > h / 2 {
                Rgb([235, 140, 20])
            } else {
                Rgb([120 + (x % 7) as u8, 118, 116 + (y % 5) as u8])
            }
        }),
    };
    if kind == 7 || rng.chance(0.3) {
        for &(cx, cy, rx, ry) in faces {
            let tone = [rng.int(150, 235) as u8, rng.int(100, 175) as u8, rng.int(80, 150) as u8];
            for (x, y, p) in img.enumerate_pixels_mut() {
                let (dx, dy) = ((x as f64 + 0.5 - cx) / rx.max(1.0), (y as f64 + 0.5 - cy) / ry.max(1.0));
                if dx * dx + dy * dy <= 1.0 {
                    *p = Rgb(tone);
                }
            }
        }
    }
    img
}

/// ชื่อสั้น ๆ ของสิ่งที่เปิดในชุดนี้ (ให้รายงานชุดที่ไม่ตรงอ่านง่าย)
fn features(s: &EditSettings, profile: Profile) -> Vec<&'static str> {
    let a = &s.adjust;
    let mut f = vec![];
    if profile == Profile::Raw {
        f.push("raw");
    }
    let on = |v: &[f64]| v.iter().any(|x| *x != 0.0);
    if on(&[a.exposure, a.contrast, a.highlights, a.shadows, a.whites, a.blacks]) {
        f.push("light");
    }
    if on(&[a.temperature, a.tint]) {
        f.push("wb");
    }
    if on(&[a.vibrance, a.saturation]) {
        f.push("sat");
    }
    if on(&[a.texture, a.clarity, a.dehaze]) {
        f.push("local");
    }
    if on(&a.hue) || on(&a.sat) || on(&a.lum) {
        f.push("hsl");
    }
    if on(&a.parametric) {
        f.push("parametric");
    }
    if [&a.curve, &a.curve_red, &a.curve_green, &a.curve_blue].iter().any(|c| !c.is_empty()) {
        f.push("curves");
    }
    if [a.levels, a.levels_red, a.levels_green, a.levels_blue].iter().any(|l| !l.is_identity()) {
        f.push("levels");
    }
    if a.grading.is_active() {
        f.push("grading");
    }
    if a.vignette.amount != 0.0 {
        f.push("vignette");
    }
    if a.sharpen.is_active() {
        f.push("sharpen");
    }
    if a.denoise.is_active() {
        f.push("denoise");
    }
    if s.rotate != 0 || s.straighten != 0.0 || s.crop.is_some() {
        f.push("geometry");
    }
    if s.masks.iter().any(Mask::is_active) {
        f.push("masks");
    }
    if s.masks.iter().any(|m| m.is_active() && !m.strokes.is_empty()) {
        f.push("brush");
    }
    if s.retouch.as_ref().is_some_and(|r| r.body > 0.0) {
        f.push("body");
    }
    if !s.removals.is_empty() {
        f.push("remove");
    }
    if s.retouch.as_ref().is_some_and(Retouch::is_active) {
        f.push("retouch");
    }
    if s.has_filter() {
        f.push("filter");
    }
    f
}

#[test]
fn live_preview_matches_the_saved_image_pixel_for_pixel() {
    let n = std::env::var("PURI_PARITY_N").ok().and_then(|v| v.parse().ok()).unwrap_or(CASES);
    let only: Option<Vec<u64>> =
        std::env::var("PURI_PARITY_ONLY").ok().map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect());
    let mut failures = vec![];
    for id in only.unwrap_or_else(|| (0..n).collect()) {
        let mut rng = Rng(SEED.wrapping_mul(1_000_003).wrapping_add(id));
        let mut s = EditSettings { adjust: adjust(&mut rng), ..Default::default() };
        geometry(&mut rng, &mut s);
        s.masks = masks(&mut rng);
        // รีทัชใช้ลำดับสุ่มของตัวเอง (ชุดเดิมของค่าอื่นไม่เปลี่ยน)
        let mut rr = Rng(SEED ^ 0xA5A5_5A5A_u64.wrapping_add(id.wrapping_mul(7919)));
        s.retouch = retouch(&mut rr, &s.masks);
        let mut rb = Rng(SEED ^ 0x5EED_B0D1_u64.wrapping_add(id.wrapping_mul(104_729)));
        body(&mut rb, &mut s);
        let mut rm = Rng(SEED ^ 0x0DE1_E7E5_u64.wrapping_add(id.wrapping_mul(15_485_863)));
        removals(&mut rm, &mut s);
        let mut rp = Rng(SEED ^ 0x9A27_5EED_u64.wrapping_add(id.wrapping_mul(32_452_843)));
        people_mask(&mut rp, &mut s);
        let mut rs = Rng(SEED ^ 0x5C1E_5C1E_u64.wrapping_add(id.wrapping_mul(49_979_687)));
        sky_mask(&mut rs, &mut s);
        let mut rg = Rng(SEED ^ 0x6EAD_1E27_u64.wrapping_add(id.wrapping_mul(86_028_121)));
        gradient_mask(&mut rg, &mut s);
        let mut rbr = Rng(SEED ^ 0xB2D5_4A1E_u64.wrapping_add(id.wrapping_mul(122_949_829)));
        brush_mask(&mut rbr, &mut s);
        let mut rd = Rng(SEED ^ 0xDE01_5E00_u64.wrapping_add(id.wrapping_mul(160_481_183)));
        if rd.chance(0.2) {
            s.adjust.denoise = denoise(&mut rd);
        }
        let mut rf = Rng(SEED ^ 0xF117_E400_u64.wrapping_add(id.wrapping_mul(179_424_673)));
        if rf.chance(0.35) {
            let ids: Vec<&str> = puri_core::filters::ids().collect();
            let id = ids[rf.int(0, ids.len() as u32 - 1) as usize].to_string();
            let amount = if rf.chance(0.5) { 80.0 } else { rf.int(1, 100) as f64 };
            s.filter = Some(puri_core::filters::Filter { id, amount });
        }
        let profile = if rng.chance(0.2) { Profile::Raw } else { Profile::Display };
        let (w, h) = (rng.int(16, 64), rng.int(16, 48));
        // ใบหน้าบนภาพต้นทาง (พิกเซล) ตรงกับกรอบของ Mask
        let faces: Vec<(f64, f64, f64, f64)> = s
            .masks
            .iter()
            .flat_map(|m| match &m.area {
                Area::Faces { boxes, .. } => boxes.clone(),
                Area::Subject { .. }
                | Area::People { .. }
                | Area::Sky { .. }
                | Area::Linear { .. }
                | Area::Radial { .. }
                | Area::Brush {} => vec![],
            })
            .map(|b| {
                (
                    (b[0] + b[2] / 2.0) * w as f64,
                    (b[1] + b[3] * 0.56) * h as f64,
                    b[2] * 0.45 * w as f64,
                    b[3] * 0.5 * h as f64,
                )
            })
            .collect();
        let input = picture(&mut rng, w, h, &faces);
        s.validate().unwrap_or_else(|e| panic!("ชุด {id} สร้างค่าที่แอปไม่รับ: {e}"));
        let saved = puri_core::edit::render_with(DynamicImage::ImageRgb8(input.clone()), &s, profile).into_rgb8();
        let (ow, oh) = saved.dimensions();
        assert_eq!((ow, oh), Geometry::new(w, h, &s).output_size());
        let req = Request {
            photo_id: String::new(),
            source: SourceKind::Original,
            settings: s.clone(),
            width: ow,
            height: oh,
            view: Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 },
            whole: true,
            adjust: true,
            show: None,
            looks: vec![],
        };
        let shown = render_image(&input, profile, &req);
        let mut over = 0;
        let mut first = None;
        for (i, (p, q)) in shown.as_chunks::<4>().0.iter().zip(saved.pixels()).enumerate() {
            if p[..3] != q.0 || p[3] != 255 {
                over += 1;
                first.get_or_insert((i as u32 % ow, i as u32 / ow, [p[0], p[1], p[2]], q.0));
            }
        }
        if over > 0 {
            failures.push(format!(
                "ชุด {id} ({ow}×{oh} {}): ต่าง {over} พิกเซล เช่น {first:?}",
                features(&s, profile).join(" ")
            ));
        }
    }
    assert!(failures.is_empty(), "ตัวอย่างสดต่างจากภาพที่บันทึก {} ชุด:\n{}", failures.len(), failures.join("\n"));
}

/// นอยส์ราวแจกแจงปกติ ส่วนเบี่ยงเบน 1
fn gauss(rng: &mut Rng) -> f64 {
    (0..12).map(|_| rng.unit()).sum::<f64>() - 6.0
}

/// ลดนอยส์ดูพิกเซลรอบข้างไกลถึง 32 พิกเซลของภาพเต็ม — ภาพเล็กของเทสต์ข้างบนเล็กเกินกว่าชั้นใดจะทำงาน
/// เทสต์นี้ใช้ภาพใหญ่พอมีนอยส์จริง: ตัวอย่างสดต้องเท่ากับภาพที่บันทึกทุกบิต ทั้งภาพทั่วไปและภาพ 8 บิตของ RAW รวมเมื่อหมุน
#[test]
fn noise_reduction_in_the_live_preview_matches_the_saved_image() {
    for id in 0..8u64 {
        let mut rng = Rng(SEED ^ 0xDE01_5E01_u64.wrapping_add(id.wrapping_mul(2_147_483_647)));
        let (w, h) = (rng.int(480, 720), rng.int(320, 480));
        let input = RgbImage::from_fn(w, h, |x, y| {
            let base = [0.25 + 0.5 * x as f64 / w as f64, 0.5, 0.75 - 0.5 * y as f64 / h as f64];
            let shared = gauss(&mut rng) * 0.02;
            Rgb(base.map(|v| ((v + shared + gauss(&mut rng) * 0.03).clamp(0.0, 1.0) * 255.0).round() as u8))
        });
        let mut s = EditSettings::default();
        s.adjust.denoise = Denoise { luminance: 20.0 + 10.0 * id as f64, detail: 50.0, color: 25.0 };
        s.adjust.exposure = 0.3;
        // หมุนทีละ 90° เท่านั้น (ตัด/ปรับเอียงต้องสุ่มภาพใหม่ — ดู `geometry`)
        if id % 2 == 1 {
            s.rotate = 90;
        }
        if id % 4 >= 2 {
            s.adjust.sharpen = Sharpen { amount: 60.0, radius: 1.0, detail: 25.0, masking: 0.0 };
            s.adjust.clarity = 20.0;
        }
        let profile = if id >= 4 { Profile::Raw } else { Profile::Display };
        s.validate().unwrap();
        let saved = puri_core::edit::render_with(DynamicImage::ImageRgb8(input.clone()), &s, profile).into_rgb8();
        let plain = puri_core::edit::render_with(
            DynamicImage::ImageRgb8(input.clone()),
            &EditSettings { adjust: Adjust { denoise: Denoise::default(), ..s.adjust.clone() }, ..s.clone() },
            profile,
        )
        .into_rgb8();
        assert!(saved != plain, "ชุด {id}: ลดนอยส์ไม่มีผลกับภาพที่บันทึก");
        let (ow, oh) = saved.dimensions();
        let req = Request {
            photo_id: String::new(),
            source: SourceKind::Original,
            settings: s.clone(),
            width: ow,
            height: oh,
            view: Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 },
            whole: true,
            adjust: true,
            show: None,
            looks: vec![],
        };
        let shown = render_image(&input, profile, &req);
        let over = shown.as_chunks::<4>().0.iter().zip(saved.pixels()).filter(|(p, q)| p[..3] != q.0).count();
        assert_eq!(over, 0, "ชุด {id} ({ow}×{oh} {profile:?}): ตัวอย่างสดต่างจากภาพที่บันทึก {over} พิกเซล");
    }
}

/// รูป RAW: ไฟล์ที่ส่งออกลดนอยส์บนแสงเชิงเส้น (ทศนิยม) ส่วนตัวอย่างสดลดนอยส์บนภาพ 8 บิตของโทนตั้งต้น — สองทางต้องให้ภาพ
/// ใกล้กันเกือบเท่าตอนไม่ลดนอยส์: เฉลี่ยต่างเพิ่มไม่เกิน 0.1 ระดับ · พิกเซลส่วนน้อย (นอยส์ที่อยู่ใกล้เกณฑ์พอดี ซึ่งการปัดเป็น
/// 8 บิตของภาพต้นทางพาไปคนละฝั่ง) ต่างได้อีก 2 ระดับ
#[test]
fn raw_noise_reduction_in_the_live_preview_stays_close_to_the_file() {
    let (w, h) = (360u32, 240u32);
    let mut rng = Rng(SEED ^ 0xDE01_5E02);
    // ฉากในแสงเชิงเส้น: ไล่จากเงาถึงสว่างกลาง ๆ (ต่ำกว่าครึ่งของขาว) มีนอยส์ที่โตตามแสงแบบเซนเซอร์จริง
    let scene = image::Rgb32FImage::from_fn(w, h, |x, y| {
        let light = 0.02 + 0.36 * x as f64 / w as f64;
        let tint = [1.0, 0.9, 0.8 + 0.2 * y as f64 / h as f64];
        let shared = gauss(&mut rng);
        Rgb(tint.map(|t| {
            let v = light * t;
            (v + (shared * 0.6 + gauss(&mut rng) * 0.8) * 0.03 * v.sqrt()).max(0.0) as f32
        }))
    });
    let base = puri_core::adjust::apply_linear(&scene, &Adjust::default());
    // ด้านยาว 6000: ชั้นทำงานครบทุกขนาด (1–16 พิกเซล)
    let long = 6000.0;
    let differences = |a: &Adjust| {
        let file = puri_core::adjust::apply_linear_in_frame(&scene, a, long);
        let shown =
            puri_core::adjust::apply_profile_in_frame(DynamicImage::ImageRgb8(base.clone()), a, Profile::Raw, long)
                .into_rgb8();
        let mut d: Vec<u8> = file.iter().zip(shown.iter()).map(|(a, b)| a.abs_diff(*b)).collect();
        d.sort_unstable();
        let mean = d.iter().map(|v| *v as f64).sum::<f64>() / d.len() as f64;
        (mean, d[d.len() * 999 / 1000], file)
    };
    let look = Adjust { exposure: 0.4, contrast: 20.0, shadows: 30.0, saturation: 15.0, ..Default::default() };
    let (plain_mean, plain_high, plain) = differences(&look);
    for denoise in [
        Denoise { luminance: 0.0, detail: 50.0, color: 25.0 },
        Denoise { luminance: 50.0, detail: 50.0, color: 25.0 },
        Denoise { luminance: 100.0, detail: 0.0, color: 100.0 },
    ] {
        let (mean, high, file) = differences(&Adjust { denoise, ..look.clone() });
        println!("{denoise:?}: ต่างเฉลี่ย {mean:.3} ระดับ ที่ 99.9% {high} (ไม่ลดนอยส์ {plain_mean:.3} / {plain_high})");
        assert!(file != plain, "{denoise:?}: ไม่มีผลกับไฟล์");
        assert!(mean <= plain_mean + 0.1, "{denoise:?}: ต่างเฉลี่ย {mean:.3} ระดับ (ไม่ลดนอยส์ {plain_mean:.3})");
        assert!(high <= plain_high + 2, "{denoise:?}: ต่างที่ 99.9% {high} ระดับ (ไม่ลดนอยส์ {plain_high})");
    }
}
