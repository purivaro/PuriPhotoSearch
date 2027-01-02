//! รีทัชใบหน้า (DECISIONS ข้อ 31): ผิวเนียน ลดริ้วรอย หน้าเรียว หน้าผอม — ทุกใบหน้าที่มีกรอบ ปรับได้หลายระดับ
//!
//! - **ผิวเนียน / ลดริ้วรอย:** แยกความถี่ของความสว่างบนผิวหน้า (frequency separation) ด้วยฐานแบบรักษาขอบสองขนาด
//!   ที่คิดจากความกว้างของ**แต่ละหน้า** (หน้าใกล้กล้องกับหน้าในรูปหมู่ได้ผลแบบเดียวกัน): รายละเอียดละเอียด (รูขุมขน ผิวไม่เรียบ)
//!   ลดตามผิวเนียน · รายละเอียดขนาดกลาง (ริ้วรอย ร่องเงา) ลดตามลดริ้วรอย · ขอบชัดอย่างตา คิ้ว ปาก ผม ไม่ถูกเบลอ (ฐานรักษาขอบ)
//!   และคงรายละเอียดไว้บางส่วนไม่ให้ผิวเหมือนพลาสติก · มีผลเฉพาะผิวของคนนั้น (วงรีของหน้า × สีผิว × ใกล้สีผิวของคนนั้น — แบบเดียวกับ
//!   Mask ใบหน้า "เฉพาะผิว")
//! - **หน้าเรียว / หน้าผอม:** ดันขอบหน้าเข้าหาเส้นกลางหน้าแบบนุ่ม เฉพาะแถบรอบขอบหน้า — กรามถึงคาง (เรียว) และแก้ม (ผอม) ·
//!   ตา จมูก ปากไม่ขยับ · คิดบนภาพเดิมก่อนตัด/หมุน: ตัวอย่างสดใส่ตอนสุ่มภาพ ไฟล์ที่บันทึกทำเป็นขั้นแรก ได้ภาพเดียวกัน
//!
//! กรอบใบหน้าเก็บเป็นสัดส่วนบนภาพเดิมในการแต่ง (แบบ Mask) — ลบ/แก้กรอบใบหน้าภายหลังไม่ทำให้การแต่งเสีย

use crate::edit::Geometry;
use crate::error::{AppError, Result};
use crate::masks::{Area, MAX_FACES};
use image::{DynamicImage, ImageBuffer, Pixel};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// ระดับสำเร็จรูปของแต่ละแถบ (เบา กลาง มาก)
pub const LEVELS: [f64; 3] = [25.0, 50.0, 80.0];

/// ฐานของผิวเนียน: รัศมี (สัดส่วนของความกว้างหน้า) และ ε (ความต่างของความสว่างที่ถือเป็นขอบ — ยกกำลังสอง)
const SMOOTH_RADIUS: f64 = 0.025;
const SMOOTH_EPS: f64 = 0.0016;
/// ฐานของลดริ้วรอย
const WRINKLE_RADIUS: f64 = 0.08;
const WRINKLE_EPS: f64 = 0.0064;
/// สัดส่วนที่ลดได้มากสุด (คงรายละเอียดที่เหลือไว้ ไม่ให้ผิวเรียบจนเหมือนพลาสติก)
const SMOOTH_MAX: f64 = 0.75;
const WRINKLE_MAX: f64 = 0.85;
/// หน้าเล็กกว่านี้ (พิกเซลของภาพที่แต่ง) ไม่ทำผิวเนียน — ไม่มีรายละเอียดให้ลด
pub(crate) const MIN_FACE_PX: f64 = 16.0;

/// หน้าเรียว/หน้าผอม: ดันตามแนวนอนเข้าหาเส้นกลางหน้า เฉพาะแถบรอบขอบหน้า — ระยะจากเส้นกลางเทียบกับครึ่งความกว้างของหน้า
/// ที่ระดับนั้น: ไม่ขยับเลยในส่วนใน (ตา จมูก ปาก) แรงสุดที่ขอบหน้า แล้วหมดนอกหน้า (ฉากหลังขยับแค่ใกล้ขอบหน้า)
const INNER: f64 = 0.45;
const OUTER: f64 = 1.7;
/// ขอบหน้าแคบลงจากแก้มถึงคาง (ครึ่งวงรีใต้ระดับแก้ม — กรอบของตัววิเคราะห์ใบหน้ากว้างเท่าแก้มและลงไปถึงใต้คาง):
/// จุดเริ่มแคบ และรัศมีตามแนวตั้ง (สัดส่วนของความสูงกรอบ) · ไม่แคบกว่าสัดส่วนนี้ของครึ่งความกว้าง
const CONTOUR_FROM: f64 = 0.45;
const CONTOUR_SPAN: f64 = 0.6;
const CONTOUR_MIN: f64 = 0.3;
/// แถบตามแนวตั้ง (เริ่ม, แรงสุด, หมด — สัดส่วนของความสูงกรอบ) และระยะดันสูงสุด (สัดส่วนของครึ่งความกว้างหน้า)
/// · เรียว = กรามถึงคาง · ผอม = แก้ม
const JAW_BAND: (f64, f64, f64) = (0.5, 0.85, 1.12);
const JAW_PUSH: f64 = 0.14;
const CHEEK_BAND: (f64, f64, f64) = (0.35, 0.6, 0.88);
const CHEEK_PUSH: f64 = 0.1;

