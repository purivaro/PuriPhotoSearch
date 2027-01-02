//! ปรับที่ต้องดูพิกเซลรอบข้าง (DECISIONS ข้อ 27, 36): Texture, Clarity, Dehaze และความคม (Sharpening) แบบ Lightroom
//!
//! ทำหลังขั้นต่อพิกเซลทั้งหมด บนภาพผล 8 บิต (sRGB) · ตัวอย่างสดในหน้าแต่งภาพใช้ฟังก์ชันเดียวกันนี้ ([`crate::preview`])
//! · รัศมีเป็นสัดส่วนของด้านยาวของกรอบ: ภาพตัวอย่างเล็กกับไฟล์เต็มขนาดได้ผลแบบเดียวกัน
//!
//! - **Texture / Clarity:** แยกรายละเอียดออกจาก "ฐาน" ที่ได้จาก guided filter (เบลอแบบรักษาขอบ — ขอบชัดไม่เกิดรัศมีรอบวัตถุ)
//!   แล้วเพิ่ม/ลดรายละเอียดของความสว่าง · Texture รัศมีเล็ก (ผิว เนื้อผ้า) · Clarity รัศมีใหญ่ เน้นช่วงกลาง (มิติของภาพ) ·
//!   ค่าลบ = เข้าหาฐาน (นุ่ม ผิวเนียน)
//! - **Dehaze:** dark channel prior (He et al. 2009) แบบย่อ — สีของหมอกจากส่วนที่ dark channel สูงสุด · ความโปร่งคิดทีละบล็อก
//!   แล้วให้ guided filter ทำตามขอบของภาพ · ค่าลบ = เติมหมอก
//!
//! guided filter คิดที่ความละเอียดต่ำแล้วขยายสัมประสิทธิ์กลับ (fast guided filter, He & Sun 2015) — ภาพเต็มขนาดใช้หน่วยความจำ
//! เพิ่มแค่ค่าความสว่างหนึ่งชุด · แบ่งแถว/คอลัมน์/แถวของบล็อกให้ทุกแกน โดยแต่ละค่าบวกตามลำดับเดิม ผลจึงเท่ากับแกนเดียวทุกบิต

use crate::adjust::Adjust;
use rayon::prelude::*;

/// รัศมีเป็นสัดส่วนของด้านยาว และค่า ε ของ guided filter (ความต่างที่ถือเป็น "ขอบ" ที่ต้องรักษา — ยกกำลังสอง)
const TEXTURE_RADIUS: f64 = 0.0035;
const TEXTURE_EPS: f64 = 0.004;
const CLARITY_RADIUS: f64 = 0.015;
const CLARITY_EPS: f64 = 0.02;
/// ขนาดบล็อกของ dark channel (สัดส่วนของด้านยาว)
const DEHAZE_BLOCK: f64 = 0.01;
const DEHAZE_EPS: f64 = 0.001;
/// ความโปร่งต่ำสุด (กันส่วนที่มืดมากถูกขยายจนแตก)
const MIN_TRANSMISSION: f64 = 0.1;
/// ด้านยาวของภาพเต็มที่รัศมีของความคมอ้างถึง (พิกเซล) — รัศมี 1 = 1/6000 ของด้านยาวของกรอบ: ไฟล์เต็มขนาดได้รัศมีตามที่ตั้ง
/// ภาพย่อได้รัศมีเล็กลงตามส่วน (เห็นผลน้อย เหมือน Lightroom ที่ต้องขยาย 1:1 ถึงเห็นความคม)
const SHARPEN_REFERENCE_LONG: f64 = 6000.0;
/// รัศมีที่เล็กกว่านี้ (พิกเซลของภาพที่ทำ) แทบไม่เห็นผล — ข้ามไป
const SHARPEN_MIN_RADIUS: f64 = 0.25;

/// มีขั้นที่ต้องดูพิกเซลรอบข้าง
pub fn is_active(a: &Adjust) -> bool {
    a.texture != 0.0 || a.clarity != 0.0 || a.dehaze != 0.0 || a.sharpen.is_active()
}

