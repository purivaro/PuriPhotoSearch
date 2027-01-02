//! ฟิลเตอร์สำเร็จรูป (DECISIONS ข้อ 97): ชั้นสีที่วางทับภาพหลังแต่งทุกอย่างแล้ว ปรับความแรงได้ ไม่แตะค่าที่ผู้ใช้ปรับไว้
//!
//! แต่ละแบบเป็นสูตรของเราเอง ตั้งชื่อเอง (ไม่ใช้ชื่อฟิล์มหรือไฟล์ LUT ของใคร) ประกอบจากโทน สี และ Color Grading ชุดเดียวกับหน้าแต่งภาพ
//! แล้วคิดล่วงหน้าเป็นตารางสี [`N`]³ ครั้งเดียวต่อแบบ — ตัวอย่างสด ภาพย่อของทุกแบบ และไฟล์ที่ส่งออกใช้ตารางเดียวกัน
//!
//! **สีผิวและสีจีวรไม่เพี้ยน:** โทนสว่าง/มืดเปลี่ยนตามฟิลเตอร์ แต่เฉดสีของพิกเซลที่เป็นผิวหรือผ้าสีส้มดึงกลับเข้าหาสีเดิม ([`guard`])
//!
//! ⚠ รูปที่แต่งไว้เก็บแค่ `id` กับความแรง: **รุ่นที่ปล่อยไปแล้วห้ามแก้สูตรเดิมหรือลบ `id`** (รูปที่แต่งเสร็จแล้วจะเปลี่ยนสี)
//! ปรับสูตร = เพิ่ม id ใหม่

use crate::adjust::{Adjust, Grading, Placement, Profile, Vignette, Wheel};
use crate::base_look::{from_lab, to_lab};
use crate::error::{AppError, Result};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// ฟิลเตอร์ของรูปหนึ่ง
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Filter {
    pub id: String,
    /// ความแรง 0–100 (0 = ไม่มีผล)
    pub amount: f64,
}

impl Filter {
    pub fn is_active(&self) -> bool {
        self.amount > 0.0 && find(&self.id).is_some()
    }

    pub fn validate(&self) -> Result<()> {
        if find(&self.id).is_none() {
            return Err(AppError::invalid("ไม่รู้จักฟิลเตอร์นี้ — อาจมาจากแอปรุ่นใหม่กว่า"));
        }
        if !self.amount.is_finite() || !(0.0..=100.0).contains(&self.amount) {
            return Err(AppError::invalid("ความแรงของฟิลเตอร์ต้องอยู่ระหว่าง 0–100"));
        }
        Ok(())
    }
}

/// สูตรของฟิลเตอร์หนึ่งแบบที่ความแรง 100
#[derive(Default)]
struct Recipe {
    /// โทน สมดุลสี HSL ความอิ่ม — เฉพาะขั้นที่คิดทีละพิกเซล (ไม่มี Texture/Clarity/Dehaze/ความคม/ลดนอยส์)
    base: Adjust,
    /// ย้อมสีหลังปรับความอิ่มแล้ว (ขาวดำย้อมสีได้)
    grading: Grading,
    vignette: f64,
    /// ดึงเฉดสีผิว / ผ้าสีส้มกลับเข้าหาสีเดิม 0–1 (ขาวดำ = 0)
    skin: f64,
    robe: f64,
}

/// ฟิลเตอร์หนึ่งแบบ (ชื่อและหมวดที่แสดงอยู่ที่ `filters.ts` — เทสต์ตรวจว่า id ตรงกันครบ)
struct Entry {
    id: &'static str,
    recipe: fn() -> Recipe,
    table: OnceLock<(Vec<[f32; 3]>, f64)>,
}

const fn entry(id: &'static str, recipe: fn() -> Recipe) -> Entry {
    Entry { id, recipe, table: OnceLock::new() }
}

/// จุดของตารางสีต่อช่อง
const N: usize = 33;

// ลำดับช่วงสีของ HSL: แดง ส้ม เหลือง เขียว ฟ้าน้ำทะเล น้ำเงิน ม่วง ม่วงแดง
const RED: usize = 0;
const ORANGE: usize = 1;
const YELLOW: usize = 2;
const GREEN: usize = 3;
const AQUA: usize = 4;
const BLUE: usize = 5;
const PURPLE: usize = 6;
const MAGENTA: usize = 7;

