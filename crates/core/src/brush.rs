//! แปรงของการปรับเฉพาะส่วน (DECISIONS ข้อ 46) แบบ Brush ของ Lightroom
//!
//! เส้นที่ระบายเก็บไว้ใน Mask ([`crate::masks::Mask::strokes`]) เป็นจุดบนภาพเดิม (สัดส่วน ก่อนตัด/หมุน) + รัศมี ขอบนุ่ม ความเข้ม
//! · ใช้ได้สองแบบ: Mask แปรงล้วน (บริเวณว่างแล้วระบายเอง) และแก้บริเวณของ Mask อื่น (ระบายเพิ่มส่วนที่ AI พลาด
//! ลบผนังขาวออกจากท้องฟ้า) — ทำต่อจากบริเวณหลังกลับด้าน ตามลำดับที่ระบาย
//!
//! แต่ละเส้น: ระยะถึงเส้นที่ลาก → ข้างในรัศมี × (1 − ขอบนุ่ม) เต็มที่ แล้วจางหมดที่รัศมี × ความเข้ม = `s`
//! · ระบายเพิ่ม t → t + (1 − t)·s · ลบ t → t·(1 − s) · ทั้งสองแบบเป็นเส้นตรงของ t ผลของทุกเส้นรวมกันจึงเก็บเป็น t → a·t + b
//! ต่อจุดบนภาพย่อย (ขนาดตามภาพที่สร้าง ไม่เกิน [`RASTER_EDGE`]) เฉพาะกรอบที่ระบาย แล้วอ่านแบบ bilinear

use crate::error::{AppError, Result};
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

/// เส้นได้มากสุดต่อ Mask · จุดต่อเส้น · จุดรวมต่อ Mask (ค่าที่แต่งเก็บใน DB ไม่ให้ใหญ่เกิน — ตรงกับฝั่ง UI `brushes.ts`)
pub const MAX_STROKES: usize = 300;
pub const MAX_POINTS: usize = 2000;
pub const MAX_TOTAL_POINTS: usize = 20_000;
/// รัศมีมากสุด (สัดส่วนของด้านยาวของภาพเดิม)
pub const MAX_RADIUS: f64 = 0.5;
/// ด้านยาวของภาพย่อยที่คิดเส้น — ภาพส่งออกใหญ่กว่านี้ขยายแบบ bilinear (ขอบของแปรงแข็งนุ่มลงไม่กี่พิกเซล)
const RASTER_EDGE: f64 = 2048.0;
/// เก็บจุดที่ห่างจากจุดก่อนอย่างน้อยเท่านี้ของรัศมี (ระหว่างจุดเป็นเส้นตรง — เส้นเรียบเท่าเดิม คิดเร็วขึ้น)
const SPACING: f64 = 0.5;

/// ท่อนหนึ่งของเส้น (พิกเซลของภาพย่อย) + กรอบในกรอบที่เก็บ
struct Segment {
    ax: f64,
    ay: f64,
    dx: f64,
    dy: f64,
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
}

fn full() -> f64 {
    100.0
}

fn half() -> f64 {
    50.0
}

/// เส้นที่ระบายหนึ่งเส้น
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stroke {
    /// ลบออกจากบริเวณ (ไม่ใช่ระบายเพิ่ม)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub erase: bool,
    /// รัศมี: สัดส่วนของด้านยาวของภาพเดิม
    pub radius: f64,
    /// ขอบนุ่ม 0–100
    #[serde(default = "half")]
    pub feather: f64,
    /// ความเข้ม 0–100 (Flow)
    #[serde(default = "full")]
    pub flow: f64,
    /// จุดตามเส้นที่ลาก (สัดส่วนบนภาพเดิม)
    pub points: Vec<[f64; 2]>,
}

impl Stroke {
    fn valid(&self) -> bool {
        let inside = |v: &f64| v.is_finite() && (-1.0..=2.0).contains(v);
        !self.points.is_empty()
            && self.points.len() <= MAX_POINTS
            && self.points.iter().all(|p| p.iter().all(inside))
            && self.radius.is_finite()
            && self.radius > 1e-5
            && self.radius <= MAX_RADIUS
            && self.feather.is_finite()
            && (0.0..=100.0).contains(&self.feather)
            && self.flow.is_finite()
            && self.flow > 0.0
            && self.flow <= 100.0
    }
}

