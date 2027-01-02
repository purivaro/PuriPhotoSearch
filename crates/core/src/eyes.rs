//! ตาลืมหรือหลับของแต่ละใบหน้า (AI ช่วยคัดภาพ — DECISIONS ข้อ 37)
//!
//! ตัวหาจุดบนใบหน้า (InsightFace `2d106det` 106 จุด · 5 MB ดาวน์โหลดแยก) → ความสูง ÷ ความกว้างของช่องตา ใช้ตาข้างที่เปิดกว้างกว่า
//! (หน้าหันข้าง ตาอีกข้างถูกบัง) · **ค่าเดียวโดด ๆ บอกไม่ได้ว่าตาหลับ** — คนตาเล็ก คนนั่งสมาธิ คนก้มมอง ได้ค่าต่ำทุกใบ
//! จึงใช้เทียบกับคนเดิมในใบอื่นของช่วงเดียวกันเท่านั้น ([`shut`])

use crate::error::Result;
use crate::subject::SubjectModel;
use image::RgbImage;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

/// รุ่นของสูตรและโมเดล — เปลี่ยนเมื่อไรเพิ่มเลข รูปที่ดูตาด้วยรุ่นเก่าจะถูกดูใหม่
pub const VERSION: i64 = 1;
/// ใบหน้าที่แคบกว่านี้ (พิกเซลบนภาพที่วัด) ดูตาไม่น่าเชื่อ
const MIN_PX: f64 = 45.0;
/// ตาที่เปิดไม่ถึงเท่านี้ นับว่าหลับหรือหลุบ
const SHUT: f32 = 0.16;
/// และต้องแคบกว่าที่คนเดิมเปิดได้ในใบอื่นของช่วงเท่านี้ (สัดส่วน)
const SHUT_RATIO: f32 = 0.6;

/// ตาที่แคบกว่าอีกข้างเท่านี้ = ถูกบัง
const HIDDEN: f32 = 0.5;

/// ตัวหาจุดบนใบหน้า
pub trait EyeReader: Send + Sync {
    /// จุด 106 จุดบนใบหน้าในกรอบ `face` = [x, y, w, h] พิกเซลบน `image` (หน่วยของจุดเป็นอะไรก็ได้ ใช้แต่สัดส่วน)
    fn landmarks(&self, image: &RgbImage, face: [f64; 4]) -> Result<Vec<[f32; 2]>>;
}

/// จุดที่โมเดลคืน (−1..1 บนสี่เหลี่ยมจัตุรัสที่กว้าง [`CROP`] เท่าของกรอบ) → พิกเซลบนภาพที่ส่งเข้า
pub fn on_image([x, y, w, h]: [f64; 4], points: &[[f32; 2]]) -> Vec<[f64; 2]> {
    let half = w.max(h) * CROP / 2.0;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    points.iter().map(|p| [cx + f64::from(p[0]) * half, cy + f64::from(p[1]) * half]).collect()
}

/// ภาพที่ส่งให้โมเดลกว้างกว่ากรอบใบหน้าเท่านี้ (ค่าเดียวกับ insightface)
pub const CROP: f64 = 1.5;

pub type EyesFactory = Arc<dyn Fn(&Path) -> Result<Arc<dyn EyeReader>> + Send + Sync>;

pub struct EyesProvider {
    pub model: SubjectModel,
    pub factory: EyesFactory,
}

/// ตาของใบหน้าหนึ่งใบ (เก็บใน `photo_quality.eyes`) — กรอบเป็นสัดส่วนบนภาพ
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Eyes {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// ความสูง ÷ ความกว้างของตาแต่ละข้าง (0 = ตาข้างนั้นถูกบังเพราะหันหน้า)
    pub l: f32,
    pub r: f32,
}

impl Eyes {
    pub fn open(&self) -> f32 {
        self.l.max(self.r)
    }
}

/// จุดรอบตาแต่ละข้างใน 106 จุด: (ช่วงของจุด, มุมตาสองมุม)
const LEFT: (std::ops::Range<usize>, usize, usize) = (33..43, 35, 39);
const RIGHT: (std::ops::Range<usize>, usize, usize) = (87..97, 89, 93);

/// (ความสูงของตาตั้งฉากกับแนวมุมตา ÷ ความกว้าง, ความกว้าง)
fn opening(p: &[[f32; 2]], (points, a, b): (std::ops::Range<usize>, usize, usize)) -> (f32, f32) {
    let axis = [p[b][0] - p[a][0], p[b][1] - p[a][1]];
    let width = axis[0].hypot(axis[1]).max(1e-6);
    let normal = [-axis[1] / width, axis[0] / width];
    let (mut low, mut high) = (f32::MAX, f32::MIN);
    for q in &p[points] {
        let d = q[0] * normal[0] + q[1] * normal[1];
        (low, high) = (low.min(d), high.max(d));
    }
    ((high - low) / width, width)
}