impl Recipe {
    /// สี: กันผิวครึ่งหนึ่ง กันจีวรเกือบเต็ม
    fn color() -> Recipe {
        Recipe { skin: 0.5, robe: 0.85, ..Default::default() }
    }
    fn mono() -> Recipe {
        Recipe { base: Adjust { saturation: -100.0, ..Default::default() }, ..Default::default() }
    }
    /// ดำสุด/ขาวสุดของภาพที่ได้ (%) — ดำไม่สนิท ขาวไม่สุด = โทนฟิล์ม
    fn fade(mut self, black: f64, white: f64) -> Self {
        self.base.curve = vec![[0.0, black * 2.55], [255.0, white * 2.55]];
        self
    }
    /// ค่าแสง คอนทราสต์ ส่วนสว่าง เงา
    fn tone(mut self, exposure: f64, contrast: f64, highlights: f64, shadows: f64) -> Self {
        (self.base.exposure, self.base.contrast, self.base.highlights, self.base.shadows) =
            (exposure, contrast, highlights, shadows);
        self
    }
    /// อุณหภูมิสี โทนสี
    fn white(mut self, temperature: f64, tint: f64) -> Self {
        (self.base.temperature, self.base.tint) = (temperature, tint);
        self
    }
    fn sat(mut self, saturation: f64, vibrance: f64) -> Self {
        (self.base.saturation, self.base.vibrance) = (saturation, vibrance);
        self
    }
    /// ช่วงสีหนึ่ง: เลื่อนเฉด ความอิ่ม ความสว่าง
    fn hsl(mut self, band: usize, hue: f64, sat: f64, lum: f64) -> Self {
        (self.base.hue[band], self.base.sat[band], self.base.lum[band]) = (hue, sat, lum);
        self
    }
    /// ย้อมสี (เฉด, ความอิ่ม) ในเงา ช่วงกลาง ส่วนสว่าง
    fn grade(mut self, shadows: (f64, f64), midtones: (f64, f64), highlights: (f64, f64)) -> Self {
        let wheel = |(hue, sat)| Wheel { hue, sat, lum: 0.0 };
        (self.grading.shadows, self.grading.midtones, self.grading.highlights) =
            (wheel(shadows), wheel(midtones), wheel(highlights));
        self
    }
    fn edge(mut self, vignette: f64) -> Self {
        self.vignette = vignette;
        self
    }
    fn protect(mut self, skin: f64, robe: f64) -> Self {
        (self.skin, self.robe) = (skin, robe);
        self
    }
}

const OFF: (f64, f64) = (0.0, 0.0);