pub fn validate(strokes: &[Stroke]) -> Result<()> {
    let total: usize = strokes.iter().map(|s| s.points.len()).sum();
    if strokes.len() <= MAX_STROKES && total <= MAX_TOTAL_POINTS && strokes.iter().all(Stroke::valid) {
        Ok(())
    } else {
        Err(AppError::invalid("เส้นที่ระบายด้วยแปรงไม่ถูกต้องหรือมากเกินไป"))
    }
}

/// กรอบของเส้นที่ระบายเพิ่ม (สัดส่วนบนภาพเดิม x0, y0, x1, y1 รวมรัศมี) — ส่วนที่แปรงทำให้มีน้ำหนักได้ · ไม่มีเส้นระบายเพิ่ม = None
pub fn add_bounds(strokes: &[Stroke], (sw, sh): (f64, f64)) -> Option<[f64; 4]> {
    let long = sw.max(sh).max(1.0);
    let mut b: Option<[f64; 4]> = None;
    for s in strokes.iter().filter(|s| !s.erase) {
        let (rx, ry) = (s.radius * long / sw.max(1.0), s.radius * long / sh.max(1.0));
        for p in &s.points {
            let e = [p[0] - rx, p[1] - ry, p[0] + rx, p[1] + ry];
            b = Some(b.map_or(e, |b| [b[0].min(e[0]), b[1].min(e[1]), b[2].max(e[2]), b[3].max(e[3])]));
        }
    }
    b
}

/// ผลของทุกเส้นบนภาพย่อย: น้ำหนักสุดท้าย = a·t + b · นอกกรอบที่ระบาย = t เดิม
#[derive(Clone)]
pub struct Brushed {
    /// ขนาดภาพย่อยทั้งภาพ (เท่ากับสัดส่วนของภาพเดิม)
    gw: f64,
    gh: f64,
    /// กรอบที่เก็บค่า (พิกเซลของภาพย่อย)
    x0: i64,
    y0: i64,
    w: usize,
    h: usize,
    a: Vec<f32>,
    b: Vec<f32>,
}

/// ภาพย่อยที่คิดไว้ล่าสุด (ค่าที่แต่งเปลี่ยนแต่เส้นเดิม = ไม่ต้องคิดใหม่ — เลื่อนแถบในหน้าแต่งภาพวาดใหม่ทุกครั้ง)
static CACHE: Mutex<Vec<(u64, Arc<Brushed>)>> = Mutex::new(Vec::new());
/// หน่วยความจำของภาพย่อยที่จำไว้รวมกันไม่เกินนี้ (ไบต์)
const CACHE_BYTES: usize = 160 << 20;

/// ผลของเส้นทั้งหมด (ใช้ของที่คิดไว้แล้วถ้ามี) — ไม่มีเส้นในภาพ = None · ดู [`Brushed::new`]
/// · เพิ่งระบายเส้นใหม่ = คิดแค่เส้นใหม่ต่อจากผลของเส้นก่อนหน้าที่จำไว้ · ย้อนเส้นล่าสุด = ผลเดิมที่จำไว้
pub fn brushed(strokes: &[Stroke], source: (f64, f64), long: f64) -> Option<Arc<Brushed>> {
    if strokes.is_empty() {
        return None;
    }
    let (gw, gh) = grid(source, long);
    // รหัสของเส้นแรกถึงเส้นที่ i ทุก i (ผลของเส้นชุดแรก ๆ ใช้ต่อได้)
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (gw.to_bits(), gh.to_bits()).hash(&mut hasher);
    let keys: Vec<u64> = strokes
        .iter()
        .map(|s| {
            (s.erase, s.radius.to_bits(), s.feather.to_bits(), s.flow.to_bits(), s.points.len()).hash(&mut hasher);
            s.points.iter().for_each(|p| (p[0].to_bits(), p[1].to_bits()).hash(&mut hasher));
            hasher.clone().finish()
        })
        .collect();
    let key = keys[keys.len() - 1];
    let start = {
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = cache.iter().position(|(k, _)| *k == key) {
            let hit = cache.remove(i);
            let found = hit.1.clone();
            cache.push(hit);
            return Some(found);
        }
        (1..keys.len()).rev().find_map(|n| cache.iter().find(|(k, _)| *k == keys[n - 1]).map(|(_, b)| (n, b.clone())))
    };
    let made = match start {
        Some((n, done)) => {
            let mut b = (*done).clone();
            b.add(&strokes[n..]);
            b
        }
        None => Brushed::new(strokes, source, long)?,
    };
    let made = Arc::new(made);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.push((key, made.clone()));
    while cache.len() > 1 && cache.iter().map(|(_, b)| b.bytes()).sum::<usize>() > CACHE_BYTES {
        cache.remove(0);
    }
    Some(made)
}