/// แถบของใบหน้าหนึ่งใบ (ทุกแถบ 0–100)
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Look {
    /// ผิวเนียน
    pub smooth: f64,
    /// ลดริ้วรอย
    pub wrinkles: f64,
    /// หน้าเรียว (กรามไปทางคาง)
    pub slim: f64,
    /// หน้าผอม (แก้ม)
    pub thin: f64,
    /// ลบสิวฝ้า — ตั้งแต่แถบนี้ลงไปใช้จุดบนใบหน้า ([`crate::beauty`] DECISIONS ข้อ 98)
    #[serde(skip_serializing_if = "zero")]
    pub spots: f64,
    /// สีผิวเสมอ
    #[serde(skip_serializing_if = "zero")]
    pub even: f64,
    /// ลดความมัน
    #[serde(skip_serializing_if = "zero")]
    pub shine: f64,
    /// ผิวกระจ่าง
    #[serde(skip_serializing_if = "zero")]
    pub bright: f64,
    /// ใต้ตาสว่าง
    #[serde(skip_serializing_if = "zero")]
    pub under_eye: f64,
    /// ตาใส
    #[serde(skip_serializing_if = "zero")]
    pub eyes: f64,
    /// ฟันขาว
    #[serde(skip_serializing_if = "zero")]
    pub teeth: f64,
    /// ตาโต — ตั้งแต่แถบนี้ลงไปขยับเนื้อภาพรอบจุดบนใบหน้า ([`crate::face_warp`] DECISIONS ข้อ 99)
    #[serde(skip_serializing_if = "zero")]
    pub eye_size: f64,
    /// จมูกเรียว
    #[serde(skip_serializing_if = "zero")]
    pub nose_slim: f64,
    /// คาง: สั้นลง −100 ถึงยาวขึ้น 100
    #[serde(skip_serializing_if = "zero")]
    pub chin_length: f64,
    /// ปาก: เล็กลง −100 ถึงใหญ่ขึ้น 100
    #[serde(skip_serializing_if = "zero")]
    pub mouth_size: f64,
    /// ยิ้ม (มุมปากยกขึ้น)
    #[serde(skip_serializing_if = "zero")]
    pub smile: f64,
    /// ลิปสติก — ตั้งแต่แถบนี้ลงไปคือเมคอัพ ([`crate::beauty::makeup`] DECISIONS ข้อ 100) · สี = 0xRRGGBB (0 = ไม่ได้เลือก)
    #[serde(skip_serializing_if = "zero")]
    pub lips: f64,
    #[serde(skip_serializing_if = "unset")]
    pub lip_color: u32,
    /// ปัดแก้ม
    #[serde(skip_serializing_if = "zero")]
    pub blush: f64,
    #[serde(skip_serializing_if = "unset")]
    pub blush_color: u32,
    /// อายแชโดว์
    #[serde(skip_serializing_if = "zero")]
    pub eye_shadow: f64,
    #[serde(skip_serializing_if = "unset")]
    pub eye_shadow_color: u32,
    /// อายไลเนอร์
    #[serde(skip_serializing_if = "zero")]
    pub eye_liner: f64,
    /// คิ้ว (เข้มและเต็มขึ้น)
    #[serde(skip_serializing_if = "zero")]
    pub brows: f64,
    /// คอนทัวร์ (หน้ามีมิติ)
    #[serde(skip_serializing_if = "zero")]
    pub contour: f64,
}

fn zero(v: &f64) -> bool {
    *v == 0.0
}

fn unset(v: &u32) -> bool {
    *v == 0
}

impl Look {
    fn warps(&self) -> bool {
        self.slim > 0.0 || self.thin > 0.0
    }

    fn smooths(&self) -> bool {
        self.smooth > 0.0 || self.wrinkles > 0.0
    }

    /// เครื่องมือที่ใช้จุดบนใบหน้า
    pub(crate) fn paints(&self) -> bool {
        [self.spots, self.even, self.shine, self.bright, self.under_eye, self.eyes, self.teeth].iter().any(|v| *v > 0.0)
            || self.made_up()
    }

    pub(crate) fn made_up(&self) -> bool {
        [self.lips, self.blush, self.eye_shadow, self.eye_liner, self.brows, self.contour].iter().any(|v| *v > 0.0)
    }

    /// แถบเดิม แต่เมคอัพเป็นของ `of`
    pub(crate) fn with_makeup(self, of: &Look) -> Look {
        Look {
            lips: of.lips,
            lip_color: of.lip_color,
            blush: of.blush,
            blush_color: of.blush_color,
            eye_shadow: of.eye_shadow,
            eye_shadow_color: of.eye_shadow_color,
            eye_liner: of.eye_liner,
            brows: of.brows,
            contour: of.contour,
            ..self
        }
    }

    /// ขยับเนื้อภาพรอบจุดบนใบหน้า
    pub(crate) fn reshapes(&self) -> bool {
        [self.eye_size, self.nose_slim, self.chin_length, self.mouth_size, self.smile].iter().any(|v| *v != 0.0)
    }

    /// ต้องมีตัวหาจุดบนใบหน้า
    pub(crate) fn needs_points(&self) -> bool {
        self.paints() || self.reshapes()
    }

    fn is_active(&self) -> bool {
        self.warps() || self.smooths() || self.needs_points()
    }

    fn valid(&self) -> bool {
        let Look { smooth, wrinkles, slim, thin, spots, even, shine, bright, under_eye, eyes, teeth, .. } = *self;
        let Look { eye_size, nose_slim, chin_length, mouth_size, smile, .. } = *self;
        let Look { lips, blush, eye_shadow, eye_liner, brows, contour, .. } = *self;
        let Look { lip_color, blush_color, eye_shadow_color, .. } = *self;
        [smooth, wrinkles, slim, thin, spots, even, shine, bright, under_eye, eyes, teeth, eye_size, nose_slim, smile]
            .into_iter()
            .all(amount)
            && [chin_length, mouth_size].into_iter().all(|v| amount(v.abs()))
            && [lips, blush, eye_shadow, eye_liner, brows, contour].into_iter().all(amount)
            && [lip_color, blush_color, eye_shadow_color].into_iter().all(|c| c <= 0xFF_FFFF)
    }
}

