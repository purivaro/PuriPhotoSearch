//! สีพื้นฐานของ RAW ต่อรุ่นกล้อง (DECISIONS ข้อ 77 · แทนตาราง 12 เฉดของข้อ 35): เลื่อนสีของโทนตั้งต้นให้ใกล้ภาพที่ผู้ใช้ส่งออก
//! จาก Lightroom — ทำครั้งเดียวตอนล้างภาพ ก่อนการแต่งทุกอย่าง ทุกที่ที่ใช้ภาพจาก RAW จึงได้สีเดียวกัน
//!
//! ตาราง: ความสว่าง L* × เฉด × ความอิ่ม ของสีที่แสดง (โทนตั้งต้น) → ส่วนต่าง L* a* b* · ค่าหาจากรูปที่มีทั้งไฟล์ RAW และภาพที่
//! Lightroom ส่งออก ด้วย `examples/lightroom_fit.rs` — **ไม่ใช้ตัวเลขจากไฟล์โปรไฟล์ของ Adobe** (แอปนี้แจกจ่ายสาธารณะ)
//!
//! สีเทาไม่ติดสี (ส่วนต่าง a* b* ที่ความอิ่ม 0 เป็นศูนย์) · ส่วนที่เกือบขาวขึ้นไปใช้การเลื่อนของสีเดียวกันที่สว่างน้อยกว่าแล้วคูณกลับ
//! รายละเอียดเหนือระดับขาวที่เก็บไว้ให้ลดค่าแสงได้ ([`crate::raw::HEADROOM`]) จึงไม่หาย และดอกไม้สีสดที่สว่างจัดไม่กลับไปเป็นสีก่อนเลื่อน

use crate::adjust::{linear_lut_at, raw_tone, raw_tone_inverse, Adjust};
use rayon::prelude::*;
use std::sync::OnceLock;

/// จำนวนช่องของตาราง: ความสว่าง (0–100) เฉด (รอบวง) ความอิ่ม (รากที่สองของ C*/100)
pub const LIGHTS: usize = 9;
pub const HUES: usize = 16;
pub const CHROMAS: usize = 5;
pub const NODES: usize = LIGHTS * HUES * CHROMAS;

/// กล้องที่มีตาราง
const CAMERAS: [(&str, &str); 2] = [("Panasonic", "DC-S5"), ("Sony", "ILCE-7CM2")];

fn source(make: &str, model: &str) -> Option<&'static str> {
    match (make, model) {
        ("Panasonic", "DC-S5") => Some(include_str!("base_look/panasonic-dc-s5.txt")),
        ("Sony", "ILCE-7CM2") => Some(include_str!("base_look/sony-ilce-7cm2.txt")),
        _ => None,
    }
}

/// ช่องสว่างสุดของพิกเซล (ค่าที่แสดง) ที่อ่านจากตาราง — สว่างกว่านี้ใช้ค่าของสีเดียวกันที่ระดับนี้
const TOP: f64 = 0.97;
/// จุดต่อแกนของตารางสามมิติที่คิดไว้ล่วงหน้า (คิดทีละพิกเซลจากตาราง Lab ช้าเกินไปสำหรับภาพเต็มขนาด)
const GRID: usize = 33;
/// จำนวนค่าของตารางย้อนโทนตั้งต้น
const INVERSE: usize = 8192;

/// ตารางส่วนต่างสี L* a* b* ลำดับ [ความสว่าง][เฉด][ความอิ่ม]
#[derive(Clone)]
pub struct Table(pub Vec<[f64; 3]>);