static FILTERS: [Entry; 32] = [
    // ── คน
    entry("clear-skin", || {
        Recipe::color()
            .tone(0.26, -6.0, -12.0, 24.0)
            .white(-9.0, 5.0)
            .sat(0.0, 14.0)
            .hsl(ORANGE, 0.0, -12.0, 24.0)
            .hsl(YELLOW, 0.0, -24.0, 6.0)
            .hsl(RED, 0.0, -8.0, 10.0)
    }),
    entry("cream", || {
        Recipe::color()
            .fade(6.0, 99.0)
            .tone(0.26, -18.0, -18.0, 22.0)
            .white(20.0, 3.0)
            .sat(-12.0, 0.0)
            .hsl(ORANGE, 0.0, -14.0, 16.0)
            .hsl(YELLOW, 0.0, -26.0, 6.0)
            .hsl(GREEN, 0.0, -45.0, 8.0)
            .grade(OFF, OFF, (46.0, 20.0))
    }),
    entry("seoul", || {
        Recipe::color()
            .fade(3.0, 100.0)
            .tone(0.34, -12.0, -8.0, 20.0)
            .white(-20.0, 13.0)
            .sat(-14.0, 0.0)
            .hsl(ORANGE, 0.0, -14.0, 20.0)
            .hsl(YELLOW, 0.0, -36.0, 10.0)
            .hsl(BLUE, 0.0, 0.0, 18.0)
            .grade((228.0, 16.0), OFF, (320.0, 10.0))
    }),
    entry("peach", || {
        Recipe::color()
            .fade(5.0, 98.0)
            .tone(0.16, -12.0, -16.0, 18.0)
            .white(14.0, 20.0)
            .hsl(RED, 16.0, 0.0, 14.0)
            .hsl(ORANGE, -10.0, 2.0, 12.0)
            .hsl(GREEN, 0.0, -34.0, 6.0)
            .grade((330.0, 14.0), OFF, (14.0, 26.0))
    }),
    entry("honey", || {
        Recipe::color()
            .fade(1.0, 98.0)
            .tone(-0.08, 18.0, -18.0, -2.0)
            .white(30.0, 3.0)
            .sat(0.0, 18.0)
            .hsl(ORANGE, 0.0, 8.0, -4.0)
            .hsl(YELLOW, -20.0, 0.0, 0.0)
            .grade((28.0, 12.0), (36.0, 10.0), (42.0, 20.0))
            .edge(-22.0)
    }),
    // ── ละมุน
    entry("japan-air", || {
        Recipe::color()
            .fade(9.0, 98.0)
            .tone(0.5, -26.0, -30.0, 38.0)
            .white(-20.0, -8.0)
            .sat(-14.0, 0.0)
            .hsl(BLUE, -45.0, -8.0, 24.0)
            .hsl(AQUA, 0.0, -6.0, 16.0)
            .hsl(GREEN, -26.0, -32.0, 22.0)
            .hsl(YELLOW, 0.0, -20.0, 10.0)
            .grade((180.0, 16.0), OFF, (80.0, 8.0))
    }),
    entry("clear-blue", || {
        Recipe::color()
            .fade(3.0, 100.0)
            .tone(0.14, 8.0, -14.0, 14.0)
            .white(-30.0, 2.0)
            .sat(0.0, 24.0)
            .hsl(BLUE, -30.0, 18.0, 10.0)
            .hsl(AQUA, 0.0, 18.0, 6.0)
            .hsl(GREEN, 34.0, -14.0, 4.0)
            .grade((212.0, 22.0), OFF, OFF)
    }),
    entry("dream", || {
        Recipe::color()
            .fade(11.0, 99.0)
            .tone(0.3, -28.0, -12.0, 28.0)
            .white(4.0, 16.0)
            .sat(-10.0, 0.0)
            .hsl(ORANGE, 0.0, -4.0, 12.0)
            .grade((265.0, 28.0), OFF, (325.0, 20.0))
    }),
    entry("pastel", || {
        Recipe::color()
            .fade(13.0, 99.0)
            .tone(0.42, -30.0, -12.0, 32.0)
            .white(-4.0, 6.0)
            .sat(-36.0, 12.0)
            .hsl(BLUE, -14.0, -6.0, 28.0)
            .hsl(GREEN, 18.0, -14.0, 28.0)
            .hsl(RED, 0.0, -10.0, 20.0)
            .hsl(YELLOW, 0.0, -14.0, 16.0)
            .grade((200.0, 12.0), OFF, (350.0, 12.0))
    }),
    // ── ฟิล์ม
    entry("film-warm", || {
        Recipe::color()
            .fade(7.0, 97.0)
            .tone(0.06, 2.0, -26.0, 8.0)
            .white(14.0, 2.0)
            .hsl(GREEN, 40.0, -34.0, 0.0)
            .hsl(BLUE, -38.0, -28.0, 4.0)
            .hsl(ORANGE, 0.0, 0.0, 10.0)
            .grade((212.0, 22.0), OFF, (50.0, 22.0))
    }),
    entry("film-gold", || {
        Recipe::color()
            .fade(5.0, 97.0)
            .tone(0.02, 14.0, -14.0, 2.0)
            .white(34.0, -2.0)
            .sat(6.0, 0.0)
            .hsl(YELLOW, -6.0, 14.0, 0.0)
            .hsl(RED, 18.0, 8.0, 0.0)
            .hsl(GREEN, -38.0, -6.0, 0.0)
            .hsl(BLUE, -18.0, -22.0, -2.0)
            .grade((30.0, 14.0), (46.0, 10.0), (47.0, 30.0))
    }),
    entry("film-green", || {
        Recipe::color()
            .fade(6.5, 96.0)
            .tone(-0.02, 14.0, -18.0, 2.0)
            .white(-10.0, -24.0)
            .hsl(GREEN, 34.0, 0.0, -6.0)
            .hsl(RED, 0.0, 12.0, 0.0)
            .hsl(BLUE, -34.0, -12.0, 0.0)
            .grade((158.0, 30.0), OFF, (66.0, 14.0))
    }),
    entry("film-slide", || {
        Recipe::color()
            .tone(-0.06, 38.0, -8.0, 0.0)
            .sat(10.0, 34.0)
            .hsl(BLUE, 6.0, 18.0, -26.0)
            .hsl(AQUA, 0.0, 14.0, -12.0)
            .hsl(GREEN, 10.0, 18.0, -14.0)
            .hsl(RED, 0.0, 8.0, -6.0)
            .grade((235.0, 14.0), OFF, OFF)
    }),
    // ── ย้อนยุค
    entry("hongkong", || {
        Recipe::color()
            .fade(6.0, 95.0)
            .tone(0.0, 30.0, -18.0, -2.0)
            .white(18.0, 12.0)
            .sat(4.0, 0.0)
            .hsl(RED, -4.0, 26.0, -10.0)
            .hsl(GREEN, 56.0, -10.0, -12.0)
            .hsl(YELLOW, -22.0, 6.0, 0.0)
            .hsl(BLUE, -30.0, 4.0, -6.0)
            .grade((178.0, 42.0), OFF, (34.0, 34.0))
            .edge(-30.0)
    }),
    entry("digicam", || {
        Recipe::color()
            .fade(1.0, 100.0)
            .tone(0.22, 34.0, 24.0, -8.0)
            .white(-26.0, 12.0)
            .sat(14.0, 0.0)
            .hsl(BLUE, 0.0, 18.0, 0.0)
            .grade((240.0, 24.0), OFF, OFF)
    }),
    entry("instant", || {
        Recipe::color()
            .fade(15.0, 91.0)
            .tone(0.08, -10.0, -14.0, 12.0)
            .white(10.0, -12.0)
            .sat(-22.0, 0.0)
            .hsl(BLUE, -44.0, -16.0, 8.0)
            .grade((190.0, 28.0), OFF, (54.0, 32.0))
            .edge(-24.0)
    }),
    entry("old-photo", || {
        Recipe::color()
            .fade(13.0, 90.0)
            .tone(0.0, -12.0, -12.0, 8.0)
            .white(26.0, 3.0)
            .sat(-50.0, 0.0)
            .grade((22.0, 26.0), (34.0, 16.0), (42.0, 38.0))
            .edge(-28.0)
            .protect(0.1, 0.1)
    }),
    // ── หนัง
    entry("teal-orange", || {
        Recipe::color()
            .fade(5.0, 97.0)
            .tone(-0.02, 14.0, -26.0, 10.0)
            .white(4.0, 0.0)
            .hsl(YELLOW, -24.0, -28.0, 0.0)
            .hsl(GREEN, 80.0, -40.0, -10.0)
            .hsl(AQUA, 0.0, 0.0, -6.0)
            .hsl(BLUE, -44.0, -8.0, -4.0)
            .grade((192.0, 48.0), OFF, (32.0, 28.0))
            .protect(0.65, 0.85)
    }),
    entry("moody", || {
        Recipe::color()
            .fade(5.0, 94.0)
            .tone(-0.14, 12.0, -14.0, -8.0)
            .white(-10.0, 0.0)
            .sat(-28.0, 0.0)
            .hsl(GREEN, 16.0, -30.0, -12.0)
            .hsl(BLUE, -12.0, -4.0, -8.0)
            .grade((212.0, 26.0), OFF, (45.0, 12.0))
            .edge(-26.0)
    }),
    entry("bleach", || {
        Recipe::color()
            .fade(1.0, 98.0)
            .tone(0.04, 46.0, 0.0, -2.0)
            .sat(-58.0, 0.0)
            .grade((210.0, 12.0), OFF, OFF)
            .protect(0.25, 0.4)
    }),
    entry("neon-night", || {
        Recipe::color()
            .fade(4.0, 99.0)
            .tone(-0.02, 20.0, -26.0, 6.0)
            .white(-26.0, 22.0)
            .sat(0.0, 18.0)
            .hsl(BLUE, 26.0, 20.0, 0.0)
            .hsl(AQUA, 0.0, 20.0, 0.0)
            .hsl(YELLOW, 0.0, -30.0, 0.0)
            .grade((246.0, 42.0), OFF, (318.0, 24.0))
    }),
    // ── งานบุญ
    entry("saffron", || {
        Recipe::color()
            .fade(0.5, 100.0)
            .tone(0.2, 16.0, -30.0, 36.0)
            .white(-2.0, 2.0)
            .sat(0.0, 12.0)
            .hsl(ORANGE, -3.0, 14.0, 10.0)
            .hsl(YELLOW, -8.0, 4.0, 6.0)
            .hsl(GREEN, 0.0, -36.0, -10.0)
            .hsl(BLUE, 0.0, -30.0, -6.0)
            .hsl(PURPLE, 0.0, -36.0, 0.0)
            .protect(0.4, 0.3)
    }),
    entry("golden-hall", || {
        Recipe::color()
            .fade(2.0, 98.0)
            .tone(0.02, 20.0, -32.0, 4.0)
            .white(20.0, 2.0)
            .hsl(YELLOW, -14.0, 28.0, 12.0)
            .hsl(RED, 0.0, 12.0, -4.0)
            .hsl(GREEN, 0.0, -30.0, -8.0)
            .grade((232.0, 22.0), OFF, (46.0, 28.0))
            .protect(0.4, 0.6)
    }),
    entry("candle", || {
        Recipe::color()
            .fade(4.0, 95.0)
            .tone(-0.08, 10.0, -28.0, 10.0)
            .white(44.0, 7.0)
            .hsl(ORANGE, 0.0, -4.0, 2.0)
            .hsl(BLUE, 0.0, -44.0, -10.0)
            .grade((16.0, 24.0), (32.0, 12.0), (38.0, 32.0))
            .edge(-36.0)
            .protect(0.3, 0.6)
    }),
    entry("ceremony", || {
        Recipe::color()
            .tone(0.34, 16.0, -4.0, 30.0)
            .white(-5.0, 0.0)
            .sat(-8.0, 8.0)
            .hsl(PURPLE, 0.0, -50.0, 6.0)
            .hsl(MAGENTA, 0.0, -40.0, 0.0)
            .hsl(BLUE, 0.0, -26.0, 6.0)
            .hsl(AQUA, 0.0, -24.0, 6.0)
            .hsl(YELLOW, 0.0, -16.0, 6.0)
    }),
    // ── เที่ยวและกิน
    entry("tasty", || {
        Recipe::color()
            .fade(1.0, 100.0)
            .tone(0.22, 20.0, -6.0, 12.0)
            .white(20.0, 6.0)
            .sat(2.0, 26.0)
            .hsl(RED, 4.0, 18.0, 2.0)
            .hsl(ORANGE, 0.0, 16.0, 8.0)
            .hsl(YELLOW, -14.0, 10.0, 8.0)
            .hsl(BLUE, 0.0, -50.0, 0.0)
            .protect(0.35, 0.5)
    }),
    entry("cafe", || {
        Recipe::color()
            .fade(10.0, 93.0)
            .tone(-0.06, 2.0, -18.0, 4.0)
            .white(18.0, 4.0)
            .sat(-28.0, 0.0)
            .hsl(GREEN, -34.0, -40.0, -10.0)
            .hsl(BLUE, 0.0, -50.0, -6.0)
            .grade((24.0, 30.0), (28.0, 10.0), (40.0, 16.0))
    }),
    entry("sea", || {
        Recipe::color()
            .fade(1.0, 100.0)
            .tone(0.1, 16.0, -18.0, 12.0)
            .white(-22.0, -14.0)
            .sat(0.0, 36.0)
            .hsl(BLUE, -46.0, 34.0, 0.0)
            .hsl(AQUA, -8.0, 30.0, 10.0)
            .hsl(GREEN, 22.0, 6.0, 0.0)
            .grade((190.0, 34.0), OFF, (46.0, 16.0))
    }),
    entry("forest", || {
        Recipe::color()
            .fade(6.0, 95.0)
            .tone(-0.14, 8.0, -18.0, 2.0)
            .white(0.0, -14.0)
            .sat(-12.0, 0.0)
            .hsl(GREEN, 40.0, -10.0, -22.0)
            .hsl(YELLOW, 44.0, -22.0, -10.0)
            .hsl(BLUE, -24.0, -28.0, -4.0)
            .grade((140.0, 24.0), OFF, (58.0, 18.0))
            .edge(-28.0)
    }),
    entry("sunset", || {
        Recipe::color()
            .fade(3.0, 97.0)
            .tone(0.0, 12.0, -26.0, 6.0)
            .white(34.0, 20.0)
            .hsl(ORANGE, -4.0, 10.0, 2.0)
            .hsl(YELLOW, -28.0, 8.0, 0.0)
            .hsl(BLUE, 24.0, 8.0, 0.0)
            .grade((278.0, 28.0), OFF, (26.0, 36.0))
            .protect(0.4, 0.75)
    }),
    // ── ขาวดำ
    entry("mono-soft", || {
        Recipe::mono()
            .fade(7.0, 97.0)
            .tone(0.08, -6.0, -10.0, 12.0)
            .hsl(RED, 0.0, 0.0, 12.0)
            .hsl(ORANGE, 0.0, 0.0, 24.0)
            .hsl(YELLOW, 0.0, 0.0, 14.0)
    }),
    entry("mono-bold", || {
        Recipe::mono()
            .tone(0.0, 38.0, 4.0, -4.0)
            .hsl(ORANGE, 0.0, 0.0, 14.0)
            .hsl(RED, 0.0, 0.0, -6.0)
            .hsl(AQUA, 0.0, 0.0, -24.0)
            .hsl(BLUE, 0.0, 0.0, -36.0)
            .edge(-16.0)
    }),
];