fn amount(v: f64) -> bool {
    v.is_finite() && (0.0..=100.0).contains(&v)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Retouch {
    /// กรอบ [x, y, w, h] ของแต่ละหน้าบนภาพเดิม
    pub faces: Vec<[f64; 4]>,
    /// แถบของทุกคนในรูป
    #[serde(flatten)]
    pub look: Look,
    /// แถบของบางคนที่ตั้งต่างจากคนอื่น (ตรงกับ `faces` ทีละช่อง · null หรือไม่มีช่อง = ใช้ค่าของทุกคน)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub own: Vec<Option<Look>>,
    /// ตัวผอม 0–100 (DECISIONS ข้อ 41 — ใช้ตัวแยกตัวคนและตัวเติมฉากหลัง ไม่ต้องมีกรอบใบหน้า)
    pub body: f64,
    /// ภาพน้ำหนักและฉากหลังที่เติมของรูป แนบตอนสร้างภาพ ([`crate::subject::attach_body`]) — ไม่ใช่ส่วนของค่าที่แต่ง ไม่ถูกเก็บ
    #[serde(skip)]
    pub plan: crate::body::Attached,
    /// จุดบนใบหน้าแต่ละใบ (ตรงกับ `faces`) แนบตอนสร้างภาพ ([`crate::subject::attach_all`]) — ไม่ถูกเก็บ
    #[serde(skip)]
    pub shapes: crate::face_shape::Attached,
}

impl Retouch {
    /// แถบที่ใช้กับใบหน้าที่ `i`
    pub fn look_of(&self, i: usize) -> &Look {
        self.own.get(i).and_then(Option::as_ref).unwrap_or(&self.look)
    }

    fn any(&self, test: impl Fn(&Look) -> bool) -> bool {
        (0..self.faces.len()).any(|i| test(self.look_of(i)))
    }

    /// มีผลกับภาพ
    pub fn is_active(&self) -> bool {
        self.any(Look::is_active) || self.body > 0.0
    }

    /// ต้องแนบจุดบนใบหน้าก่อนสร้างภาพ
    pub fn needs_shapes(&self) -> bool {
        self.any(Look::needs_points)
    }

    /// ตัวผอมที่ใช้ได้ตอนนี้: (ระดับ, แผนที่แนบแล้ว) — ยังไม่แนบแผน (กำลังเตรียมรูป) = ยังไม่มีผลกับภาพ
    pub(crate) fn body_plan(&self) -> Option<(f64, &crate::body::BodyPlan)> {
        self.plan.0.as_ref().filter(|_| self.body > 0.0).map(|p| (self.body, p))
    }

    /// การขยับเนื้อภาพของรีทัชนี้ตามที่แนบมาแล้ว — None = เนื้อภาพไม่ขยับ · ยังไม่แนบแผนตัวผอมหรือจุดบนใบหน้า (กำลังเตรียมรูป)
    /// = ส่วนนั้นยังไม่ขยับ · ทุกที่ที่ต้องรู้ว่าเนื้อภาพไปอยู่ไหนใช้ตัวนี้ตัวเดียว · `aspect` = กว้าง/สูงของภาพเดิม
    pub fn warp(&self, aspect: f64) -> Option<Warp<'_>> {
        let faces: Vec<FaceWarp> = (0..self.faces.len()).filter_map(|i| FaceWarp::of(self, i, aspect)).collect();
        let body = self.body_plan();
        (!faces.is_empty() || body.is_some()).then_some(Warp { faces, body, aspect })
    }

    pub fn validate(&self) -> Result<()> {
        let boxes = self.faces.len() <= MAX_FACES
            && self.faces.iter().all(|b| {
                b.iter().all(|v| v.is_finite())
                    && b[2] > 0.0
                    && b[3] > 0.0
                    && b[2] <= 2.0
                    && b[3] <= 2.0
                    && (-1.0..=2.0).contains(&b[0])
                    && (-1.0..=2.0).contains(&b[1])
            });
        let looks =
            self.own.len() <= self.faces.len() && self.own.iter().flatten().all(Look::valid) && self.look.valid();
        if boxes && looks && amount(self.body) {
            Ok(())
        } else {
            Err(AppError::invalid("ค่าของรีทัชใบหน้าไม่ถูกต้อง"))
        }
    }

    /// รีทัชเดียวกันเมื่อกรอบใบหน้าของรูปเดิมเปลี่ยน (พบหน้าเพิ่ม ลบกรอบ เรียงใหม่): แถบเฉพาะคนตามกรอบที่ทับกันไป
    pub fn with_faces(&self, faces: Vec<[f64; 4]>) -> Retouch {
        let mut own: Vec<Option<Look>> = faces.iter().map(|b| self.own_at(b)).collect();
        if own.iter().all(Option::is_none) {
            own.clear();
        }
        Retouch { own, ..self.on_faces(&faces) }
    }

    /// ค่าที่ตั้งแยกไว้ของใบหน้าที่อยู่ตรงกรอบ `bbox`
    pub(crate) fn own_at(&self, bbox: &[f64; 4]) -> Option<Look> {
        let i = self.faces.iter().position(|o| overlap(o, bbox) >= 0.5)?;
        self.own.get(i).copied().flatten()
    }

    /// รีทัชเดียวกันสำหรับรูปอื่น: ใช้ใบหน้าของรูปนั้น ด้วยแถบของทุกคน
    pub fn on_faces(&self, faces: &[[f64; 4]]) -> Retouch {
        Retouch { faces: faces.to_vec(), look: self.look, body: self.body, ..Default::default() }
    }

    /// วางรีทัชของ `from` ให้รูปที่มีใบหน้า `faces` และแต่งไว้แล้วแบบ `here` · `beauty` = ทุกแถบยกเว้นเมคอัพ รวมตัวผอม ·
    /// `makeup` = เมคอัพ (DECISIONS ข้อ 100) — ส่วนที่ไม่ได้เลือกเป็นของรูปนั้นตามเดิม รวมที่ตั้งแยกไว้ทีละคน ·
    /// `theirs` = ค่าที่ `from` ตั้งแยกไว้ให้คนเดียวกับใบหน้านั้น (None หรือไม่ครบ = ค่าของทุกคน — ข้อ 101)
    pub fn paste(
        here: Option<&Retouch>,
        from: Option<&Retouch>,
        faces: &[[f64; 4]],
        theirs: &[Option<Look>],
        beauty: bool,
        makeup: bool,
    ) -> Option<Retouch> {
        let here = here.cloned().unwrap_or_default().with_faces(faces.to_vec());
        let from = from.cloned().unwrap_or_default();
        let mix = |now: &Look, new: &Look| {
            let look = if beauty { *new } else { *now };
            look.with_makeup(if makeup { new } else { now })
        };
        let look = mix(&here.look, &from.look);
        let their = |i: usize| theirs.get(i).copied().flatten().unwrap_or(from.look);
        let mut own: Vec<Option<Look>> =
            (0..faces.len()).map(|i| Some(mix(here.look_of(i), &their(i))).filter(|own| *own != look)).collect();
        if own.iter().all(Option::is_none) {
            own.clear();
        }
        let body = if beauty { from.body } else { here.body };
        let next = Retouch { own, body, look, ..here };
        next.is_active().then_some(next)
    }
}