/// ระยะ (พิกเซล) ที่พิกเซลรอบ ๆ มีผลต่อพิกเซลหนึ่งเมื่อใช้ค่าของ `a` — ช่องขยาย 100% (DECISIONS ข้อ 49) วาดเผื่อขอบเท่านี้
/// · None = ต้องใช้ทั้งภาพ (Dehaze หาสีของหมอกจากทั้งภาพ)
pub(crate) fn reach(a: &Adjust, long: f64) -> Option<usize> {
    if a.dehaze != 0.0 {
        return None;
    }
    // guided filter: เฉลี่ยกล่องรัศมี r สองรอบที่ความละเอียด 1/s แล้วขยายกลับ — เผื่อ 3r
    let guided = |fraction: f64| 3 * radius(fraction, long) + 4;
    let mut px = 0;
    if a.texture != 0.0 {
        px = px.max(guided(TEXTURE_RADIUS));
    }
    if a.clarity != 0.0 {
        px = px.max(guided(CLARITY_RADIUS));
    }
    if a.sharpen.is_active() {
        // เกาส์เซียน σ แล้วเกาส์เซียน 2σ ของส่วนต่าง: 3σ + 6σ
        px += (a.sharpen.radius * long / SHARPEN_REFERENCE_LONG * 9.0).ceil() as usize + 2;
    }
    Some(px)
}

/// ขนาดบล็อก (พิกเซล) ที่ Texture/Clarity ของ `a` ย่อภาพก่อนคิด นับจากมุมซ้ายบน — ส่วนของภาพที่เริ่มตรงขอบบล็อก
/// ได้ผลเท่ากับคิดทั้งภาพทุกบิต (ช่องขยาย 100% เลื่อนจุดเริ่มของส่วนที่วาดให้ตรง)
pub(crate) fn grid(a: &Adjust, long: f64) -> usize {
    let block = |on: bool, fraction: f64| if on { (radius(fraction, long) / 4).max(1) } else { 1 };
    let (t, c) = (block(a.texture != 0.0, TEXTURE_RADIUS), block(a.clarity != 0.0, CLARITY_RADIUS));
    // ตัวคูณร่วม: ตรงขอบบล็อกของทั้งสอง
    if c % t == 0 {
        c
    } else {
        t * c
    }
}

/// ปรับในที่: `px` พิกเซลละ `stride` ไบต์ (3 = RGB, 4 = RGBA — ช่องที่สี่ไม่แตะ) · `long` = ด้านยาวของกรอบก่อนตัดเป็นพิกเซลของ `px`
/// ([`crate::edit::Geometry::frame_long`] — ภาพที่ไม่ได้ตัดคือด้านยาวของ `px`)
///
/// คิดด้วย f64 และเก็บค่ากลางทางเป็น f32 (DECISIONS ข้อ 29)
pub fn apply(px: &mut [u8], width: usize, height: usize, stride: usize, long: f64, a: &Adjust) {
    if width == 0 || height == 0 || px.len() < width * height * stride {
        return;
    }
    if a.dehaze != 0.0 {
        dehaze(px, width, height, stride, long, a.dehaze / 100.0);
    }
    if a.texture != 0.0 || a.clarity != 0.0 {
        detail(px, width, height, stride, long, a.texture / 100.0, a.clarity / 100.0);
    }
    if a.sharpen.is_active() {
        sharpen(px, width, height, stride, long, &a.sharpen);
    }
}

/// เกาส์เซียนแยกแกน (แถวแล้วคอลัมน์) — ขอบใช้ค่าที่ขอบ · คิดคู่ขนานทีละแถว ผลเท่าเดิมทุกบิต
fn gaussian(src: &[f32], w: usize, h: usize, sigma: f64) -> Vec<f32> {
    let r = (sigma * 3.0).ceil().max(1.0) as isize;
    let kernel: Vec<f64> = (-r..=r).map(|i| (-((i * i) as f64) / (2.0 * sigma * sigma)).exp()).collect();
    let total: f64 = kernel.iter().sum();
    let kernel: Vec<f64> = kernel.iter().map(|k| k / total).collect();
    let pass = |src: &[f32], w: usize, h: usize| -> Vec<f32> {
        let mut out = vec![0.0f32; w * h];
        out.par_chunks_mut(w).enumerate().for_each(|(y, line)| {
            let row = &src[y * w..y * w + w];
            for (x, o) in line.iter_mut().enumerate() {
                let mut s = 0.0f64;
                for (k, weight) in kernel.iter().enumerate() {
                    let xx = (x as isize + k as isize - r).clamp(0, w as isize - 1) as usize;
                    s += weight * row[xx] as f64;
                }
                *o = s as f32;
            }
        });
        out
    };
    let rows = pass(src, w, h);
    let cols = pass(&transpose(&rows, w, h), h, w);
    transpose(&cols, h, w)
}

