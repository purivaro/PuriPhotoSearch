//! รูปร่างของใบหน้า: 106 จุดจากตัวหาจุด ([`crate::eyes::EyeReader`]) บนภาพเดิม — เครื่องมือแต่งตา ปาก และผิวรู้ว่าอะไรอยู่ตรงไหน (DECISIONS ข้อ 98)
//!
//! **ตัวหาจุดไม่บอกว่าไม่แน่ใจ:** หน้าหันข้าง ก้มมาก หรือกรอบที่ไม่มีหน้าอยู่จริง ได้จุดครบ 106 จุดแต่ผิดที่ ([`check`] คัดออก)
//! หน้าที่คัดออกใช้เครื่องมือของตาและปากไม่ได้ เครื่องมือที่ใช้กรอบอย่างเดียวยังทำงาน

use crate::error::Result;
use crate::eyes::EyeReader;
use image::RgbImage;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// รุ่นของสูตรและโมเดล (อยู่ในชื่อไฟล์ cache) — เปลี่ยนเมื่อไรเพิ่มเลข รูปที่หาจุดด้วยรุ่นเก่าจะหาใหม่
pub const VERSION: u32 = 1;
/// ด้านยาวของภาพที่ใช้หาจุด — ใช้ขนาดเดียวทั้งตัวอย่างสดและไฟล์ที่ส่งออก จุดจึงเป็นชุดเดียวกัน
pub const EDGE: u32 = 2560;
/// หน้าที่แคบกว่านี้บน [`EDGE`] ไม่มีรายละเอียดของตาและปากให้แต่ง
const MIN_PX: f64 = 32.0;

/// ขอบหน้าจากขมับซ้ายของภาพ ลงคาง ไปขมับขวา (ไม่มีหน้าผาก)
pub const CONTOUR: [usize; 33] = [
    1, 9, 10, 11, 12, 13, 14, 15, 16, 2, 3, 4, 5, 6, 7, 8, 0, 24, 23, 22, 21, 20, 19, 18, 32, 31, 30, 29, 28, 27, 26,
    25, 17,
];
/// ตาซ้าย/ขวาของภาพ: หางตา → ขอบบน → หัวตา → ขอบล่าง
pub const EYES: [[usize; 8]; 2] = [[35, 41, 40, 42, 39, 37, 33, 36], [93, 96, 94, 95, 89, 90, 87, 91]];
/// คิ้ว: ขอบบนแล้วย้อนกลับขอบล่าง
pub const BROWS: [[usize; 9]; 2] = [[43, 48, 49, 51, 50, 46, 47, 45, 44], [101, 105, 104, 103, 102, 97, 98, 99, 100]];
/// ขอบนอกและขอบในของริมฝีปาก (เริ่มมุมปากซ้ายของภาพ ไปทางขอบบน)
/// (ริมฝีปากบนอยู่ระหว่างขอบบนของสองเส้นนี้ ริมฝีปากล่างอยู่ระหว่างขอบล่าง)
pub const LIPS: [usize; 12] = [52, 64, 63, 71, 67, 68, 61, 58, 59, 53, 56, 55];
pub const MOUTH: [usize; 8] = [65, 66, 62, 70, 69, 57, 60, 54];
/// รูจมูก: ฐานจมูกจากปีกซ้ายไปขวา
pub const NOSTRILS: [usize; 7] = [77, 78, 79, 80, 85, 84, 83];
/// ปลายจมูก
pub const NOSE_TIP: usize = 86;

/// จุดของใบหน้าหนึ่งใบ — สัดส่วนบนภาพเดิม
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaceShape(pub Vec<[f64; 2]>);

/// จุดของทุกหน้าในค่าที่แต่ง (ตรงกับ `Retouch::faces` ทีละช่อง · None = หน้านั้นหาจุดไม่ได้) — แนบตอนสร้างภาพ ไม่ใช่ส่วนของค่าที่แต่ง
#[derive(Debug, Clone, Default)]
pub struct Attached(pub Arc<Vec<Option<FaceShape>>>);

impl PartialEq for Attached {
    fn eq(&self, _: &Attached) -> bool {
        true
    }
}

impl Attached {
    pub fn of(&self, i: usize) -> Option<&FaceShape> {
        self.0.get(i).and_then(Option::as_ref)
    }
}

/// จุดที่หาแล้วของกรอบหนึ่ง (เก็บใน cache ต่อ revision)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Found {
    pub face: [f64; 4],
    pub shape: Option<FaceShape>,
}

/// หาจุดของหน้าในกรอบ `face` (สัดส่วน) — None = เล็กไป หรือจุดเชื่อไม่ได้
pub fn find(img: &RgbImage, face: [f64; 4], reader: &dyn EyeReader) -> Result<Option<FaceShape>> {
    let (w, h) = (f64::from(img.width()), f64::from(img.height()));
    let b = [face[0] * w, face[1] * h, face[2] * w, face[3] * h];
    if b[2] < MIN_PX || b[3] < MIN_PX {
        return Ok(None);
    }
    let (points, check) = measure(img, b, reader)?;
    Ok(check.passes().then(|| FaceShape(points.iter().map(|p| [p[0] / w, p[1] / h]).collect())))
}