/// การขยับเนื้อภาพของรีทัช ([`Retouch::warp`]) — เตรียมครั้งเดียวต่อภาพ แล้วถามทีละจุด
pub struct Warp<'a> {
    faces: Vec<FaceWarp>,
    body: Option<(f64, &'a crate::body::BodyPlan)>,
    aspect: f64,
}

impl Warp<'_> {
    /// จุดบนภาพเดิม (สัดส่วน) ที่ภาพหลังปรับรูปหน้านำสีมา (ไม่รวมตัวผอม — ภาพของตัวผอมสร้างจากแผนเอง)
    pub fn face_point(&self, u: f64, v: f64) -> (f64, f64) {
        if self.faces.is_empty() {
            return (u, v);
        }
        // ระยะทุกอย่างคิดในหน่วยความสูงของภาพ ไม่ขึ้นกับความละเอียด
        let [x, y] = self.faces.iter().fold([u * self.aspect, v], |p, f| f.source(p));
        (x / self.aspect, y)
    }

    /// เนื้อภาพที่เห็นที่จุด (u, v) ของภาพหลังรีทัช มาจากจุดไหนของภาพเดิม (สัดส่วน) — ลำดับเดียวกับภาพ: รูปหน้า แล้วตัวผอม
    /// · บริเวณที่หาจากเนื้อภาพ (ใบหน้า ตัวคน ส่วนของคน ท้องฟ้า) และเส้นแปรงคิดที่จุดนี้ จึงอยู่บนตัวคนที่ขยับไปแล้ว
    /// (DECISIONS ข้อ 69) · ข้างตัวคนขยับตามตัวคนแล้วค่อย ๆ หมดไปตามระยะ ([`crate::body::BodyPlan::origin`])
    pub fn origin(&self, u: f64, v: f64) -> (f64, f64) {
        let (u, v) = self.face_point(u, v);
        (self.body.map_or(u, |(amount, plan)| plan.origin(amount, u, v)), v)
    }

    /// ระยะมากสุดที่เนื้อภาพขยับไม่ว่าทิศไหน (เทียบกับความกว้างของภาพเดิม) — ขอบเผื่อของกรอบที่ Mask และการแต่งหน้าต้องคิด
    pub fn reach(&self) -> f64 {
        self.faces.iter().map(|f| f.reach).fold(0.0, f64::max) / self.aspect
            + self.body.map_or(0.0, |(amount, plan)| plan.reach(amount))
    }
}

/// การขยับของใบหน้าหนึ่งใบ (ทุกระยะในหน่วยความสูงของภาพเดิม)
struct FaceWarp {
    /// กรอบใบหน้า x y w h
    face: [f64; 4],
    /// ระยะดันของกรามและแก้ม
    jaw: f64,
    cheek: f64,
    features: Option<crate::face_warp::Features>,
    /// นอกกรอบนี้ไม่ขยับเลย x0 y0 x1 y1
    within: [f64; 4],
    reach: f64,
}

impl FaceWarp {
    fn of(r: &Retouch, i: usize, aspect: f64) -> Option<FaceWarp> {
        let look = r.look_of(i);
        let b = &r.faces[i];
        let face = [b[0] * aspect, b[1], b[2] * aspect, b[3]];
        let (jaw, cheek) = (look.slim / 100.0 * JAW_PUSH, look.thin / 100.0 * CHEEK_PUSH);
        let features = r.shapes.of(i).and_then(|crate::face_shape::FaceShape(p)| {
            let points: Vec<[f64; 2]> = p.iter().map(|p| [p[0] * aspect, p[1]]).collect();
            crate::face_warp::Features::of(&points, look)
        });
        let half = face[2] / 2.0;
        let sides = look.warps().then(|| {
            let cx = face[0] + half;
            let level = |t: f64| face[1] + face[3] * t;
            let out = [cx - OUTER * half, level(CHEEK_BAND.0), cx + OUTER * half, level(JAW_BAND.2)];
            (out, (jaw + cheek) * half)
        });
        let moved = features.as_ref().map(crate::face_warp::Features::extent);
        let (within, reach) = match (sides, moved) {
            (Some((a, m)), Some((b, n))) => ([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])], m + n),
            (a, b) => a.or(b)?,
        };
        Some(FaceWarp { face, jaw, cheek, features, within, reach })
    }

    /// จุดในภาพผลนำสีมาจากจุดไหน · ดันไม่เกินความชันของแถบ เนื้อภาพจึงไม่พับทับกัน
    fn source(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let [x0, y0, x1, y1] = self.within;
        if x < x0 || x > x1 || y < y0 || y > y1 {
            return [x, y];
        }
        let p = [self.sides(x, y), y];
        self.features.as_ref().map_or(p, |f| f.source(p))
    }

    /// หน้าเรียว/หน้าผอม
    fn sides(&self, x: f64, y: f64) -> f64 {
        let [bx, by, bw, bh] = self.face;
        let ty = (y - by) / bh;
        let push = band(ty, JAW_BAND) * self.jaw + band(ty, CHEEK_BAND) * self.cheek;
        if push <= 0.0 {
            return x;
        }
        // ครึ่งความกว้างของหน้าที่ระดับนี้
        let narrow = ((ty - CONTOUR_FROM).max(0.0) / CONTOUR_SPAN).min(1.0);
        let half = bw / 2.0 * (1.0 - narrow * narrow).sqrt().max(CONTOUR_MIN);
        let cx = bx + bw / 2.0;
        let t = (x - cx).abs() / half;
        let across = smoothstep(INNER, 1.0, t) * (1.0 - smoothstep(1.0, OUTER, t));
        // ภาพผลนำสีมาจากด้านนอกกว่า = ขอบหน้าขยับเข้า
        x + (x - cx).signum() * push * across * half
    }
}