/// ความคม: unsharp mask บนความสว่าง · Detail ต่ำ = กดค่าที่ต่างมาก (ขอบแรง) ไม่ให้เกิดเส้นขาว/ดำรอบวัตถุ ·
/// Masking = คมเฉพาะที่มีขอบ (วัดจากความต่างเฉลี่ยรอบ ๆ)
fn sharpen(px: &mut [u8], w: usize, h: usize, stride: usize, long: f64, s: &crate::adjust::Sharpen) {
    let sigma = s.radius * long / SHARPEN_REFERENCE_LONG;
    if sigma < SHARPEN_MIN_RADIUS {
        return;
    }
    let y: Vec<f32> = px[..w * h * stride].par_chunks_exact(stride).map(|p| luma(p) as f32).collect();
    let blurred = gaussian(&y, w, h, sigma);
    // ขนาดของความต่างที่ยังเพิ่มเต็มที่ — Detail 0 ≈ 0.02 (รายละเอียดเล็กเท่านั้น) · Detail 100 ≈ 0.22 (ทุกขอบ แบบ USM ทั่วไป)
    let knee = 0.02 + 0.2 * s.detail / 100.0;
    let edges = (s.masking > 0.0).then(|| {
        let diff: Vec<f32> = y.iter().zip(&blurred).map(|(a, b)| (a - b).abs()).collect();
        gaussian(&diff, w, h, sigma * 2.0)
    });
    let threshold = 0.03 * s.masking / 100.0;
    let strength = s.amount / 100.0 * 1.5;
    px[..w * h * stride].par_chunks_mut(w * stride).enumerate().for_each(|(row, line)| {
        for col in 0..w {
            let i = row * w + col;
            let high = (y[i] - blurred[i]) as f64;
            let high = high / (1.0 + high.abs() / knee);
            let mask = match &edges {
                Some(e) if threshold > 0.0 => ((e[i] as f64 - threshold) / threshold + 1.0).clamp(0.0, 1.0),
                _ => 1.0,
            };
            let delta = strength * high * mask;
            for v in &mut line[col * stride..col * stride + 3] {
                *v = to_u8(*v as f64 / 255.0 + delta);
            }
        }
    });
}

fn luma(p: &[u8]) -> f64 {
    (0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64) / 255.0
}

fn to_u8(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn radius(fraction: f64, long: f64) -> usize {
    (fraction * long).round().max(1.0) as usize
}

/// ค่าเฉลี่ยตามแถวในหน้าต่าง 2r+1 — ที่ขอบนับเฉพาะค่าที่อยู่ในแถว · แถวละ `w` ค่า (คิดคู่ขนานทีละแถว)
fn row_means(src: &[f32], w: usize, r: usize) -> Vec<f32> {
    let mut out = vec![0f32; src.len()];
    out.par_chunks_mut(w).zip(src.par_chunks(w)).for_each_init(
        || vec![0f64; w + 1],
        |prefix, (dst, line)| {
            for x in 0..w {
                prefix[x + 1] = prefix[x] + line[x] as f64;
            }
            for (x, v) in dst.iter_mut().enumerate() {
                let (a, b) = (x.saturating_sub(r), (x + r + 1).min(w));
                *v = ((prefix[b] - prefix[a]) / (b - a) as f64) as f32;
            }
        },
    );
    out
}

/// สลับแถวกับคอลัมน์ (ภาพ w×h → h×w)
fn transpose(src: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0f32; w * h];
    out.par_chunks_mut(h).enumerate().for_each(|(x, col)| {
        for (y, v) in col.iter_mut().enumerate() {
            *v = src[y * w + x];
        }
    });
    out
}

/// ค่าเฉลี่ยในหน้าต่าง (2r+1)×(2r+1) — ที่ขอบภาพนับเฉพาะพิกเซลที่อยู่ในภาพ (แถวก่อน แล้วคอลัมน์ บนภาพที่สลับแถว/คอลัมน์)
pub(crate) fn box_mean(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let rows = row_means(src, w, r);
    let cols = row_means(&transpose(&rows, w, h), h, r);
    transpose(&cols, h, w)
}