/// ขนาดภาพย่อยทั้งภาพ (สัดส่วนเท่าภาพเดิม · ด้านยาวเท่ากรอบภาพที่สร้าง ไม่เกิน [`RASTER_EDGE`])
fn grid(source: (f64, f64), long: f64) -> (f64, f64) {
    let (sw, sh) = (source.0.max(1.0), source.1.max(1.0));
    let k = long.clamp(16.0, RASTER_EDGE) / sw.max(sh);
    ((sw * k).round().max(1.0), (sh * k).round().max(1.0))
}

/// กรอบของเส้น (พิกเซลของภาพย่อย x0, y0, x1, y1 รวมรัศมี) ในภาพ — อยู่นอกภาพทั้งหมด = None
fn span(strokes: &[Stroke], gw: f64, gh: f64) -> Option<(i64, i64, i64, i64)> {
    let glong = gw.max(gh);
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for s in strokes {
        let r = (s.radius * glong).max(0.5) + 1.0;
        for p in &s.points {
            (x0, y0) = (x0.min(p[0] * gw - r), y0.min(p[1] * gh - r));
            (x1, y1) = (x1.max(p[0] * gw + r), y1.max(p[1] * gh + r));
        }
    }
    let (x0, y0) = (x0.floor().max(0.0) as i64, y0.floor().max(0.0) as i64);
    let (x1, y1) = (x1.ceil().min(gw) as i64, y1.ceil().min(gh) as i64);
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
}

impl Brushed {
    /// คิดเส้นทั้งหมดบนภาพย่อยของภาพเดิมขนาด `source` (พิกเซล) · `long` = ด้านยาวของกรอบภาพที่กำลังสร้าง (พิกเซล)
    /// — ไม่มีเส้นในภาพ = None
    pub fn new(strokes: &[Stroke], source: (f64, f64), long: f64) -> Option<Brushed> {
        let (gw, gh) = grid(source, long);
        let (x0, y0, x1, y1) = span(strokes, gw, gh)?;
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut out = Brushed { gw, gh, x0, y0, w, h, a: vec![1.0; w * h], b: vec![0.0; w * h] };
        for s in strokes {
            out.paint(s);
        }
        Some(out)
    }

    /// เส้นต่อจากที่คิดไว้แล้ว: ขยายกรอบที่เก็บถ้าเส้นใหม่ออกนอกกรอบ แล้วคิดเฉพาะเส้นใหม่
    fn add(&mut self, strokes: &[Stroke]) {
        if let Some((nx0, ny0, nx1, ny1)) = span(strokes, self.gw, self.gh) {
            let (x0, y0) = (self.x0.min(nx0), self.y0.min(ny0));
            let (x1, y1) = ((self.x0 + self.w as i64).max(nx1), (self.y0 + self.h as i64).max(ny1));
            let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
            if (w, h) != (self.w, self.h) {
                let (mut a, mut b) = (vec![1.0; w * h], vec![0.0; w * h]);
                let (dx, dy) = ((self.x0 - x0) as usize, (self.y0 - y0) as usize);
                for y in 0..self.h {
                    let (from, to) = (y * self.w, (y + dy) * w + dx);
                    a[to..to + self.w].copy_from_slice(&self.a[from..from + self.w]);
                    b[to..to + self.w].copy_from_slice(&self.b[from..from + self.w]);
                }
                (self.x0, self.y0, self.w, self.h, self.a, self.b) = (x0, y0, w, h, a, b);
            }
        }
        for s in strokes {
            self.paint(s);
        }
    }

    fn bytes(&self) -> usize {
        self.w * self.h * 8
    }