/// ส่วนที่ทับกัน ÷ ส่วนรวมของสองกรอบ
fn overlap(a: &[f64; 4], b: &[f64; 4]) -> f64 {
    let side = |k: usize| ((a[k] + a[k + 2]).min(b[k] + b[k + 2]) - a[k].max(b[k])).max(0.0);
    let both = side(0) * side(1);
    both / (a[2] * a[3] + b[2] * b[3] - both).max(1e-12)
}

pub(crate) fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// น้ำหนักของแถบตามแนวตั้ง: ค่อย ๆ ขึ้นถึงจุดแรงสุดแล้วค่อย ๆ ลง
fn band(t: f64, (start, peak, end): (f64, f64, f64)) -> f64 {
    if t < peak {
        smoothstep(start, peak, t)
    } else {
        1.0 - smoothstep(peak, end, t)
    }
}

/// ตัวผอม แล้วหน้าเรียว/หน้าผอม บนภาพเดิม (ขั้นแรกของภาพที่บันทึก ก่อนตัด/หมุน) — ไม่มีผล = ภาพเดิม
/// · ภาพทศนิยมคือแสงเชิงเส้นของ RAW ([`crate::body::Space::RawLinear`])
pub(crate) fn warp_image(img: DynamicImage, s: &crate::edit::EditSettings) -> DynamicImage {
    let retouch = s.retouch.as_ref();
    // ลบคน/สิ่งของและตัวผอม: รอบเดียวกับหน้าเรียว ลำดับเดียวกับตัวอย่างสด (จุดของหน้าเรียว → ตัวผอมที่จุดนั้น → ภาพเดิมหลังลบ)
    // ได้ภาพเดียวกันทุกพิกเซล
    let body = retouch.and_then(Retouch::body_plan);
    let moved = retouch.and_then(|r| r.warp(img.width() as f64 / img.height() as f64));
    if body.is_some() || crate::remove::active(&s.removals) {
        return crate::body::apply(img, body, &s.removals, |u, v| {
            moved.as_ref().map_or((u, v), |m| m.face_point(u, v))
        });
    }
    let Some(r) = &moved else { return img };
    match img {
        DynamicImage::ImageRgb8(src) => DynamicImage::ImageRgb8(warped(&src, r)),
        DynamicImage::ImageRgba8(src) => DynamicImage::ImageRgba8(warped(&src, r)),
        DynamicImage::ImageRgb32F(src) => DynamicImage::ImageRgb32F(warped(&src, r)),
        other => DynamicImage::ImageRgba8(warped(&other.to_rgba8(), r)),
    }
}