/// ย่อด้วยค่าเฉลี่ยของบล็อก s×s (บล็อกท้ายแถว/คอลัมน์อาจเล็กกว่า) — แต่ละบล็อกบวกตามแถวแล้วคอลัมน์เหมือนเดิม
fn shrink(src: &[f32], w: usize, h: usize, s: usize) -> (Vec<f32>, usize, usize) {
    if s <= 1 {
        return (src.to_vec(), w, h);
    }
    let (wl, hl) = (w.div_ceil(s), h.div_ceil(s));
    let mut out = vec![0f32; wl * hl];
    out.par_chunks_mut(wl).enumerate().for_each(|(by, dst)| {
        let mut sum = vec![0f64; wl];
        let mut n = vec![0u32; wl];
        for y in by * s..((by + 1) * s).min(h) {
            for x in 0..w {
                sum[x / s] += src[y * w + x] as f64;
                n[x / s] += 1;
            }
        }
        for (k, v) in dst.iter_mut().enumerate() {
            *v = (sum[k] / n[k] as f64) as f32;
        }
    });
    (out, wl, hl)
}

/// สัมประสิทธิ์ของ guided filter ที่ความละเอียดต่ำ: ค่าผลที่พิกเซลเต็มขนาด = a·guide + b (a, b ขยายแบบ bilinear)
struct Coeffs {
    a: Vec<f32>,
    b: Vec<f32>,
    w: usize,
    h: usize,
    /// พิกเซลเต็มขนาดต่อหนึ่งพิกเซลของความละเอียดต่ำ
    s: usize,
}

/// guided filter (He et al.): `input` ตามขอบของ `guide` — สองภาพขนาด w×h เท่ากัน
fn guided(guide: &[f32], input: &[f32], w: usize, h: usize, r: usize, eps: f64, s: usize) -> Coeffs {
    let mean_i = box_mean(guide, w, h, r);
    let mean_p = box_mean(input, w, h, r);
    let ip: Vec<f32> = guide.par_iter().zip(input).map(|(i, p)| (*i as f64 * *p as f64) as f32).collect();
    let ii: Vec<f32> = guide.par_iter().map(|i| (*i as f64 * *i as f64) as f32).collect();
    let (mean_ip, mean_ii) = (box_mean(&ip, w, h, r), box_mean(&ii, w, h, r));
    let (a, b): (Vec<f32>, Vec<f32>) = (0..w * h)
        .into_par_iter()
        .map(|k| {
            let (mi, mp) = (mean_i[k] as f64, mean_p[k] as f64);
            let cov = mean_ip[k] as f64 - mi * mp;
            let var = mean_ii[k] as f64 - mi * mi;
            let a = (cov / (var + eps)) as f32;
            (a, (mp - a as f64 * mi) as f32)
        })
        .unzip();
    Coeffs { a: box_mean(&a, w, h, r), b: box_mean(&b, w, h, r), w, h, s }
}

impl Coeffs {
    /// a, b ที่พิกเซล (x, y) ของภาพเต็มขนาด
    fn at(&self, x: usize, y: usize) -> (f64, f64) {
        let s = self.s as f64;
        let fx = ((x as f64 + 0.5) / s - 0.5).clamp(0.0, (self.w - 1) as f64);
        let fy = ((y as f64 + 0.5) / s - 0.5).clamp(0.0, (self.h - 1) as f64);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = (fx - x0 as f64, fy - y0 as f64);
        let lerp = |v: &[f32]| {
            let top = v[y0 * self.w + x0] as f64 * (1.0 - tx) + v[y0 * self.w + x1] as f64 * tx;
            let bottom = v[y1 * self.w + x0] as f64 * (1.0 - tx) + v[y1 * self.w + x1] as f64 * tx;
            top * (1.0 - ty) + bottom * ty
        };
        (lerp(&self.a), lerp(&self.b))
    }
}

/// guided filter ของความสว่างกับตัวเอง (เบลอแบบรักษาขอบ) ที่รัศมี `fraction` ของด้านยาว — คิดที่ความละเอียด 1/s
fn smooth(y: &[f32], w: usize, h: usize, long: f64, fraction: f64, eps: f64) -> Coeffs {
    let r = radius(fraction, long);
    // ขนาดบล็อกเดียวกับ [`grid`]
    let s = (r / 4).max(1);
    let (low, wl, hl) = shrink(y, w, h, s);
    let rl = ((r as f64 / s as f64).round() as usize).max(1);
    guided(&low, &low, wl, hl, rl, eps, s)
}