/// ดูตาของทุกใบหน้าที่ใหญ่พอ · `faces` = กรอบ [x, y, w, h] เป็นสัดส่วนบนภาพนี้
pub fn read(img: &RgbImage, faces: &[[f64; 4]], reader: &dyn EyeReader) -> Result<Vec<Eyes>> {
    let (w, h) = (f64::from(img.width()), f64::from(img.height()));
    let mut out = Vec::new();
    for b in faces.iter().filter(|b| b[2] * w >= MIN_PX) {
        let p = reader.landmarks(img, [b[0] * w, b[1] * h, b[2] * w, b[3] * h])?;
        if p.len() < RIGHT.0.end {
            continue;
        }
        // หน้าหันข้าง: ตาข้างที่ถูกบังแคบจนค่าสัดส่วนเชื่อไม่ได้
        let ((l, lw), (r, rw)) = (opening(&p, LEFT), opening(&p, RIGHT));
        out.push(Eyes {
            x: b[0] as f32,
            y: b[1] as f32,
            w: b[2] as f32,
            h: b[3] as f32,
            l: if lw < rw * HIDDEN { 0.0 } else { l },
            r: if rw < lw * HIDDEN { 0.0 } else { r },
        });
    }
    Ok(out)
}

/// คนเดิมในอีกใบของช่วงที่ถ่ายต่อเนื่อง: หน้าที่ใกล้ตำแหน่งเดิมที่สุด ห่างไม่เกินหนึ่งหน้า และขนาดใกล้กัน
fn same_person<'a>(face: &Eyes, others: &'a [Eyes]) -> Option<&'a Eyes> {
    let distance = |o: &Eyes| {
        let dx = (o.x + o.w / 2.0) - (face.x + face.w / 2.0);
        let dy = (o.y + o.h / 2.0) - (face.y + face.h / 2.0);
        (dx / face.w).hypot(dy / face.h)
    };
    others
        .iter()
        .filter(|o| (0.6..1.7).contains(&(o.w / face.w)) && distance(o) < 1.0)
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
}

/// สัดส่วนของคนที่ตาหลับในแต่ละใบของช่วงเดียวกัน (0–1 หน้าใหญ่มีน้ำหนักมากกว่า) — นับเฉพาะคนที่ใบอื่นของช่วงลืมตา
pub fn shut(frames: &[&[Eyes]]) -> Vec<f32> {
    frames
        .iter()
        .enumerate()
        .map(|(k, faces)| {
            let (mut closed, mut all) = (0f32, 0f32);
            for f in *faces {
                all += f.w;
                let widest = frames
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != k)
                    .filter_map(|(_, o)| same_person(f, o))
                    .map(Eyes::open)
                    .fold(0f32, f32::max);
                if f.open() < SHUT && widest >= SHUT && f.open() < widest * SHUT_RATIO {
                    closed += f.w;
                }
            }
            if all > 0.0 {
                closed / all
            } else {
                0.0
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Points(f32);

    impl EyeReader for Points {
        /// ตาสองข้างเอียง 30° กว้าง 20 สูง 20 × ค่าที่กำหนด · ตาขวากว้างแค่ 4 (ถูกบัง) แต่สัดส่วนสูง
        fn landmarks(&self, _: &RgbImage, _: [f64; 4]) -> Result<Vec<[f32; 2]>> {
            let (s, c) = 30f32.to_radians().sin_cos();
            let mut p = vec![[0.0; 2]; 106];
            for ((points, a, b), width, open) in [(LEFT, 20.0, self.0), (RIGHT, 4.0, 2.0)] {
                for (n, i) in points.enumerate() {
                    let (x, y) = match i {
                        _ if i == a => (0.0, 0.0),
                        _ if i == b => (width, 0.0),
                        _ => (width / 2.0, if n % 2 == 0 { 0.5 } else { -0.5 } * width * open),
                    };
                    p[i] = [x * c - y * s + 50.0, x * s + y * c + 50.0];
                }
            }
            Ok(p)
        }
    }

    #[test]
    fn the_opening_ignores_head_tilt_hidden_eyes_and_tiny_faces() {
        let img = RgbImage::new(1000, 1000);
        let found = read(&img, &[[0.1, 0.1, 0.2, 0.2], [0.5, 0.5, 0.02, 0.02]], &Points(0.3)).unwrap();
        assert_eq!(found.len(), 1, "หน้าเล็กเกินไม่ดู");
        assert!((found[0].open() - 0.3).abs() < 1e-3, "{found:?}");
        assert_eq!(found[0].r, 0.0, "ตาที่ถูกบังไม่นับ");
    }

    #[test]
    fn one_person_blinking_in_a_group_counts_by_face_size() {
        let face = |x: f32, w: f32, open: f32| Eyes { x, y: 0.3, w, h: w * 1.3, l: open, r: 0.0 };
        let open = [face(0.1, 0.1, 0.3), face(0.5, 0.3, 0.3)];
        let blink = [face(0.11, 0.1, 0.07), face(0.52, 0.3, 0.28)];
        let shares = shut(&[&open, &blink]);
        assert_eq!(shares[0], 0.0);
        assert!((shares[1] - 0.25).abs() < 1e-4, "{shares:?}");
    }
}