/// ค่าที่ใช้ตัดสินว่าจุดของหน้าหนึ่งเชื่อได้ไหม ([`check`])
#[derive(Debug, Clone, Copy)]
pub struct Check {
    /// ระยะระหว่างตา ÷ ความกว้างของกรอบ
    pub eyes: f64,
    /// ตาข้างที่แคบกว่า ÷ ข้างที่กว้างกว่า (หันข้าง = น้อย)
    pub even: f64,
    /// ปลายจมูกเยื้องจากกลางตา ÷ ระยะระหว่างตา
    pub nose: f64,
    /// ปากอยู่ใต้ตา (ตั้งฉากกับแนวตา) ÷ ระยะระหว่างตา
    pub mouth: f64,
    /// จุดขยับเฉลี่ยเมื่อหาซ้ำจากกรอบที่เลื่อนไปเล็กน้อย ÷ ระยะระหว่างตา (หน้าจริงได้จุดเดิม)
    pub shift: f64,
}

impl Check {
    /// เกณฑ์วัดจากใบหน้าจริง 23 ใบ: หน้าที่จุดถูก 20 ใบขยับไม่เกิน 0.04 · หน้าที่จุดผิด (กรอบไม่มีหน้า ก้มหันข้าง ถูกบัง) ขยับ 0.26 ขึ้นไป
    /// และตาสองข้างชิดกันผิดปกติ
    pub fn passes(&self) -> bool {
        self.shift < 0.1
            && self.eyes > 0.24
            && self.even > 0.45
            && self.nose.abs() < 0.7
            && (0.6..1.6).contains(&self.mouth)
    }
}

/// กรอบของใบหน้าเอง: จุดเริ่มกลางตาสองข้าง แกนนอนตามแนวตา หน่วย = ระยะระหว่างตา — หน้าเอียง หน้าใกล้ หน้าไกล ใช้ตัวเลขเดียวกันได้
pub(crate) struct Frame {
    at: [f64; 2],
    axis: [f64; 2],
    /// ระยะระหว่างตา (หน่วยเดียวกับจุดที่ให้มา)
    pub gap: f64,
}

impl Frame {
    /// None = ตาสองข้างอยู่ที่เดียวกัน
    pub(crate) fn of(points: &[[f64; 2]]) -> Option<Frame> {
        let (l, r) = (mean(points, &EYES[0]), mean(points, &EYES[1]));
        let gap = dist(l, r);
        (gap > 1e-6).then(|| Frame {
            at: [(l[0] + r[0]) / 2.0, (l[1] + r[1]) / 2.0],
            axis: [(r[0] - l[0]) / gap, (r[1] - l[1]) / gap],
            gap,
        })
    }

    /// จุดบนภาพ → กรอบของใบหน้า (y ลงไปทางคาง)
    pub(crate) fn inside(&self, p: [f64; 2]) -> [f64; 2] {
        let (d, [ax, ay]) = ([p[0] - self.at[0], p[1] - self.at[1]], self.axis);
        [(d[0] * ax + d[1] * ay) / self.gap, (d[1] * ax - d[0] * ay) / self.gap]
    }

    pub(crate) fn outside(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let [ax, ay] = self.axis;
        [self.at[0] + (x * ax - y * ay) * self.gap, self.at[1] + (x * ay + y * ax) * self.gap]
    }
}

pub(crate) fn mean(p: &[[f64; 2]], of: &[usize]) -> [f64; 2] {
    let n = of.len() as f64;
    [of.iter().map(|&i| p[i][0]).sum::<f64>() / n, of.iter().map(|&i| p[i][1]).sum::<f64>() / n]
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// หาจุดของหน้าในกรอบ `face` (พิกเซลบน `img`) สองครั้งจากกรอบที่ต่างกันเล็กน้อย → จุดเฉลี่ย และค่าสำหรับตัดสิน
pub fn measure(img: &RgbImage, face: [f64; 4], reader: &dyn EyeReader) -> Result<(Vec<[f64; 2]>, Check)> {
    let find = |b: [f64; 4]| -> Result<Vec<[f64; 2]>> { Ok(crate::eyes::on_image(b, &reader.landmarks(img, b)?)) };
    let [x, y, w, h] = face;
    let first = find(face)?;
    let again = find([x - w * 0.02, y + h * 0.08, w * 1.1, h * 1.1])?;
    let p: Vec<[f64; 2]> = first.iter().zip(&again).map(|(a, b)| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]).collect();
    let (l, r) = (mean(&p, &EYES[0]), mean(&p, &EYES[1]));
    let gap = dist(l, r).max(1e-6);
    let axis = [(r[0] - l[0]) / gap, (r[1] - l[1]) / gap];
    let from = |q: [f64; 2]| {
        let d = [q[0] - (l[0] + r[0]) / 2.0, q[1] - (l[1] + r[1]) / 2.0];
        ((d[0] * axis[0] + d[1] * axis[1]) / gap, (d[1] * axis[0] - d[0] * axis[1]) / gap)
    };
    let wide = EYES.map(|e| dist(p[e[0]], p[e[4]]).max(1e-6));
    let shift = first.iter().zip(&again).map(|(a, b)| dist(*a, *b)).sum::<f64>() / first.len() as f64 / gap;
    let check = Check {
        eyes: gap / w,
        even: wide[0].min(wide[1]) / wide[0].max(wide[1]),
        nose: from(p[NOSE_TIP]).0,
        mouth: from(mean(&p, &LIPS)).1,
        shift,
    };
    Ok((p, check))
}