/// ฐานแบบรักษาขอบของความสว่าง `y` (ขนาด w×h) ที่รัศมี `r` พิกเซล — fast guided filter ของ [`smooth`] ที่ค่ารัศมีกำหนดเอง
/// (รีทัชใบหน้าใช้รัศมีตามขนาดของแต่ละหน้า)
pub(crate) fn edge_preserving(y: &[f32], w: usize, h: usize, r: usize, eps: f64) -> Vec<f32> {
    follow_edges(y, y, w, h, r, eps)
}

/// `input` ที่เบลอแล้วตามขอบของ `guide` (สองภาพขนาด w×h เท่ากัน) — น้ำหนักของบริเวณที่ขอบตรงกับขอบในภาพ
pub(crate) fn follow_edges(guide: &[f32], input: &[f32], w: usize, h: usize, r: usize, eps: f64) -> Vec<f32> {
    let r = r.max(1);
    let s = (r / 4).max(1);
    let (low, wl, hl) = shrink(guide, w, h, s);
    let rl = ((r as f64 / s as f64).round() as usize).max(1);
    let c = if std::ptr::eq(guide, input) {
        guided(&low, &low, wl, hl, rl, eps, s)
    } else {
        guided(&low, &shrink(input, w, h, s).0, wl, hl, rl, eps, s)
    };
    let mut out = vec![0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(row, line)| {
        for (col, v) in line.iter_mut().enumerate() {
            let (a, b) = c.at(col, row);
            *v = (a * guide[row * w + col] as f64 + b) as f32;
        }
    });
    out
}

/// Texture / Clarity: ความสว่าง + k·(ความสว่าง − ฐาน) · Clarity คูณน้ำหนักช่วงกลาง (0 ที่ดำ/ขาวสุด)
fn detail(px: &mut [u8], w: usize, h: usize, stride: usize, long: f64, texture: f64, clarity: f64) {
    let y: Vec<f32> = px[..w * h * stride].par_chunks_exact(stride).map(|p| luma(p) as f32).collect();
    let tex = (texture != 0.0).then(|| smooth(&y, w, h, long, TEXTURE_RADIUS, TEXTURE_EPS));
    let cla = (clarity != 0.0).then(|| smooth(&y, w, h, long, CLARITY_RADIUS, CLARITY_EPS));
    px[..w * h * stride].par_chunks_mut(w * stride).enumerate().for_each(|(row, line)| {
        for col in 0..w {
            let l = y[row * w + col] as f64;
            let mut delta = 0.0;
            if let Some(c) = &tex {
                let (a, b) = c.at(col, row);
                delta += texture * (l - (a * l + b));
            }
            if let Some(c) = &cla {
                let (a, b) = c.at(col, row);
                let mid = 1.0 - (2.0 * l - 1.0) * (2.0 * l - 1.0);
                delta += clarity * (l - (a * l + b)) * mid;
            }
            for v in &mut line[col * stride..col * stride + 3] {
                *v = to_u8(*v as f64 / 255.0 + delta);
            }
        }
    });
}