fn find(id: &str) -> Option<&'static Entry> {
    FILTERS.iter().find(|e| e.id == id)
}

/// ฟิลเตอร์ทั้งหมด ตามลำดับที่แสดง (ภาพย่อส่งตามลำดับนี้)
pub fn ids() -> impl Iterator<Item = &'static str> {
    FILTERS.iter().map(|e| e.id)
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// น้ำหนัก (ผิว, ผ้าสีส้ม) ของสีหนึ่งก่อนใส่ฟิลเตอร์ — ผิวกับจีวรเฉดเดียวกัน ต่างกันที่ความอิ่ม
fn guard(lab: [f64; 3]) -> (f64, f64) {
    let [l, a, b] = lab;
    let chroma = a.hypot(b);
    let hue = b.atan2(a).to_degrees();
    let window = |from: f64, to: f64, soft: f64| smooth((hue - from) / soft + 1.0) * smooth((to - hue) / soft + 1.0);
    let vivid = smooth((chroma - 38.0) / 14.0);
    let skin = window(28.0, 74.0, 14.0) * smooth((chroma - 5.0) / 7.0) * (1.0 - vivid) * smooth((l - 12.0) / 14.0);
    let robe = window(40.0, 84.0, 14.0) * vivid;
    (skin, robe)
}