    /// ระยะถึงเส้น (พิกเซลของภาพย่อย) ทุกจุดในกรอบของแต่ละท่อนของเส้น แล้วรวมผลของเส้นนี้เข้า a, b · แต่ละแถวคิดคู่ขนานกัน
    fn paint(&mut self, s: &Stroke) {
        use rayon::prelude::*;
        let r = (s.radius * self.gw.max(self.gh)).max(0.5);
        let inner = r * (1.0 - s.feather / 100.0);
        let flow = (s.flow / 100.0) as f32;
        // จุดบนภาพย่อย (เฉพาะจุดที่ห่างพอ + จุดสุดท้าย — ระหว่างจุดเป็นเส้นตรง รูปร่างของเส้นไม่เปลี่ยน)
        let mut pts: Vec<(f64, f64)> = Vec::with_capacity(s.points.len());
        for (i, p) in s.points.iter().enumerate() {
            let q = (p[0] * self.gw, p[1] * self.gh);
            let last = i + 1 == s.points.len();
            match pts.last() {
                Some(&(lx, ly))
                    if !last && ((q.0 - lx).powi(2) + (q.1 - ly).powi(2)).sqrt() < (r * SPACING).max(0.5) => {}
                _ => pts.push(q),
            }
        }
        let pairs: Vec<((f64, f64), (f64, f64))> =
            if pts.len() == 1 { vec![(pts[0], pts[0])] } else { pts.windows(2).map(|p| (p[0], p[1])).collect() };
        // แต่ละท่อน: จุดเริ่ม ทิศ และกรอบในกรอบที่เก็บ
        let segments: Vec<Segment> = pairs
            .into_iter()
            .filter_map(|((ax, ay), (bx, by))| {
                let x0 = ((ax.min(bx) - r).floor() as i64 - self.x0).max(0) as usize;
                let y0 = ((ay.min(by) - r).floor() as i64 - self.y0).max(0) as usize;
                let x1 = ((ax.max(bx) + r).ceil() as i64 - self.x0).min(self.w as i64);
                let y1 = ((ay.max(by) + r).ceil() as i64 - self.y0).min(self.h as i64);
                (x1 > x0 as i64 && y1 > y0 as i64).then_some(Segment {
                    ax,
                    ay,
                    dx: bx - ax,
                    dy: by - ay,
                    x0,
                    x1: x1 as usize,
                    y0,
                    y1: y1 as usize,
                })
            })
            .collect();
        let (Some(top), Some(bottom)) = (segments.iter().map(|g| g.y0).min(), segments.iter().map(|g| g.y1).max())
        else {
            return;
        };
        let (w, ox, oy, r2) = (self.w, self.x0, self.y0, r * r);
        let (a, b) = (&mut self.a[top * w..bottom * w], &mut self.b[top * w..bottom * w]);
        a.par_chunks_mut(w).zip(b.par_chunks_mut(w)).enumerate().for_each(|(j, (arow, brow))| {
            let y = top + j;
            let py = (y as i64 + oy) as f64 + 0.5;
            let mut d2 = vec![f64::INFINITY; w];
            let (mut lo, mut hi) = (w, 0);
            for g in segments.iter().filter(|g| (g.y0..g.y1).contains(&y)) {
                let len2 = g.dx * g.dx + g.dy * g.dy;
                (lo, hi) = (lo.min(g.x0), hi.max(g.x1));
                for (x, best) in d2.iter_mut().enumerate().take(g.x1).skip(g.x0) {
                    let px = (x as i64 + ox) as f64 + 0.5;
                    let t = if len2 > 0.0 {
                        (((px - g.ax) * g.dx + (py - g.ay) * g.dy) / len2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let d = (px - g.ax - t * g.dx).powi(2) + (py - g.ay - t * g.dy).powi(2);
                    if d < *best {
                        *best = d;
                    }
                }
            }
            for x in lo..hi {
                if d2[x] >= r2 {
                    continue;
                }
                let d = d2[x].sqrt();
                let k = flow * if d <= inner { 1.0 } else { 1.0 - smoothstep(inner, r, d) } as f32;
                if k <= 0.0 {
                    continue;
                }
                arow[x] *= 1.0 - k;
                brow[x] = if s.erase { brow[x] * (1.0 - k) } else { brow[x] * (1.0 - k) + k };
            }
        });
    }

    /// น้ำหนัก `t` ที่จุด (u, v) บนภาพเดิมหลังผ่านทุกเส้น
    pub fn apply(&self, u: f64, v: f64, t: f64) -> f64 {
        let (gx, gy) = (u * self.gw - 0.5 - self.x0 as f64, v * self.gh - 0.5 - self.y0 as f64);
        if gx < -1.0 || gy < -1.0 || gx > self.w as f64 || gy > self.h as f64 {
            return t;
        }
        let (fx, fy) = (gx.floor(), gy.floor());
        let (tx, ty) = (gx - fx, gy - fy);
        let (ix, iy) = (fx as i64, fy as i64);
        let at = |x: i64, y: i64| -> (f64, f64) {
            if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
                (1.0, 0.0)
            } else {
                let i = y as usize * self.w + x as usize;
                (self.a[i] as f64, self.b[i] as f64)
            }
        };
        let (p00, p10, p01, p11) = (at(ix, iy), at(ix + 1, iy), at(ix, iy + 1), at(ix + 1, iy + 1));
        let mix =
            |a: f64, b: f64, c: f64, d: f64| (a * (1.0 - tx) + b * tx) * (1.0 - ty) + (c * (1.0 - tx) + d * tx) * ty;
        let a = mix(p00.0, p10.0, p01.0, p11.0);
        let b = mix(p00.1, p10.1, p01.1, p11.1);
        (a * t + b).clamp(0.0, 1.0)
    }
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(points: Vec<[f64; 2]>, radius: f64, erase: bool) -> Stroke {
        Stroke { erase, radius, feather: 0.0, flow: 100.0, points }
    }

    #[test]
    fn a_stroke_covers_what_was_painted_and_nothing_else() {
        // ภาพเดิม 400×200 · เส้นแนวนอนกลางภาพ รัศมี 0.05 ของด้านยาว (20 พิกเซล)
        let s = vec![stroke(vec![[0.25, 0.5], [0.75, 0.5]], 0.05, false)];
        let b = Brushed::new(&s, (400.0, 200.0), 400.0).unwrap();
        assert!(b.apply(0.5, 0.5, 0.0) > 0.99, "บนเส้น");
        assert!(b.apply(0.5, 0.5 + 15.0 / 200.0, 0.0) > 0.95, "ห่าง 15 พิกเซล ยังอยู่ในรัศมี");
        assert!(b.apply(0.5, 0.5 + 25.0 / 200.0, 0.0) < 0.01, "ห่าง 25 พิกเซล พ้นรัศมี");
        assert!(b.apply(0.9, 0.5, 0.0) < 0.01, "เลยปลายเส้น");
        assert_eq!(b.apply(0.05, 0.05, 0.3), 0.3, "นอกกรอบที่ระบาย = เท่าเดิม");
        // วงกลมจริงบนภาพที่ไม่จัตุรัส: ปลายเส้นมนเท่ากันทั้งแนวนอนและตั้ง
        let dot = Brushed::new(&[stroke(vec![[0.5, 0.5]], 0.05, false)], (400.0, 200.0), 400.0).unwrap();
        let (across, down) = (dot.apply(0.5 + 15.0 / 400.0, 0.5, 0.0), dot.apply(0.5, 0.5 + 15.0 / 200.0, 0.0));
        assert!((across - down).abs() < 0.05, "{across} {down}");
    }

    #[test]
    fn soft_edges_fade_and_low_flow_builds_up() {
        let soft = Stroke { feather: 100.0, ..stroke(vec![[0.5, 0.5]], 0.1, false) };
        let b = Brushed::new(std::slice::from_ref(&soft), (200.0, 200.0), 200.0).unwrap();
        let (mid, edge) = (b.apply(0.5 + 10.0 / 200.0, 0.5, 0.0), b.apply(0.5 + 18.0 / 200.0, 0.5, 0.0));
        assert!(mid > 0.3 && mid < 0.7 && edge < mid && edge > 0.0, "{mid} {edge}");
        // ความเข้ม 50 สองเส้นทับกัน = 75%
        let light = Stroke { flow: 50.0, ..stroke(vec![[0.5, 0.5]], 0.1, false) };
        let once = Brushed::new(std::slice::from_ref(&light), (200.0, 200.0), 200.0).unwrap().apply(0.5, 0.5, 0.0);
        let twice = Brushed::new(&[light.clone(), light], (200.0, 200.0), 200.0).unwrap().apply(0.5, 0.5, 0.0);
        assert!((once - 0.5).abs() < 0.01 && (twice - 0.75).abs() < 0.01, "{once} {twice}");
    }

    #[test]
    fn erasing_removes_from_the_area_in_order() {
        let add = stroke(vec![[0.2, 0.5], [0.8, 0.5]], 0.1, false);
        let erase = stroke(vec![[0.5, 0.5]], 0.05, true);
        let b = Brushed::new(&[add.clone(), erase.clone()], (200.0, 200.0), 200.0).unwrap();
        assert!(b.apply(0.5, 0.5, 0.0) < 0.01, "ลบตรงกลางของที่ระบาย");
        assert!(b.apply(0.3, 0.5, 0.0) > 0.99, "ส่วนอื่นของเส้นอยู่");
        // ลบจากบริเวณของ Mask อื่น (เช่น ผนังขาวที่ถูกนับเป็นฟ้า)
        assert!(b.apply(0.5, 0.5, 1.0) < 0.01);
        // ระบายทับหลังลบ = กลับมา
        let again = Brushed::new(&[add.clone(), erase, add], (200.0, 200.0), 200.0).unwrap();
        assert!(again.apply(0.5, 0.5, 0.0) > 0.99);
    }

    #[test]
    fn the_result_does_not_depend_on_how_big_the_picture_is() {
        let s = vec![Stroke { feather: 50.0, ..stroke(vec![[0.3, 0.3], [0.6, 0.7]], 0.04, false) }];
        let small = Brushed::new(&s, (3000.0, 2000.0), 600.0).unwrap();
        let big = Brushed::new(&s, (3000.0, 2000.0), 2048.0).unwrap();
        for (u, v) in [(0.45, 0.5), (0.45 + 0.03, 0.5), (0.3, 0.3), (0.8, 0.2)] {
            let (a, b) = (small.apply(u, v, 0.0), big.apply(u, v, 0.0));
            assert!((a - b).abs() < 0.08, "({u}, {v}) {a} {b}");
        }
    }

    #[test]
    fn adding_a_stroke_to_what_was_worked_out_gives_the_same_result() {
        let first = vec![stroke(vec![[0.2, 0.2], [0.4, 0.3]], 0.05, false)];
        let mut all = first.clone();
        all.push(Stroke { feather: 70.0, flow: 60.0, ..stroke(vec![[0.35, 0.3], [0.9, 0.85]], 0.08, false) });
        all.push(stroke(vec![[0.3, 0.25]], 0.03, true));
        let once = Brushed::new(&all, (300.0, 200.0), 300.0).unwrap();
        let before = brushed(&first, (300.0, 200.0), 300.0).unwrap();
        let after = brushed(&all, (300.0, 200.0), 300.0).unwrap();
        assert!(after.w > before.w && after.h > before.h, "เส้นใหม่ออกนอกกรอบเดิม");
        for (u, v) in [(0.3, 0.25), (0.2, 0.2), (0.6, 0.55), (0.9, 0.85), (0.1, 0.9), (0.38, 0.29)] {
            assert_eq!(once.apply(u, v, 0.4), after.apply(u, v, 0.4), "({u}, {v})");
        }
        // ย้อนเส้นล่าสุด = ผลเดิมที่จำไว้
        assert!(Arc::ptr_eq(&brushed(&first, (300.0, 200.0), 300.0).unwrap(), &before));
    }

    #[test]
    fn bounds_and_validation() {
        let s = vec![stroke(vec![[0.5, 0.5]], 0.1, false), stroke(vec![[0.1, 0.1]], 0.05, true)];
        let b = add_bounds(&s, (400.0, 200.0)).unwrap();
        assert!(
            (b[0] - 0.4).abs() < 1e-9
                && (b[1] - 0.3).abs() < 1e-9
                && (b[2] - 0.6).abs() < 1e-9
                && (b[3] - 0.7).abs() < 1e-9
        );
        assert!(add_bounds(&s[1..], (400.0, 200.0)).is_none(), "ลบอย่างเดียวไม่ขยายบริเวณ");
        assert!(validate(&s).is_ok());
        assert!(validate(&[stroke(vec![], 0.1, false)]).is_err());
        assert!(validate(&[stroke(vec![[0.5, 0.5]], 0.0, false)]).is_err());
        assert!(validate(&[Stroke { flow: 0.0, ..s[0].clone() }]).is_err());
        assert!(validate(&[stroke(vec![[f64::NAN, 0.5]], 0.1, false)]).is_err());
        assert!(validate(&vec![s[0].clone(); MAX_STROKES + 1]).is_err());
    }
}