/// Dehaze: ค่าบวก = J = (I − A)/t + A · ค่าลบ = เข้าหาสีของหมอก
fn dehaze(px: &mut [u8], w: usize, h: usize, stride: usize, long: f64, amount: f64) {
    let s = radius(DEHAZE_BLOCK, long);
    let (wl, hl) = (w.div_ceil(s), h.div_ceil(s));
    // ต่อบล็อก: ค่าต่ำสุดของ min(R,G,B) · ค่าเฉลี่ยของสีและความสว่าง
    // แต่ละแถวของบล็อกคิดคู่ขนานกัน — ในบล็อกบวกตามแถวแล้วคอลัมน์เหมือนเดิม
    type Block = (f32, [f64; 4], u32);
    let blocks: Vec<Block> = (0..hl)
        .into_par_iter()
        .flat_map_iter(|by| {
            let src: &[u8] = px;
            let mut line: Vec<Block> = vec![(1.0, [0.0; 4], 0); wl];
            for row in by * s..((by + 1) * s).min(h) {
                for col in 0..w {
                    let p = &src[(row * w + col) * stride..];
                    let (dark, sum, n) = &mut line[col / s];
                    *dark = (*dark as f64).min(p[0].min(p[1]).min(p[2]) as f64 / 255.0) as f32;
                    for c in 0..3 {
                        sum[c] += p[c] as f64 / 255.0;
                    }
                    sum[3] += luma(p) as f32 as f64;
                    *n += 1;
                }
            }
            line
        })
        .collect();
    let dark: Vec<f32> = blocks.iter().map(|b| b.0).collect();
    let sum: Vec<[f64; 4]> = blocks.iter().map(|b| b.1).collect();
    let n: Vec<u32> = blocks.iter().map(|b| b.2).collect();
    let mean = |k: usize, c: usize| sum[k][c] / n[k] as f64;
    // สีของหมอก: ค่าเฉลี่ยของ 1% ของบล็อกที่ dark channel สูงสุด (เท่ากันเรียงตามตำแหน่ง)
    let mut order: Vec<usize> = (0..wl * hl).collect();
    order.sort_by(|a, b| dark[*b].total_cmp(&dark[*a]));
    let top = (wl * hl / 100).max(1);
    let mut air = [0f64; 3];
    for &k in &order[..top] {
        for (c, v) in air.iter_mut().enumerate() {
            *v += mean(k, c);
        }
    }
    let air = air.map(|v| (v / top as f64).max(0.05));
    if amount < 0.0 {
        let t = -amount * 0.5;
        px[..w * h * stride].par_chunks_exact_mut(stride).for_each(|p| {
            for (c, a) in air.iter().enumerate() {
                let v = p[c] as f64 / 255.0;
                p[c] = to_u8(v + (a - v) * t);
            }
        });
        return;
    }
    // dark channel ของภาพที่หารด้วยสีของหมอก: ต่ำสุดในบล็อก แล้วต่ำสุดในบล็อกข้าง ๆ (3×3)
    let norm: Vec<f32> = (0..hl)
        .into_par_iter()
        .flat_map_iter(|by| {
            let src: &[u8] = px;
            let mut line = vec![f32::MAX; wl];
            for row in by * s..((by + 1) * s).min(h) {
                for col in 0..w {
                    let p = &src[(row * w + col) * stride..];
                    let m = (0..3).map(|c| p[c] as f64 / 255.0 / air[c]).fold(f64::MAX, f64::min);
                    line[col / s] = (line[col / s] as f64).min(m) as f32;
                }
            }
            line
        })
        .collect();
    let mut spread = vec![0f32; wl * hl];
    for row in 0..hl {
        for col in 0..wl {
            let mut m = f32::MAX;
            for dy in row.saturating_sub(1)..(row + 2).min(hl) {
                for dx in col.saturating_sub(1)..(col + 2).min(wl) {
                    m = m.min(norm[dy * wl + dx]);
                }
            }
            spread[row * wl + col] = m;
        }
    }
    let omega = 0.95 * amount;
    let t_low: Vec<f32> = spread.iter().map(|d| (1.0 - omega * *d as f64) as f32).collect();
    let y_low: Vec<f32> = (0..wl * hl).map(|k| mean(k, 3) as f32).collect();
    let coeffs = guided(&y_low, &t_low, wl, hl, 2, DEHAZE_EPS, s);
    px[..w * h * stride].par_chunks_mut(w * stride).enumerate().for_each(|(row, line)| {
        for col in 0..w {
            let p = &mut line[col * stride..col * stride + 3];
            let l = luma(p);
            let (a, b) = coeffs.at(col, row);
            let t = (a * l + b).clamp(MIN_TRANSMISSION, 1.0);
            for (c, air_c) in air.iter().enumerate() {
                let v = p[c] as f64 / 255.0;
                p[c] = to_u8((v - air_c) / t + air_c);
            }
        }
    });
}

/// ภาพทดสอบ (คิดด้วยจำนวนเต็มล้วน): ไล่สี + ลายตาราง + จุดละเอียด · RGB
#[doc(hidden)]
pub fn test_image(w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            out.push(((x * 37 + y * 11) % 200 + 30) as u8);
            out.push((((x / 6 + y / 4) % 2) * 120 + 60 + (x * y % 7) * 3) as u8);
            out.push((40 + x * 4 + (y % 5) * 6) as u8);
        }
    }
    out
}

/// ตำแหน่งที่เทียบใน [`LOCAL_EXPECTED`]
#[doc(hidden)]
pub const LOCAL_SAMPLES: [(usize, usize); 5] = [(0, 0), (5, 5), (20, 10), (40, 25), (47, 31)];