/// สีหนึ่งหลังใส่ฟิลเตอร์เต็มความแรง (ไม่รวมขอบภาพ)
fn shade(r: &Recipe, curves: &[[f64; 256]; 3], rgb: [f64; 3]) -> [f64; 3] {
    let tone = |c: usize| {
        let x = rgb[c].clamp(0.0, 1.0) * 255.0;
        let i = (x as usize).min(254);
        let t = x - i as f64;
        curves[c][i] * (1.0 - t) + curves[c][i + 1] * t
    };
    let mut out = r.base.color([tone(0), tone(1), tone(2)]);
    if r.grading.is_active() {
        out = r.grading.apply(out);
    }
    if r.skin > 0.0 || r.robe > 0.0 {
        let was = to_lab(rgb);
        let (skin, robe) = guard(was);
        let keep = skin * r.skin + robe * r.robe;
        if keep > 0.0 {
            let now = to_lab(out);
            // คงเฉดเดิม แต่ให้ความอิ่มตามความสว่างใหม่ (ภาพสว่างขึ้นแล้วสียังเข้มเท่าเดิม = ดูสะท้อนแสง)
            let scale = ((now[0] + 8.0) / (was[0] + 8.0)).clamp(0.6, 1.15);
            out = from_lab([
                now[0],
                now[1] + (was[1] * scale - now[1]) * keep,
                now[2] + (was[2] * scale - now[2]) * keep,
            ]);
        }
    }
    out
}