impl Table {
    /// อ่านจากข้อความ: บรรทัดละช่อง ส่วนต่าง L* a* b* ×100 (บรรทัดที่ขึ้นต้นด้วย `#` = คำอธิบาย)
    pub fn parse(text: &str) -> Option<Table> {
        let nodes: Option<Vec<[f64; 3]>> = text
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let v: Vec<f64> = l.split_whitespace().filter_map(|n| n.parse::<i32>().ok()).map(f64::from).collect();
                <[f64; 3]>::try_from(v).ok().map(|v| v.map(|n| n / 100.0))
            })
            .collect();
        nodes.filter(|n| n.len() == NODES).map(Table)
    }

    /// ข้อความที่ [`Self::parse`] อ่านกลับได้
    pub fn format(&self) -> String {
        self.0.iter().map(|d| d.map(|v| format!("{}", (v * 100.0).round() as i32)).join(" ") + "\n").collect()
    }

    /// ช่องรอบสี `lab` และน้ำหนักของแต่ละช่อง (รวมได้ 1)
    pub fn weights([l, a, b]: [f64; 3]) -> [(usize, f64); 8] {
        let axis = |x: f64, n: usize| {
            let x = x.clamp(0.0, 1.0) * (n - 1) as f64;
            let i = (x as usize).min(n - 2);
            (i, x - i as f64)
        };
        let (i, fl) = axis(l / 100.0, LIGHTS);
        let (k, fc) = axis((a.hypot(b) / 100.0).sqrt(), CHROMAS);
        let h = b.atan2(a).to_degrees().rem_euclid(360.0) / 360.0 * HUES as f64;
        let (j, fh) = (h as usize % HUES, h - h.floor());
        std::array::from_fn(|n| {
            let pick = |bit: usize, f: f64| if n >> bit & 1 == 1 { f } else { 1.0 - f };
            let node = |l: usize, h: usize, c: usize| (l * HUES + h % HUES) * CHROMAS + c;
            (node(i + (n >> 2 & 1), j + (n >> 1 & 1), k + (n & 1)), pick(2, fl) * pick(1, fh) * pick(0, fc))
        })
    }

    /// สีที่แสดง (sRGB 0–1 ของโทนตั้งต้น) หลังเลื่อนตามตาราง
    pub fn shift(&self, rgb: [f64; 3]) -> [f64; 3] {
        let lab = to_lab(rgb);
        let mut out = lab;
        for (i, w) in Table::weights(lab) {
            for (o, d) in out.iter_mut().zip(self.0[i]) {
                *o += w * d;
            }
        }
        from_lab(out)
    }
}