/// ค่าอ้างอิงตายตัว: ภาพ [`test_image`] 48×32 ปรับ [Texture, Clarity, Dehaze] แล้วอ่านพิกเซลที่ [`LOCAL_SAMPLES`]
#[doc(hidden)]
pub const LOCAL_EXPECTED: [([f64; 3], [[u8; 3]; 5]); 7] = [
    ([-60.0, 0.0, 0.0], [[35, 65, 45], [68, 190, 58], [80, 192, 120], [184, 77, 199], [110, 63, 234]]),
    ([0.0, 50.0, 0.0], [[27, 57, 37], [75, 197, 65], [81, 193, 121], [185, 78, 200], [110, 63, 234]]),
    ([0.0, 0.0, 40.0], [[17, 50, 27], [58, 192, 47], [67, 192, 110], [183, 67, 198], [101, 52, 235]]),
    ([0.0, 0.0, -30.0], [[57, 80, 67], [91, 192, 84], [100, 192, 135], [189, 96, 203], [125, 83, 232]]),
    ([40.0, -30.0, 0.0], [[29, 59, 39], [68, 190, 58], [79, 191, 119], [186, 79, 201], [110, 63, 234]]),
    // ค่าสุดขอบที่เทสต์สุ่มเคยจับได้ว่าตัวอย่างสด (TS เดิม) ต่าง 2 ระดับ ก่อนคิดด้วย f64 (DECISIONS ข้อ 29)
    ([33.0, 100.0, -100.0], [[114, 122, 125], [150, 204, 151], [147, 196, 173], [197, 136, 210], [160, 129, 228]]),
    ([100.0, -58.0, 100.0], [[0, 28, 0], [33, 187, 18], [42, 190, 90], [180, 47, 196], [85, 30, 237]]),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn sharpened(px: &[u8], w: usize, h: usize, sharpen: crate::adjust::Sharpen) -> Vec<u8> {
        let a = Adjust { sharpen, ..Default::default() };
        let mut out = px.to_vec();
        // ด้านยาว 6000 = รัศมีเป็นพิกเซลของภาพทดสอบตรง ๆ
        apply(&mut out, w, h, 3, SHARPEN_REFERENCE_LONG, &a);
        out
    }

    #[test]
    fn sharpening_lifts_the_contrast_at_an_edge_and_leaves_flat_areas() {
        let (w, h) = (32, 6);
        let px: Vec<u8> = (0..w * h).flat_map(|i| if i % w < 16 { [80u8; 3] } else { [160u8; 3] }).collect();
        let s = crate::adjust::Sharpen { amount: 100.0, radius: 1.0, detail: 100.0, masking: 0.0 };
        let out = sharpened(&px, w, h, s);
        let at = |x: usize| out[(2 * w + x) * 3];
        assert!(at(15) < 80 && at(16) > 160, "ขอบเข้มขึ้นทั้งสองฝั่ง ({}, {})", at(15), at(16));
        assert_eq!((at(2), at(29)), (80, 160), "ไกลจากขอบไม่เปลี่ยน");
        // ไม่ทำ = ภาพเดิม · พื้นเรียบไม่เปลี่ยน
        assert_eq!(sharpened(&px, w, h, crate::adjust::Sharpen::default()), px);
        let flat = vec![120u8; w * h * 3];
        assert_eq!(sharpened(&flat, w, h, s), flat);
    }

    #[test]
    fn low_detail_tames_halos_and_masking_spares_soft_texture() {
        let (w, h) = (32, 6);
        let edge: Vec<u8> = (0..w * h).flat_map(|i| if i % w < 16 { [40u8; 3] } else { [220u8; 3] }).collect();
        let s = |detail, masking| crate::adjust::Sharpen { amount: 100.0, radius: 1.0, detail, masking };
        let overshoot = |out: &[u8]| 40 - out[(2 * w + 15) * 3] as i32;
        assert!(
            overshoot(&sharpened(&edge, w, h, s(0.0, 0.0))) < overshoot(&sharpened(&edge, w, h, s(100.0, 0.0))),
            "Detail ต่ำ ขอบแรงเกินน้อยกว่า"
        );
        // ลายจาง ๆ (ต่างกัน 4 ระดับ) — Masking สูงไม่ทำให้คม
        let soft: Vec<u8> = (0..w * h).flat_map(|i| if (i % w) % 2 == 0 { [118u8; 3] } else { [122u8; 3] }).collect();
        let change = |out: &[u8]| out.iter().zip(&soft).map(|(a, b)| (*a as i32 - *b as i32).abs()).sum::<i32>();
        assert!(change(&sharpened(&soft, w, h, s(25.0, 100.0))) < change(&sharpened(&soft, w, h, s(25.0, 0.0))));
    }

    fn adjust(texture: f64, clarity: f64, dehaze: f64) -> Adjust {
        Adjust { texture, clarity, dehaze, ..Default::default() }
    }

    fn run(a: &Adjust) -> Vec<u8> {
        let mut px = test_image(48, 32);
        apply(&mut px, 48, 32, 3, 48.0, a);
        px
    }

    #[test]
    fn texture_smooths_or_sharpens_fine_detail_but_keeps_strong_edges() {
        // ไล่ระดับเรียบ + เม็ดละเอียด ±6 ระดับ (แบบผิว) + ขอบชัดกลางภาพ
        let (w, h) = (96, 64);
        let base = |x: usize| 70.0 + 60.0 * x as f32 / w as f32 + if x >= w / 2 { 80.0 } else { 0.0 };
        let mut px = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let v = (base(x) + ((x * 31 + y * 17) % 13) as f32 - 6.0).round() as u8;
                px.extend([v, v, v]);
            }
        }
        let grain = |px: &[u8]| {
            let d: Vec<f64> = (8..56)
                .flat_map(|y| (8..40).map(move |x| (x, y)))
                .map(|(x, y)| px[(y * w + x) * 3] as f64 - base(x) as f64)
                .collect();
            let m = d.iter().sum::<f64>() / d.len() as f64;
            d.iter().map(|v| (v - m).powi(2)).sum::<f64>() / d.len() as f64
        };
        let run = |t: f64| {
            let mut out = px.clone();
            apply(&mut out, w, h, 3, 1000.0, &adjust(t, 0.0, 0.0));
            out
        };
        let (plain, soft, sharp) = (grain(&px), grain(&run(-100.0)), grain(&run(100.0)));
        assert!(soft < plain * 0.4 && sharp > plain * 1.8, "ผิวเนียนลง / คมขึ้น: {plain} → {soft}, {sharp}");
        // ขอบชัด (ต่างกัน 80 ระดับ) ยังคมอยู่: ไม่ถูกเบลอเป็นทางลาด
        let soft_px = run(-100.0);
        let jump = soft_px[(32 * w + w / 2) * 3] as i32 - soft_px[(32 * w + w / 2 - 1) * 3] as i32;
        assert!(jump > 60, "ขอบชัดไม่หาย: {jump}");
    }

    #[test]
    fn clarity_and_dehaze_change_contrast_in_the_right_direction() {
        let std = |px: &[u8]| {
            let l: Vec<f64> = px.chunks(3).map(luma).collect();
            let m = l.iter().sum::<f64>() / l.len() as f64;
            (l.iter().map(|x| (x - m).powi(2)).sum::<f64>() / l.len() as f64).sqrt()
        };
        let plain = test_image(48, 32);
        assert!(std(&run(&adjust(0.0, 100.0, 0.0))) > std(&plain), "Clarity บวก = มิติมากขึ้น");
        assert!(std(&run(&adjust(0.0, -100.0, 0.0))) < std(&plain), "Clarity ลบ = นุ่มลง");
        assert!(std(&run(&adjust(0.0, 0.0, 60.0))) > std(&plain), "Dehaze บวก = ใสขึ้น");
        assert!(std(&run(&adjust(0.0, 0.0, -60.0))) < std(&plain), "Dehaze ลบ = หมอกมากขึ้น");
        assert_eq!(run(&adjust(0.0, 0.0, 0.0)), plain, "ไม่ปรับ = ภาพเดิม");
    }

    #[test]
    fn matches_the_shared_reference_values() {
        for (amounts, expected) in LOCAL_EXPECTED {
            let px = run(&adjust(amounts[0], amounts[1], amounts[2]));
            let got =
                LOCAL_SAMPLES.map(|(x, y)| [px[(y * 48 + x) * 3], px[(y * 48 + x) * 3 + 1], px[(y * 48 + x) * 3 + 2]]);
            assert_eq!(got, expected, "{amounts:?}");
        }
    }
}