/// ทุกพิกเซลย้อนไปหาจุดต้นทางของ [`Warp::face_point`] แล้วผสมสี่พิกเซลรอบ ๆ (bilinear) — แบบเดียวกับการสุ่มของตัวอย่างสด
fn warped<P>(src: &ImageBuffer<P, Vec<P::Subpixel>>, by: &Warp) -> ImageBuffer<P, Vec<P::Subpixel>>
where
    P: Pixel + Send + Sync,
    P::Subpixel: crate::edit::Channel + Send + Sync,
{
    use crate::edit::Channel;
    let n = P::CHANNEL_COUNT as usize;
    let (w, h) = (src.width() as usize, src.height() as usize);
    let raw = src.as_raw();
    let mut out = raw.clone();
    out.par_chunks_mut(w * n).enumerate().for_each(|(y, line)| {
        for x in 0..w {
            let (u, v) = ((x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64);
            let (su, sv) = by.face_point(u, v);
            if (su, sv) == (u, v) {
                continue;
            }
            let fx = (su * w as f64 - 0.5).clamp(0.0, (w - 1) as f64);
            let fy = (sv * h as f64 - 0.5).clamp(0.0, (h - 1) as f64);
            let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
            let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
            let (tx, ty) = (fx - x0 as f64, fy - y0 as f64);
            let at = |xx: usize, yy: usize, c: usize| raw[(yy * w + xx) * n + c].get();
            for c in 0..n {
                let top = at(x0, y0, c) * (1.0 - tx) + at(x1, y0, c) * tx;
                let bottom = at(x0, y1, c) * (1.0 - tx) + at(x1, y1, c) * tx;
                line[x * n + c] = Channel::put(top * (1.0 - ty) + bottom * ty);
            }
        }
    });
    ImageBuffer::from_raw(w as u32, h as u32, out).expect("ขนาดเท่าเดิม")
}

/// ความกว้างของใบหน้าบนภาพที่แต่ง w×h (พิกเซล)
pub(crate) fn face_width(b: &[f64; 4], g: &Geometry, w: usize, h: usize) -> f64 {
    let cy = b[1] + b[3] / 2.0;
    let (p0, p1) = (g.forward(b[0], cy), g.forward(b[0] + b[2], cy));
    ((p1.0 - p0.0) * w as f64).hypot((p1.1 - p0.1) * h as f64)
}

/// ผิวเนียน/ลดริ้วรอยในที่ บนภาพที่แต่งแล้วทั้งกรอบ (w×h พิกเซลละ `stride` ไบต์ หลังแสงสี ก่อน Mask) · `g` แปลงพิกัดกลับไปภาพเดิม
pub fn smooth_faces(px: &mut [u8], w: usize, h: usize, stride: usize, g: &Geometry, retouch: Option<&Retouch>) {
    let Some(r) = retouch.filter(|r| r.any(Look::smooths)) else { return };
    if w == 0 || h == 0 || px.len() < w * h * stride {
        return;
    }
    let long = g.frame_long(w as u32, h as u32);
    let places: Vec<Option<Bounds>> = (r.faces.iter().enumerate())
        .map(|(i, b)| {
            // รัศมีของฐานคิดจากความกว้างของหน้า
            (r.look_of(i).smooths() && face_width(b, g, w, h) >= MIN_FACE_PX)
                .then(|| crate::masks::bounds(&Area::Faces { boxes: vec![*b], skin: true }, g, w, h, long))
                .flatten()
        })
        .collect();
    rayon::scope(|_| {
        for turn in turns(&places) {
            let image: &[u8] = px;
            let done: Vec<(Bounds, Vec<f32>)> = turn
                .into_par_iter()
                .filter_map(|i| {
                    let at = places[i]?;
                    Some((at, smoothing(image, w, h, stride, g, &r.faces[i], r.look_of(i), at)))
                })
                .collect();
            for ((x0, y0, x1, y1), delta) in done {
                let rw = x1 - x0;
                let lines = px[y0 * w * stride..y1 * w * stride].par_chunks_mut(w * stride);
                lines.zip(delta.par_chunks(rw)).for_each(|(line, delta)| {
                    for (p, d) in line[x0 * stride..x1 * stride].chunks_exact_mut(stride).zip(delta) {
                        if *d != 0.0 {
                            for c in &mut p[..3] {
                                *c = (f32::from(*c) + d).round().clamp(0.0, 255.0) as u8;
                            }
                        }
                    }
                });
            }
        }
    });
}

/// x0 y0 x1 y1 บนภาพที่แต่ง
type Bounds = (usize, usize, usize, usize);

/// หน้าที่แต่งพร้อมกันได้ ทีละรอบ: กรอบไม่ทับกัน ผลจึงเท่ากับแต่งทีละหน้าตามลำดับ
///
/// หน้าหนึ่งในรูปหมู่เล็กเกินจะแบ่งงานข้างในให้หลายคอร์ (เวลาเกือบทั้งหมดกลายเป็นการรอกัน) จึงให้หน้าละคอร์ · หน้าใหญ่ใบเดียวยังแบ่งข้างในเอง
pub(crate) fn turns(places: &[Option<Bounds>]) -> Vec<Vec<usize>> {
    let mut turn = vec![0; places.len()];
    let mut out: Vec<Vec<usize>> = vec![];
    for (i, a) in places.iter().enumerate() {
        let Some(a) = a else { continue };
        let meets = |b: &Bounds| a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3;
        turn[i] = (0..i).filter(|&j| places[j].as_ref().is_some_and(meets)).map(|j| turn[j] + 1).max().unwrap_or(0);
        if out.len() <= turn[i] {
            out.push(vec![]);
        }
        out[turn[i]].push(i);
    }
    out
}

/// ความสว่างที่ต้องเพิ่ม/ลดของแต่ละพิกเซลในกรอบของหน้าหนึ่ง
#[allow(clippy::too_many_arguments)]
fn smoothing(
    px: &[u8],
    w: usize,
    h: usize,
    stride: usize,
    g: &Geometry,
    b: &[f64; 4],
    look: &Look,
    (x0, y0, x1, y1): Bounds,
) -> Vec<f32> {
    let (rw, rh) = (x1 - x0, y1 - y0);
    let face_px = face_width(b, g, w, h);
    let tones = crate::masks::face_tones(px, w, h, stride, g, &Area::Faces { boxes: vec![*b], skin: true });
    let tone = tones.first().copied().flatten();
    let rgb = |k: usize| {
        let i = ((y0 + k / rw) * w + x0 + k % rw) * stride;
        [px[i], px[i + 1], px[i + 2]]
    };
    let y: Vec<f32> = (0..rw * rh)
        .into_par_iter()
        .map(|k| {
            let [r, g, b] = rgb(k).map(f64::from);
            ((0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0) as f32
        })
        .collect();
    let fine = crate::local::edge_preserving(&y, rw, rh, (SMOOTH_RADIUS * face_px).round() as usize, SMOOTH_EPS);
    let mid = crate::local::edge_preserving(&y, rw, rh, (WRINKLE_RADIUS * face_px).round() as usize, WRINKLE_EPS);
    let keep_fine = 1.0 - SMOOTH_MAX * look.smooth / 100.0;
    let keep_mid = 1.0 - WRINKLE_MAX * look.wrinkles / 100.0;
    (0..rw * rh)
        .into_par_iter()
        .map(|k| {
            let (u, v) = g.inverse(((x0 + k % rw) as f64 + 0.5) / w as f64, ((y0 + k / rw) as f64 + 0.5) / h as f64);
            let weight = crate::masks::face_weight(b, u, v)
                * crate::masks::skin_weight(rgb(k))
                * crate::masks::tone_match(tone, rgb(k));
            if weight <= 0.0 {
                return 0.0;
            }
            let (l, f, m) = (y[k] as f64, fine[k] as f64, mid[k] as f64);
            let new = m + (f - m) * keep_mid + (l - f) * keep_fine;
            ((new - l) * 255.0 * weight) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditSettings;
    use image::RgbImage;

    fn settings(r: &Retouch) -> crate::edit::EditSettings {
        crate::edit::EditSettings { retouch: Some(r.clone()), ..Default::default() }
    }

    fn face(level: f64) -> Retouch {
        let look = Look { smooth: level, wrinkles: level, ..Default::default() };
        Retouch { faces: vec![[0.3, 0.2, 0.4, 0.6]], look, ..Default::default() }
    }

    /// ภาพ 200×200: ฉากเทา + "หน้า" สีผิวมีลายละเอียด (รูขุมขน ±6) และร่องเข้ม (ริ้วรอย) กับตาสีเข้มขอบชัด
    fn portrait() -> RgbImage {
        RgbImage::from_fn(200, 200, |x, y| {
            let (dx, dy) = ((x as f64 - 100.0) / 70.0, (y as f64 - 105.0) / 90.0);
            if dx * dx + dy * dy > 1.0 {
                return image::Rgb([120, 120, 122]);
            }
            let eye = ((x as i32 - 78).pow(2) + (y as i32 - 85).pow(2) < 64)
                || ((x as i32 - 122).pow(2) + (y as i32 - 85).pow(2) < 64);
            if eye {
                return image::Rgb([30, 25, 25]);
            }
            let pore = ((x * 7 + y * 13) % 5) as i32 * 3 - 6;
            let wrinkle = if (y as i32 - 130).abs() < 2 && (60..140).contains(&x) { -18 } else { 0 };
            let v = |c: i32| (c + pore + wrinkle).clamp(0, 255) as u8;
            image::Rgb([v(205), v(150), v(125)])
        })
    }

    fn run(img: &RgbImage, r: &Retouch) -> RgbImage {
        let s = EditSettings { retouch: Some(r.clone()), ..Default::default() };
        let g = Geometry::new(img.width(), img.height(), &s);
        let mut px = img.as_raw().clone();
        smooth_faces(&mut px, img.width() as usize, img.height() as usize, 3, &g, Some(r));
        RgbImage::from_raw(img.width(), img.height(), px).unwrap()
    }

    fn spread(img: &RgbImage, x0: u32, x1: u32, y0: u32, y1: u32) -> f64 {
        let v: Vec<f64> = (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .map(|(x, y)| img.get_pixel(x, y).0[1] as f64)
            .collect();
        let m = v.iter().sum::<f64>() / v.len() as f64;
        (v.iter().map(|a| (a - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
    }

    #[test]
    fn smoothing_evens_the_skin_and_softens_wrinkles_but_keeps_eyes_and_background() {
        let img = portrait();
        let out = run(&img, &face(80.0));
        // ผิวบริเวณแก้ม: ลายละเอียดลดลงมาก
        assert!(spread(&out, 85, 115, 100, 120) < spread(&img, 85, 115, 100, 120) * 0.6);
        // ร่องริ้วรอยตื้นขึ้น (ห่างจากผิวรอบ ๆ น้อยลง)
        let depth = |im: &RgbImage| im.get_pixel(100, 122).0[1] as f64 - im.get_pixel(100, 130).0[1] as f64;
        assert!(depth(&out) < depth(&img) * 0.7, "{} → {}", depth(&img), depth(&out));
        // ตาเข้มเท่าเดิม (ขอบชัด ไม่ใช่สีผิว) · ฉากหลังไม่โดน
        assert!(out.get_pixel(78, 85).0[0].abs_diff(30) <= 2);
        assert_eq!(out.get_pixel(5, 5), img.get_pixel(5, 5));
        // ระดับมากกว่า = เนียนกว่า · 0 = ภาพเดิม
        assert!(spread(&run(&img, &face(25.0)), 85, 115, 100, 120) > spread(&out, 85, 115, 100, 120));
        assert_eq!(run(&img, &face(0.0)), img);
    }

    #[test]
    fn slimming_pulls_the_jaw_and_cheeks_in_and_leaves_the_rest() {
        let look = Look { slim: 80.0, thin: 80.0, ..Default::default() };
        let r = Retouch { faces: vec![[0.3, 0.2, 0.4, 0.6]], look, ..Default::default() };
        // จุดที่ขอบกรามซ้ายนำสีมาจากด้านนอก (ขอบหน้าจึงขยับเข้า) · กลางหน้าและฉากไกล ๆ อยู่ที่เดิม
        let (u, v) = (0.3 + 0.4 * 0.12, 0.2 + 0.6 * 0.78);
        let moved = r.warp(1.0).unwrap();
        let (su, _) = moved.face_point(u, v);
        assert!(su < u - 0.005, "{su} < {u}");
        let (ru, _) = moved.face_point(0.3 + 0.4 * 0.88, v);
        assert!(ru > 0.3 + 0.4 * 0.88 + 0.005);
        assert_eq!(moved.face_point(0.05, 0.05), (0.05, 0.05));
        // ภาพจริง: กรอบตรงกับ "หน้า" ที่วาด (x 30–170, y 15–195) — ความกว้างที่ระดับกรามและแก้มแคบลง ตาไม่ขยับ
        let img = portrait();
        let fit = Retouch { faces: vec![[0.15, 0.075, 0.7, 0.9]], ..r.clone() };
        let out = warp_image(DynamicImage::ImageRgb8(img.clone()), &settings(&fit)).into_rgb8();
        let width = |im: &RgbImage, y: u32| (0..200).filter(|&x| im.get_pixel(x, y).0[0] > 160).count();
        for y in [110, 155] {
            assert!(width(&out, y) + 4 <= width(&img, y), "y {y}: {} → {}", width(&img, y), width(&out, y));
        }
        assert_eq!(out.get_pixel(78, 85), img.get_pixel(78, 85), "ตาอยู่ที่เดิม");
        assert_eq!(out.get_pixel(5, 5), img.get_pixel(5, 5));
        // ไม่ดัด = ภาพเดิมทุกพิกเซล
        let none = Retouch { look: Look::default(), ..r };
        assert_eq!(warp_image(DynamicImage::ImageRgb8(img.clone()), &settings(&none)).into_rgb8(), img);
    }

    #[test]
    fn faces_that_touch_wait_for_each_other_and_the_rest_go_together() {
        let at = |x: usize| Some((x, 0, x + 10, 10));
        // 0–1 ทับกัน · 1–3 ทับกัน · 2 เล็กเกินไป · 4 อยู่ห่าง · 5 ชิดขอบ 4 แต่ไม่ทับ
        let turns = turns(&[at(0), at(5), None, at(12), at(40), at(50)]);
        assert_eq!(turns, vec![vec![0, 4, 5], vec![1], vec![3]]);
    }

    #[test]
    fn validation_rejects_bad_values() {
        assert!(face(50.0).validate().is_ok());
        let too_much = Look { smooth: 101.0, ..Default::default() };
        assert!(Retouch { look: too_much, ..face(0.0) }.validate().is_err());
        assert!(Retouch { own: vec![Some(too_much)], ..face(0.0) }.validate().is_err());
        assert!(Retouch { own: vec![None, None], ..face(0.0) }.validate().is_err(), "เกินจำนวนใบหน้า");
        assert!(Retouch { faces: vec![[0.1, 0.1, f64::NAN, 0.2]], ..face(10.0) }.validate().is_err());
        assert!(!Retouch { faces: vec![], ..face(50.0) }.is_active());
    }

    #[test]
    fn one_person_can_have_their_own_values_and_old_edits_still_read() {
        // การแต่งที่บันทึกไว้ก่อนมีแถบต่อคนและแถบใหม่
        let old =
            r#"{"faces":[[0.1,0.1,0.2,0.3],[0.6,0.1,0.2,0.3]],"smooth":25,"wrinkles":0,"slim":0,"thin":0,"body":0}"#;
        let r: Retouch = serde_json::from_str(old).unwrap();
        assert_eq!((r.look.smooth, r.look.teeth, r.own.len()), (25.0, 0.0, 0));
        let back: Retouch = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(back, r);
        assert!(!serde_json::to_string(&r).unwrap().contains("teeth"), "แถบที่ไม่ได้ใช้ไม่ถูกเก็บ");
        // คนที่สองหน้าเรียวคนเดียว: คนแรกไม่ขยับ
        let own = Look { slim: 80.0, ..Default::default() };
        let r = Retouch { own: vec![None, Some(own)], ..r };
        let (jaw, v) = (0.12 * 0.2, 0.1 + 0.3 * 0.8);
        let warp = r.warp(1.0).unwrap();
        assert_eq!(warp.face_point(0.1 + jaw, v).0, 0.1 + jaw);
        assert!(warp.face_point(0.6 + jaw, v).0 < 0.6 + jaw);
        assert!(warp.reach() > 0.0);
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<Retouch>(&json).unwrap(), r, "{json}");
        // กรอบของรูปนี้เปลี่ยน (หน้าใหม่แทรกหน้าแรก คนแรกหายไป): แถบเฉพาะคนยังเป็นของคนเดิม
        let moved = r.with_faces(vec![[0.35, 0.1, 0.1, 0.2], [0.61, 0.1, 0.2, 0.3]]);
        assert_eq!(moved.own, [None, Some(own)]);
        assert!(r.with_faces(vec![[0.1, 0.1, 0.2, 0.3]]).own.is_empty());
        // วางให้รูปอื่น: ใช้แถบของทุกคนเท่านั้น
        let other = r.on_faces(&[[0.2, 0.2, 0.2, 0.2]]);
        assert_eq!((other.look.smooth, other.own.len()), (25.0, 0));
        assert!(other.warp(1.0).is_none());
    }

    #[test]
    fn makeup_is_pasted_only_when_asked_and_each_part_keeps_what_the_other_photo_had() {
        let (a, b) = ([0.1, 0.1, 0.2, 0.3], [0.6, 0.1, 0.2, 0.3]);
        let red = Look { lips: 60.0, lip_color: 0xB3202E, ..Default::default() };
        let from = Retouch { faces: vec![a], look: Look { smooth: 50.0, ..red }, body: 30.0, ..Default::default() };
        // รูปปลายทาง: ผิวเนียน 10 ทุกคน · คนที่สองปัดแก้ม
        let pink = Look { smooth: 10.0, blush: 40.0, blush_color: 0xEE8095, ..Default::default() };
        let here = Retouch {
            faces: vec![a, b],
            look: Look { smooth: 10.0, ..Default::default() },
            own: vec![None, Some(pink)],
            ..Default::default()
        };
        let paste = |beauty, makeup| Retouch::paste(Some(&here), Some(&from), &[a, b], &[], beauty, makeup).unwrap();

        let r = paste(true, false);
        assert_eq!((r.look.smooth, r.look.lips, r.body), (50.0, 0.0, 30.0), "ไม่ทาปากให้ใครเอง");
        assert_eq!(r.own, [None, Some(Look { smooth: 50.0, ..pink })], "เมคอัพที่ตั้งไว้ทีละคนยังอยู่");
        let r = paste(false, true);
        assert_eq!((r.look.smooth, r.look.lips, r.look.lip_color, r.body), (10.0, 60.0, 0xB3202E, 0.0));
        assert!(r.own.is_empty(), "เมคอัพเดียวกันทุกคน");
        let r = paste(true, true);
        assert_eq!((r.look, r.own.len(), r.body), (from.look, 0, 30.0));
        // ต้นทางไม่ได้แต่ง = ล้างส่วนที่เลือก
        assert!(Retouch::paste(Some(&from), None, &[a], &[], true, true).is_none());
        assert_eq!(Retouch::paste(Some(&from), None, &[a], &[], true, false).unwrap().look, red);
    }

    #[test]
    fn what_was_set_for_one_person_follows_that_person() {
        let (a, b) = ([0.1, 0.1, 0.2, 0.3], [0.6, 0.1, 0.2, 0.3]);
        // ต้นทาง: ทุกคนผิวเนียน 50 · คนหนึ่งผิวเนียน 20 และทาปาก
        let hers = Look { smooth: 20.0, lips: 60.0, lip_color: 0xB3202E, ..Default::default() };
        let from = Retouch { faces: vec![a], look: Look { smooth: 50.0, ..Default::default() }, ..Default::default() };
        let paste = |here: Option<&Retouch>, beauty, makeup| {
            Retouch::paste(here, Some(&from), &[a, b], &[None, Some(hers)], beauty, makeup)
        };
        let all = paste(None, true, true).unwrap();
        assert_eq!((all.look, all.own), (from.look, vec![None, Some(hers)]), "คนนั้นได้ของตัวเอง คนอื่นได้ของทุกคน");
        let skin = paste(None, true, false).unwrap();
        assert_eq!(skin.own, [None, Some(Look { smooth: 20.0, ..Default::default() })], "ไม่ได้เลือกเมคอัพ = ไม่ทาปาก");
        let lips = paste(None, false, true).unwrap();
        assert!(!lips.look.is_active() && lips.look_of(1).lips == 60.0 && lips.look_of(1).smooth == 0.0);
    }
}