/// sRGB (0–1) → L* a* b* (D65)
pub fn to_lab(rgb: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(crate::adjust::to_linear);
    let f = |t: f64| if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
    let x = f((0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / 0.95047);
    let y = f(0.2126729 * r + 0.7151522 * g + 0.0721750 * b);
    let z = f((0.0193339 * r + 0.1191920 * g + 0.9503041 * b) / 1.08883);
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

/// L* a* b* (D65) → sRGB หนีบใน 0–1
pub fn from_lab([l, a, b]: [f64; 3]) -> [f64; 3] {
    let f = |t: f64| if t.powi(3) > 216.0 / 24389.0 { t.powi(3) } else { (116.0 * t - 16.0) * 27.0 / 24389.0 };
    let y = (l + 16.0) / 116.0;
    let (x, y, z) = (0.95047 * f(y + a / 500.0), f(y), 1.08883 * f(y - b / 200.0));
    [
        3.2404542 * x - 1.5371385 * y - 0.4985314 * z,
        -0.9692660 * x + 1.8760108 * y + 0.0415560 * z,
        0.0556434 * x - 0.2040259 * y + 1.0572252 * z,
    ]
    .map(|v| crate::adjust::to_srgb(v.clamp(0.0, 1.0)))
}

/// สีพื้นฐานที่คิดไว้ล่วงหน้าของกล้องรุ่นหนึ่ง
pub struct Look {
    /// ค่าที่แสดงหลังเลื่อนสี ที่จุดของตารางสามมิติบนค่าที่แสดงของโทนตั้งต้น [แดง][เขียว][น้ำเงิน]
    grid: Vec<[f32; 3]>,
    /// แสงเชิงเส้น → ค่าที่แสดงของโทนตั้งต้น ([`linear_lut_at`]) และทางย้อน
    tone: Vec<f64>,
    inverse: Vec<f32>,
    /// แสงเชิงเส้นของ [`TOP`]
    top: f32,
}

impl Look {
    pub fn new(table: &Table) -> Look {
        let step = |i: usize| i as f64 / (GRID - 1) as f64;
        let grid = (0..GRID * GRID * GRID)
            .into_par_iter()
            .map(|n| table.shift([step(n / (GRID * GRID)), step(n / GRID % GRID), step(n % GRID)]).map(|v| v as f32))
            .collect();
        let [tone, _, _] = Adjust::default().linear_lut();
        let inverse = (0..INVERSE).map(|i| raw_tone_inverse(i as f64 / (INVERSE - 1) as f64) as f32).collect();
        Look { grid, tone, inverse, top: top() }
    }

    /// สีพื้นฐานของกล้องรุ่นนี้ (ชื่อตาม rawler) — ไม่มี = ใช้โทนตั้งต้นของข้อ 25 ตามเดิม
    pub fn of(make: &str, model: &str) -> Option<&'static Look> {
        static LOOKS: [OnceLock<Option<Look>>; CAMERAS.len()] = [const { OnceLock::new() }; CAMERAS.len()];
        let i = CAMERAS.iter().position(|c| *c == (make, model))?;
        LOOKS[i].get_or_init(|| Table::parse(source(make, model)?).map(|t| Look::new(&t))).as_ref()
    }

    /// เลื่อนสีของพิกเซลในแสงเชิงเส้น
    pub fn pixel(&self, px: [f32; 3]) -> [f32; 3] {
        let scale = (px[0].max(px[1]).max(px[2]) / self.top).max(1.0);
        let out = self.at(px.map(|v| linear_lut_at(&self.tone, v / scale) as f32));
        out.map(|v| {
            let x = v.clamp(0.0, 1.0) * (INVERSE - 1) as f32;
            let i = (x as usize).min(INVERSE - 2);
            let v = self.inverse[i] + (self.inverse[i + 1] - self.inverse[i]) * (x - i as f32);
            (v * scale).min(crate::raw::HEADROOM)
        })
    }

    /// อ่านตารางสามมิติแบบทรงสี่หน้า: สีเทาอยู่บนเส้นทแยงซึ่งใช้เฉพาะจุดสีเทา จึงยังเป็นสีเทาเสมอ
    fn at(&self, p: [f32; 3]) -> [f32; 3] {
        let x = p.map(|v| v.clamp(0.0, 1.0) * (GRID - 1) as f32);
        let i = x.map(|v| (v as usize).min(GRID - 2));
        let f: [f32; 3] = std::array::from_fn(|c| x[c] - i[c] as f32);
        const STEP: [usize; 3] = [GRID * GRID, GRID, 1];
        // เดินจากมุมล่างไปมุมบนทีละแกน เริ่มจากแกนที่เศษมากที่สุด
        let mut order = [0usize, 1, 2];
        order.sort_by(|a, b| f[*b].total_cmp(&f[*a]));
        let mut at = i[0] * STEP[0] + i[1] * STEP[1] + i[2];
        let mut last = 1.0;
        let mut out = [0.0f32; 3];
        let mut add = |at: usize, w: f32| {
            for (o, v) in out.iter_mut().zip(self.grid[at]) {
                *o += w * v;
            }
        };
        for c in order {
            add(at, last - f[c]);
            last = f[c];
            at += STEP[c];
        }
        add(at, last);
        out
    }

    /// ทั้งภาพ (แสงเชิงเส้น สามช่องต่อพิกเซล)
    pub fn apply(&self, rgb: &mut [f32]) {
        rgb.par_chunks_exact_mut(3).for_each(|px| px.copy_from_slice(&self.pixel([px[0], px[1], px[2]])));
    }
}

fn top() -> f32 {
    raw_tone_inverse(TOP) as f32
}

/// สีที่ใช้อ่านตารางของพิกเซลในแสงเชิงเส้น: ค่าที่แสดงของโทนตั้งต้น (เครื่องมือหาค่า)
#[doc(hidden)]
pub fn shown(px: [f32; 3]) -> [f64; 3] {
    let scale = (px[0].max(px[1]).max(px[2]) / top()).max(1.0);
    px.map(|v| raw_tone(f64::from(v / scale)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looks() -> Vec<(&'static str, &'static Look)> {
        CAMERAS.iter().map(|(make, model)| (*model, Look::of(make, model).expect(model))).collect()
    }

    #[test]
    fn only_measured_cameras_have_a_look() {
        assert_eq!(looks().len(), CAMERAS.len());
        assert!(Look::of("Panasonic", "DC-S1").is_none() && Look::of("Canon", "EOS R5").is_none());
    }

    #[test]
    fn table_text_round_trips_and_rejects_damage() {
        let table = Table((0..NODES).map(|i| [i as f64 / 100.0, -1.5, 0.25]).collect());
        assert_eq!(Table::parse(&format!("# คำอธิบาย\n{}", table.format())).unwrap().0, table.0);
        let text = table.format();
        assert!(Table::parse(text.split_once('\n').unwrap().1).is_none(), "ขาดหนึ่งบรรทัด");
        assert!(Table::parse(&text.replacen("25", "x", 1)).is_none(), "มีค่าที่ไม่ใช่ตัวเลข");
    }

    #[test]
    fn gray_stays_gray_and_keeps_its_order() {
        for (model, look) in looks() {
            let mut last = -1.0f32;
            for i in 0..=2000 {
                let v = i as f32 / 1000.0;
                let [r, g, b] = look.pixel([v; 3]);
                assert!(
                    (r - g).abs() < 2e-3 * g.max(0.05) && (b - g).abs() < 2e-3 * g.max(0.05),
                    "{model} {v}: {r} {g} {b}"
                );
                assert!(g >= last - 1e-4, "{model} {v}: มืดลงจาก {last} เป็น {g}");
                last = g;
            }
        }
    }

    #[test]
    fn headroom_above_white_is_kept_and_the_way_there_is_smooth() {
        let tone = |px: [f32; 3]| px.map(|v| raw_tone(f64::from(v)));
        for (model, look) in looks() {
            // ขาวเหนือระดับขาวยังต่างกันพอให้ลดค่าแสงแล้วได้รายละเอียดกลับมา
            for (dark, light) in [(1.0f32, 1.3f32), (1.3, 1.7)] {
                let [a, b] = [dark, light].map(|v| look.pixel([v; 3])[1]);
                assert!((b / a / (light / dark) - 1.0).abs() < 0.02, "{model}: {dark}→{a} {light}→{b}");
            }
            // ไล่ความสว่างของสีเดียวกันขึ้นไปเหนือขาว: ไม่กระโดดเป็นขั้น
            for tint in [[1.0f32, 0.72, 0.58], [0.55, 0.75, 1.0], [1.0, 0.85, 0.02]] {
                let at = |i: usize| tone(look.pixel(tint.map(|t| t * i as f32 / 1000.0)));
                for i in 20..1500 {
                    let (a, b) = (at(i - 1), at(i));
                    for c in 0..3 {
                        let step = (b[c] - a[c]).abs();
                        assert!(step < 0.02, "{model} {tint:?} {i}: ช่อง {c} กระโดด {step:.3}");
                    }
                }
            }
        }
    }

    #[test]
    fn baked_grid_matches_the_table() {
        for (make, model) in CAMERAS {
            let table = Table::parse(source(make, model).unwrap()).unwrap();
            let look = Look::new(&table);
            let (mut sum, mut worst, mut n) = (0.0, 0.0f64, 0.0);
            for i in 0..4096usize {
                // กระจายทั่วลูกบาศก์สี ไม่ตรงกับจุดของตารางสามมิติ
                let shown: [f64; 3] = [7, 11, 13].map(|k| ((i * k) as f64 * 0.618_034).fract() * 0.96);
                let baked = look.at(shown.map(|v| v as f32)).map(f64::from);
                let (a, b) = (to_lab(baked), to_lab(table.shift(shown)));
                let d = (0..3).map(|c| (a[c] - b[c]).powi(2)).sum::<f64>().sqrt();
                (sum, worst, n) = (sum + d, worst.max(d), n + 1.0);
            }
            assert!(sum / n < 0.6 && worst < 6.0, "{model}: ต่างจากตาราง {:.2} แย่สุด {worst:.1}", sum / n);
        }
    }
}