/// จุดของหน้าตรงในกรอบ `b` (สัดส่วนของภาพ): ตา คิ้ว ปาก และขอบหน้าอยู่ตรงที่ควรอยู่ (เทสต์)
#[doc(hidden)]
pub fn frontal(b: [f64; 4]) -> Vec<[f64; 2]> {
    let mut p = vec![[b[0] + b[2] / 2.0, b[1] + b[3] / 2.0]; 106];
    let ring = |p: &mut Vec<[f64; 2]>, of: &[usize], cx: f64, cy: f64, rx: f64, ry: f64| {
        for (k, &i) in of.iter().enumerate() {
            let t = std::f64::consts::PI * (1.0 + 2.0 * k as f64 / of.len() as f64);
            p[i] = [b[0] + b[2] * (cx + rx * t.cos()), b[1] + b[3] * (cy + ry * t.sin())];
        }
    };
    for (i, cx) in [(0, 0.29), (1, 0.71)] {
        ring(&mut p, &EYES[i], cx, 0.42, 0.11, 0.035);
        ring(&mut p, &BROWS[i], cx, 0.31, 0.15, 0.03);
    }
    // ตาขวาเริ่มที่หางตา (ด้านขวา)
    EYES[1].iter().for_each(|&i| p[i][0] = b[0] + b[2] * 1.42 - (p[i][0] - b[0]));
    ring(&mut p, &LIPS, 0.5, 0.78, 0.2, 0.075);
    ring(&mut p, &MOUTH, 0.5, 0.78, 0.16, 0.035);
    for (k, &i) in CONTOUR.iter().enumerate() {
        let t = std::f64::consts::PI * (1.0 - k as f64 / 32.0);
        p[i] = [b[0] + b[2] * (0.5 + 0.5 * t.cos()), b[1] + b[3] * (0.45 + 0.55 * t.sin())];
    }
    for (k, x) in [0.37, 0.42, 0.46, 0.5, 0.54, 0.58, 0.63].into_iter().enumerate() {
        p[NOSTRILS[k]] = [b[0] + b[2] * x, b[1] + b[3] * 0.64];
    }
    p[NOSE_TIP] = [b[0] + b[2] * 0.5, b[1] + b[3] * 0.6];
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eyes::CROP;

    /// ตัวหาจุดจำลอง: หน้าอยู่ที่ `at` เสมอไม่ว่ากรอบที่ขอจะเลื่อนไปแค่ไหน · `lost` = คืนจุดตามกรอบที่ขอ (กรอบที่ไม่มีหน้าจริง)
    struct Fake {
        at: [f64; 4],
        lost: bool,
    }

    impl EyeReader for Fake {
        fn landmarks(&self, _: &RgbImage, [x, y, w, h]: [f64; 4]) -> Result<Vec<[f32; 2]>> {
            let half = w.max(h) * CROP / 2.0;
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            let face = if self.lost { [x, y, w, h * 1.4] } else { self.at };
            Ok(frontal(face).iter().map(|p| [((p[0] - cx) / half) as f32, ((p[1] - cy) / half) as f32]).collect())
        }
    }

    #[test]
    fn a_real_face_keeps_its_points_and_a_box_without_a_face_is_refused() {
        let img = RgbImage::new(400, 200);
        let at = [100.0, 40.0, 80.0, 100.0];
        let face = [0.25, 0.2, 0.2, 0.5];
        let found = find(&img, face, &Fake { at, lost: false }).unwrap().expect("หน้าตรง");
        for (got, want) in found.0.iter().zip(frontal(at)) {
            assert!((got[0] * 400.0 - want[0]).abs() < 0.01 && (got[1] * 200.0 - want[1]).abs() < 0.01);
        }
        assert!(find(&img, face, &Fake { at, lost: true }).unwrap().is_none(), "จุดเลื่อนตามกรอบ = ไม่มีหน้าอยู่จริง");
        assert!(find(&img, [0.1, 0.1, 0.05, 0.1], &Fake { at, lost: false }).unwrap().is_none(), "หน้าเล็กเกินไป");
    }
}