/// ตารางสีของฟิลเตอร์ และขอบภาพที่ความแรงเต็ม
fn table(e: &'static Entry) -> &'static (Vec<[f32; 3]>, f64) {
    e.table.get_or_init(|| {
        use rayon::prelude::*;
        let r = (e.recipe)();
        let curves = r.base.curves_for(Profile::Display);
        let at = |i: usize| i as f64 / (N - 1) as f64;
        let nodes = (0..N * N * N)
            .into_par_iter()
            .map(|i| shade(&r, &curves, [at(i / (N * N)), at(i / N % N), at(i % N)]).map(|v| v.clamp(0.0, 1.0) as f32))
            .collect();
        (nodes, r.vignette)
    })
}

/// อ่านตารางแบบแบ่งลูกบาศก์เป็นหกทรงสี่หน้า: เส้นทแยงของสีเทาอยู่บนขอบเสมอ สีเทาจึงไม่ติดสีจากการประมาณ
fn lookup(t: &[[f32; 3]], rgb: [u8; 3]) -> [f32; 3] {
    let p = rgb.map(|v| f32::from(v) * ((N - 1) as f32 / 255.0));
    let i = p.map(|v| (v as usize).min(N - 2));
    let [fr, fg, fb] = [p[0] - i[0] as f32, p[1] - i[1] as f32, p[2] - i[2] as f32];
    let at = |r: usize, g: usize, b: usize| &t[((i[0] + r) * N + i[1] + g) * N + i[2] + b];
    let (c0, c1) = (at(0, 0, 0), at(1, 1, 1));
    let (a, b, w) = if fr >= fg {
        if fg >= fb {
            (at(1, 0, 0), at(1, 1, 0), [1.0 - fr, fr - fg, fg - fb, fb])
        } else if fr >= fb {
            (at(1, 0, 0), at(1, 0, 1), [1.0 - fr, fr - fb, fb - fg, fg])
        } else {
            (at(0, 0, 1), at(1, 0, 1), [1.0 - fb, fb - fr, fr - fg, fg])
        }
    } else if fb >= fg {
        (at(0, 0, 1), at(0, 1, 1), [1.0 - fb, fb - fg, fg - fr, fr])
    } else if fb >= fr {
        (at(0, 1, 0), at(0, 1, 1), [1.0 - fg, fg - fb, fb - fr, fr])
    } else {
        (at(0, 1, 0), at(1, 1, 0), [1.0 - fg, fg - fr, fr - fb, fb])
    };
    std::array::from_fn(|c| c0[c] * w[0] + a[c] * w[1] + b[c] * w[2] + c1[c] * w[3])
}

/// ใส่ฟิลเตอร์ในที่ บนพิกเซลของภาพที่แต่งแล้ว (`n` ไบต์ต่อพิกเซล ช่องที่สี่ไม่แตะ) — ขั้นสุดท้ายของทุกทางที่สร้างภาพ
/// · `at` = ที่อยู่ของส่วนนี้ในภาพทั้งกรอบ (ขอบภาพมืดคิดจากทั้งกรอบ) · None = ไม่คิดขอบภาพ (กำลังตัดและหมุน)
pub fn apply(raw: &mut [u8], width: usize, height: usize, n: usize, filter: Option<&Filter>, at: Option<Placement>) {
    use rayon::prelude::*;
    let Some(f) = filter.filter(|f| f.amount > 0.0) else { return };
    let Some(e) = find(&f.id) else { return };
    if width == 0 || raw.len() < width * height * n {
        return;
    }
    let (nodes, edge) = table(e);
    let amount = (f.amount / 100.0).min(1.0) as f32;
    let edge = at.filter(|_| *edge != 0.0).map(|at| (at, Vignette { amount: *edge, ..Default::default() }));
    raw[..width * height * n].par_chunks_exact_mut(width * n).enumerate().for_each(|(row, line)| {
        for (col, px) in line.chunks_exact_mut(n).enumerate() {
            let v = [px[0], px[1], px[2]];
            let mut out = lookup(nodes, v);
            if let Some((at, vignette)) = &edge {
                let t = vignette.weight(
                    (at.x + col) as f64 + 0.5,
                    (at.y + row) as f64 + 0.5,
                    at.width as f64,
                    at.height as f64,
                );
                let dim = (1.0 + vignette.amount / 100.0 * t) as f32;
                out = out.map(|v| v * dim);
            }
            for c in 0..3 {
                let was = f32::from(v[c]);
                px[c] = (was + (out[c] * 255.0 - was) * amount).round().clamp(0.0, 255.0) as u8;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn through(id: &str, amount: f64, rgb: [u8; 3]) -> [u8; 3] {
        let mut px = rgb;
        apply(&mut px, 1, 1, 3, Some(&Filter { id: id.into(), amount }), None);
        px
    }

    fn lab(rgb: [u8; 3]) -> [f64; 3] {
        to_lab(rgb.map(|v| f64::from(v) / 255.0))
    }

    fn hue_and_chroma(rgb: [u8; 3]) -> (f64, f64) {
        let [_, a, b] = lab(rgb);
        (b.atan2(a).to_degrees(), a.hypot(b))
    }

    #[test]
    fn every_recipe_works_on_one_pixel_at_a_time() {
        // ตารางสีคิดจากสีของพิกเซลเดียว: ค่าที่ดูพิกเซลรอบข้าง หรือตำแหน่งในภาพ ใส่ในสูตรแล้วจะหายไปเงียบ ๆ
        let mut seen = std::collections::HashSet::new();
        for e in &FILTERS {
            assert!(seen.insert(e.id), "id ซ้ำ: {}", e.id);
            let r = (e.recipe)();
            assert!(!crate::local::is_active(&r.base) && !r.base.denoise.is_active(), "{}", e.id);
            assert_eq!(r.base.vignette.amount, 0.0, "{}: ขอบภาพใส่ด้วย edge()", e.id);
            r.base.validate().unwrap_or_else(|err| panic!("{}: {err}", e.id));
        }
    }

    #[test]
    fn the_panel_lists_every_filter() {
        // ชื่อและหมวดอยู่ฝั่ง UI: แบบที่เพิ่มที่นี่แต่ลืมใส่ชื่อ จะไม่มีใครเห็น
        let panel = include_str!("../../../src/features/photos/filters.ts");
        let mut named: Vec<&str> = panel.split("{ id: '").skip(1).filter_map(|s| s.split('\'').next()).collect();
        let mut made: Vec<&str> = ids().collect();
        named.sort_unstable();
        made.sort_unstable();
        assert_eq!(named, made);
    }

    #[test]
    fn strength_blends_from_the_photo_to_the_full_look() {
        for id in ids() {
            let was = [180, 120, 70];
            assert_eq!(through(id, 0.0, was), was, "{id}");
            let (half, full) = (through(id, 50.0, was), through(id, 100.0, was));
            for c in 0..3 {
                let middle = (f64::from(was[c]) + f64::from(full[c])) / 2.0;
                assert!((f64::from(half[c]) - middle).abs() <= 1.0, "{id}: {was:?} {half:?} {full:?}");
            }
        }
        // ไม่รู้จัก (มาจากแอปรุ่นใหม่กว่า) = ภาพเดิม และไม่นับว่าแต่ง
        assert_eq!(through("from-the-future", 100.0, [10, 20, 30]), [10, 20, 30]);
        let unknown = Filter { id: "from-the-future".into(), amount: 80.0 };
        assert!(!unknown.is_active() && unknown.validate().is_err());
        for amount in [-1.0, 101.0, f64::NAN] {
            assert!(Filter { id: "seoul".into(), amount }.validate().is_err());
        }
    }

    #[test]
    fn robes_and_skin_keep_their_colour() {
        // สีจริงจากรูปงาน: จีวรในแดดและในอาคาร ผิวสว่าง ผิวกลาง ผิวเข้ม
        let robes = [[238, 140, 48], [214, 104, 16], [176, 84, 20]];
        let skins = [[236, 200, 178], [205, 158, 130], [150, 104, 78]];
        for e in FILTERS.iter().filter(|e| !e.id.starts_with("mono") && !["old-photo", "bleach"].contains(&e.id)) {
            for (kind, colours, most) in [("จีวร", robes, 9.0), ("ผิว", skins, 22.0)] {
                for was in colours {
                    let ((h0, c0), (h1, c1)) = (hue_and_chroma(was), hue_and_chroma(through(e.id, 80.0, was)));
                    assert!((h1 - h0).abs() <= most, "{} {kind} {was:?}: เฉด {h0:.0}° → {h1:.0}°", e.id);
                    assert!(c1 >= c0 * 0.6, "{} {kind} {was:?}: ความอิ่ม {c0:.0} → {c1:.0}", e.id);
                }
            }
        }
    }

    #[test]
    fn black_and_white_has_no_colour_left() {
        for id in ["mono-soft", "mono-bold"] {
            for was in [[238, 140, 48], [30, 90, 200], [128, 128, 128], [20, 160, 60]] {
                let [r, g, b] = through(id, 100.0, was);
                assert!(r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1, "{id} {was:?} → {r} {g} {b}");
            }
        }
    }

    #[test]
    fn the_table_matches_the_recipe_and_gradients_stay_smooth() {
        for e in &FILTERS {
            let r = (e.recipe)();
            let curves = r.base.curves_for(Profile::Display);
            let (nodes, _) = table(e);
            let (mut sum, mut worst, mut n) = (0.0, 0.0f64, 0.0);
            for i in 0..4096u32 {
                let rgb = [i * 37 % 256, i * 101 % 256, i * 197 % 256].map(|v| v as u8);
                let want = shade(&r, &curves, rgb.map(|v| f64::from(v) / 255.0));
                for (got, want) in lookup(nodes, rgb).iter().zip(want) {
                    let d = (f64::from(*got) - want.clamp(0.0, 1.0)).abs() * 255.0;
                    (sum, worst, n) = (sum + d, worst.max(d), n + 1.0);
                }
            }
            assert!(sum / n < 1.0 && worst < 16.0, "{}: ต่างเฉลี่ย {:.2} มากสุด {worst:.1} ระดับ", e.id, sum / n);
            // ไล่เทา (ท้องฟ้าหม่น ผนัง): ความสว่างไม่ย้อนกลับ และไม่กระโดดเป็นชั้น
            let ramp: Vec<f64> = (0..=255u8).map(|v| lab(through(e.id, 100.0, [v; 3]))[0]).collect();
            for (v, pair) in ramp.windows(2).enumerate() {
                assert!((-0.3..1.6).contains(&(pair[1] - pair[0])), "{}: ที่ {v} {pair:?}", e.id);
            }
        }
    }
}
