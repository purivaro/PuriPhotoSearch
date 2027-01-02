//! แต่งหน้าด้วยจุดบนใบหน้า (DECISIONS ข้อ 98): ลบสิวฝ้า สีผิวเสมอ ลดความมัน ผิวกระจ่าง ใต้ตาสว่าง ตาใส ฟันขาว
//!
//! - ทำต่อจากผิวเนียน ก่อนการปรับเฉพาะส่วนและฟิลเตอร์ ทีละหน้า ด้วยแถบของหน้านั้น ([`Retouch::look_of`])
//! - **จุดบอกว่าอยู่ตรงไหน สีบอกว่าใช่ไหม:** ทุกบริเวณจากจุด ([`crate::face_shape`]) คูณกับสีที่ควรเป็นของส่วนนั้นเสมอ — แว่นกันแดด
//!   ตาหลับ ปากปิด มือบังปาก จึงไม่ถูกทาสี · หน้าที่หาจุดไม่ได้ (หันข้าง ก้มมาก) เครื่องมือของผิวยังทำงานจากกรอบและสีผิว ส่วนตากับฟันไม่ทำ
//! - ความยาวทุกค่าเป็นสัดส่วนของความกว้างหน้า: หน้าใกล้กล้องกับหน้าในรูปหมู่ได้ผลแบบเดียวกัน
//! - คิดเป็น YCbCr 0–255 (สูตรเดียวกับตัววัดสีผิวใน [`crate::masks`])

use crate::edit::Geometry;
use crate::face_shape::{FaceShape, BROWS, EYES, LIPS, MOUTH, NOSTRILS};
use crate::local::{box_mean, follow_edges};
use crate::masks;
use crate::retouch::{face_width, smoothstep, turns, Look, Retouch, Warp, MIN_FACE_PX};
use rayon::prelude::*;

pub(crate) mod makeup;

type Point = [f64; 2];

/// แต่งหน้าทุกหน้าในที่ บนภาพที่แต่งแล้วทั้งกรอบ (w×h พิกเซลละ `stride` ไบต์) · `g` แปลงพิกัดกลับไปภาพเดิม
pub fn apply(px: &mut [u8], w: usize, h: usize, stride: usize, g: &Geometry, retouch: Option<&Retouch>) {
    let Some(r) = retouch.filter(|r| r.needs_shapes()) else { return };
    if w == 0 || h == 0 || px.len() < w * h * stride {
        return;
    }
    let (sw, sh) = g.source_size();
    // รีทัชขยับเนื้อภาพ (รูปหน้า ตัวผอม): บริเวณตามเนื้อภาพไปด้วย
    let moved = r.warp(sw / sh);
    let reach = moved.as_ref().map_or(0.0, Warp::reach);
    let places: Vec<Option<Place>> = (r.faces.iter().enumerate())
        .map(|(i, b)| r.look_of(i).paints().then(|| Place::of(w, h, g, b, reach)).flatten())
        .collect();
    rayon::scope(|_| {
        for turn in turns(&places.iter().map(|p| p.as_ref().map(|p| p.bounds)).collect::<Vec<_>>()) {
            let image: &[u8] = px;
            let done: Vec<Face> = turn
                .into_par_iter()
                .filter_map(|i| {
                    let mut face = Face::read(image, w, h, stride, g, r, i, places[i].as_ref()?, moved.as_ref())?;
                    face.paint(r.look_of(i));
                    Some(face)
                })
                .collect();
            done.iter().for_each(|face| face.write(px, w, stride));
        }
    });
}

/// ที่ของหน้าบนภาพที่แต่ง
struct Place {
    /// ความกว้างของหน้า (พิกเซล)
    size: f64,
    /// x0 y0 x1 y1 รวมเนื้อที่รอบหน้าที่ต้องอ่าน
    bounds: (usize, usize, usize, usize),
}

impl Place {
    /// None = หน้าเล็กเกินไปบนภาพนี้ หรืออยู่นอกภาพ
    fn of(w: usize, h: usize, g: &Geometry, b: &[f64; 4], reach: f64) -> Option<Place> {
        let size = face_width(b, g, w, h);
        if size < MIN_FACE_PX {
            return None;
        }
        Some(Place { size, bounds: masks::face_bounds(b, g, w, h, reach / b[2] * size + 0.06 * size)? })
    }
}

/// ใบหน้าหนึ่งใบบนภาพที่แต่ง: ส่วนของภาพรอบหน้าเป็นทศนิยม และบริเวณของแต่ละส่วน
struct Face {
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
    /// ความกว้างของหน้า (พิกเซล)
    size: f64,
    y: Vec<f32>,
    cb: Vec<f32>,
    cr: Vec<f32>,
    /// จุดบนภาพเดิมของแต่ละพิกเซล (หน่วย = ความสูงของภาพเดิมทั้งสองแกน)
    at: Vec<[f32; 2]>,
    /// ความเป็นผิวของคนนี้ 0–1 ไม่รวมตา คิ้ว ปาก รูจมูก · ขอบตรงกับขอบในภาพ
    skin: Vec<f32>,
    /// 0 บนตา คิ้ว ปาก รูจมูก · 1 ที่อื่น
    plain: Vec<f32>,
    /// ผิวเปล่าในกรอบคิ้ว (ไม่มีขนคิ้ว)
    bare: Vec<f32>,
    /// สีผิวของคนนี้: ค่ากลางของ Y Cb Cr
    tone: [f32; 3],
    shape: Option<Vec<Point>>,
}

/// รูปหลายเหลี่ยมบนภาพเดิม (หน่วยเดียวกับ [`Face::at`])
struct Area {
    points: Vec<Point>,
    /// กรอบที่ครอบ: x0 y0 x1 y1
    bounds: [f64; 4],
}

impl Area {
    fn new(points: Vec<Point>) -> Area {
        let fold = |f: fn(f64, f64) -> f64, c: usize, from: f64| points.iter().map(|p| p[c]).fold(from, f);
        let bounds = [
            fold(f64::min, 0, f64::MAX),
            fold(f64::min, 1, f64::MAX),
            fold(f64::max, 0, f64::MIN),
            fold(f64::max, 1, f64::MIN),
        ];
        Area { points, bounds }
    }

    fn area(&self) -> f64 {
        let n = self.points.len();
        let cross = |k: usize| {
            let (a, b) = (self.points[k], self.points[(k + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        };
        ((0..n).map(cross).sum::<f64>() / 2.0).abs()
    }

    /// น้ำหนักที่จุด `p`: 1 ข้างใน 0 ข้างนอก · ขยายขอบออก `grow` และจางกว้าง `soft`
    fn weight(&self, p: [f32; 2], grow: f64, soft: f64) -> f64 {
        let p = [f64::from(p[0]), f64::from(p[1])];
        let reach = grow + soft / 2.0;
        let [x0, y0, x1, y1] = self.bounds;
        if p[0] < x0 - reach || p[0] > x1 + reach || p[1] < y0 - reach || p[1] > y1 + reach {
            return 0.0;
        }
        1.0 - smoothstep(grow - soft / 2.0, reach, self.distance(p))
    }

    /// ระยะถึงขอบ (ข้างในเป็นลบ)
    fn distance(&self, p: Point) -> f64 {
        let n = self.points.len();
        let (mut near, mut inside) = (f64::MAX, false);
        for k in 0..n {
            let (a, b) = (self.points[k], self.points[(k + 1) % n]);
            let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
            let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-18)).clamp(0.0, 1.0);
            near = near.min((ap[0] - ab[0] * t).powi(2) + (ap[1] - ab[1] * t).powi(2));
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * ab[0] {
                inside = !inside;
            }
        }
        if inside {
            -near.sqrt()
        } else {
            near.sqrt()
        }
    }
}

fn dist(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// ค่าที่ตำแหน่ง `q` (0–1) ของรายการ
fn quantile(v: &mut [f32], q: f64) -> f32 {
    let k = ((v.len() - 1) as f64 * q).round() as usize;
    *v.select_nth_unstable_by(k, f32::total_cmp).1
}

impl Face {
    /// None = เห็นผิวไม่พอ
    #[allow(clippy::too_many_arguments)]
    fn read(
        px: &[u8],
        w: usize,
        h: usize,
        stride: usize,
        g: &Geometry,
        r: &Retouch,
        i: usize,
        place: &Place,
        moved: Option<&Warp>,
    ) -> Option<Face> {
        let b = &r.faces[i];
        let (sw, sh) = g.source_size();
        let aspect = sw / sh;
        let Place { size, bounds: (x0, y0, x1, y1) } = *place;
        let (rw, rh) = (x1 - x0, y1 - y0);
        let source = |k: usize| {
            let (a, c) = (((x0 + k % rw) as f64 + 0.5) / w as f64, ((y0 + k / rw) as f64 + 0.5) / h as f64);
            let (u, v) = g.inverse(a, c);
            moved.map_or((u, v), |m| m.origin(u, v))
        };
        let rgb = |k: usize| {
            let i = ((y0 + k / rw) * w + x0 + k % rw) * stride;
            [px[i], px[i + 1], px[i + 2]]
        };
        let tone = masks::face_tones(px, w, h, stride, g, &masks::Area::Faces { boxes: vec![*b], skin: true });
        let tone = tone.first().copied().flatten();
        let all = 0..rw * rh;
        let uv: Vec<(f64, f64)> = all.clone().into_par_iter().map(source).collect();
        let y: Vec<f32> = all.clone().into_par_iter().map(|k| luma(rgb(k)) as f32).collect();
        let found: Vec<f32> = all
            .clone()
            .into_par_iter()
            .map(|k| {
                let c = rgb(k);
                (masks::face_weight(b, uv[k].0, uv[k].1) * masks::skin_weight(c) * masks::tone_match(tone, c)) as f32
            })
            .collect();
        let guide: Vec<f32> = y.par_iter().map(|v| v / 255.0).collect();
        let skin = follow_edges(&guide, &found, rw, rh, (0.03 * size).round() as usize, 1e-3);
        let chroma =
            |c: usize| -> Vec<f32> { all.clone().into_par_iter().map(|k| masks::chroma(rgb(k))[c] as f32).collect() };
        let mut face = Face {
            x0,
            y0,
            w: rw,
            h: rh,
            size,
            cb: chroma(0),
            cr: chroma(1),
            y,
            at: uv.par_iter().map(|&(u, v)| [(u * aspect) as f32, v as f32]).collect(),
            skin: skin.into_par_iter().map(|v| v.clamp(0.0, 1.0)).collect(),
            plain: vec![1.0; rw * rh],
            bare: vec![0.0; rw * rh],
            tone: [0.0; 3],
            shape: r.shapes.of(i).map(|FaceShape(p)| p.iter().map(|p| [p[0] * aspect, p[1]]).collect()),
        };
        face.keep_features();
        // สีผิวของคนนี้ (พิกเซลที่เป็นผิวชัด ๆ)
        let sure: Vec<usize> = all.step_by((rw * rh / 40_000).max(1)).filter(|&k| face.skin[k] > 0.6).collect();
        if sure.len() < 24 {
            return None;
        }
        face.tone =
            [&face.y, &face.cb, &face.cr].map(|v| quantile(&mut sure.iter().map(|&k| v[k]).collect::<Vec<_>>(), 0.5));
        Some(face)
    }

    /// ตา คิ้ว ปาก รูจมูก ไม่ใช่ผิว
    fn keep_features(&mut self) {
        let Some(gap) = self.gap() else { return };
        let features: Vec<(Area, f64, f64)> = [
            (self.area(&EYES[0]), 0.06),
            (self.area(&EYES[1]), 0.06),
            (self.area(&BROWS[0]), 0.03),
            (self.area(&BROWS[1]), 0.03),
            (self.area(&LIPS), 0.03),
            (self.area(&NOSTRILS), 0.03),
        ]
        .into_iter()
        .filter_map(|(a, grow)| a.map(|a| (a, grow * gap, 0.08 * gap)))
        .collect();
        let at = &self.at;
        let brows = [2, 3].map(|i| features.get(i));
        // คิ้วคือตรงที่เข้มกว่าผิวรอบ ๆ: ผิวเปล่าในกรอบคิ้ว (หัวคิ้ว คิ้วบาง) ปรับสีและความสว่างไปกับผิว ขอบคิ้วจึงไม่เป็นเหลี่ยม
        let (near, here) =
            (self.around(&self.y, &self.skin, 0.08), box_mean(&self.y, self.w, self.h, self.radius(0.015)));
        self.bare.par_iter_mut().enumerate().for_each(|(k, v)| {
            let brow = brows.iter().flatten().map(|(a, grow, soft)| a.weight(at[k], *grow, *soft)).fold(0.0, f64::max);
            if brow > 0.0 {
                *v = (brow * (1.0 - smoothstep(0.02, 0.2, 1.0 - f64::from(here[k] / near[k].max(1.0))))) as f32;
            }
        });
        self.plain.par_iter_mut().enumerate().for_each(|(k, v)| {
            let inside = features.iter().map(|(a, grow, soft)| a.weight(at[k], *grow, *soft)).fold(0.0, f64::max);
            *v = (1.0 - inside) as f32;
        });
        self.skin.par_iter_mut().zip(&self.plain).for_each(|(s, p)| *s *= p);
    }

    /// ผิวรวมจุดที่สีไม่เหมือนผิวแต่มีผิวล้อมรอบ: ไฝเข้ม และแสงสะท้อนจัดจนสีซีด
    fn whole_skin(&self) -> Vec<f32> {
        let near = self.around(&self.skin, &self.plain, 0.025);
        let filled = |(k, s): (usize, &f32)| s.max(smoothstep(0.6, 0.85, f64::from(near[k])) as f32 * self.plain[k]);
        self.skin.par_iter().enumerate().map(filled).collect()
    }

    /// ระยะระหว่างตา (หน่วยเดียวกับ [`Face::at`])
    fn gap(&self) -> Option<f64> {
        let p = self.shape.as_ref()?;
        let centre = |e: &[usize; 8]| {
            let n = e.len() as f64;
            [e.iter().map(|&i| p[i][0]).sum::<f64>() / n, e.iter().map(|&i| p[i][1]).sum::<f64>() / n]
        };
        Some(dist(centre(&EYES[0]), centre(&EYES[1])))
    }

    fn area(&self, of: &[usize]) -> Option<Area> {
        let p = self.shape.as_ref()?;
        Some(Area::new(of.iter().map(|&i| p[i]).collect()))
    }

    /// รัศมีเบลอเป็นพิกเซล จากสัดส่วนของความกว้างหน้า
    fn radius(&self, share: f64) -> usize {
        (share * self.size).round().max(1.0) as usize
    }

    /// ค่าเฉลี่ยรอบ ๆ เฉพาะส่วนที่มีน้ำหนัก `m` (ไม่เอาผม ฉากหลัง ตา ปาก มาปน) — ไม่มีส่วนที่มีน้ำหนักใกล้ ๆ = ค่าเดิม
    fn around(&self, v: &[f32], m: &[f32], share: f64) -> Vec<f32> {
        let r = self.radius(share);
        let mean = |v: &[f32]| box_mean(&box_mean(v, self.w, self.h, r), self.w, self.h, r);
        let weighted: Vec<f32> = v.par_iter().zip(m).map(|(v, m)| v * m).collect();
        let (sum, n) = (mean(&weighted), mean(m));
        (0..v.len()).into_par_iter().map(|k| if n[k] > 0.01 { sum[k] / n[k] } else { v[k] }).collect()
    }

    fn paint(&mut self, look: &Look) {
        type Tool = fn(&mut Face, f32);
        let steps: [(f64, Tool); 7] = [
            (look.spots, Face::spots),
            (look.even, Face::even),
            (look.shine, Face::shine),
            (look.bright, Face::bright),
            (look.under_eye, Face::under_eye),
            (look.eyes, Face::eyes),
            (look.teeth, Face::teeth),
        ];
        for (amount, step) in steps {
            if amount > 0.0 {
                step(self, (amount / 100.0) as f32);
            }
        }
        // ทับผิวที่แต่งแล้วเสมอ: สีผิวเสมอดึงสีแก้มกลับ ผิวกระจ่างทำให้ปากซีด
        if look.made_up() {
            self.make_up(look);
        }
    }

    /// ลบสิวฝ้า: จุดเล็กที่เข้มหรือแดงกว่าผิวรอบ ๆ ทุกทิศ → เติมด้วยผิวรอบ ๆ ที่ไม่ใช่จุด · เส้น (ร่องแก้ม ริ้วรอย เส้นผม) ไม่ใช่จุด จึงไม่โดน
    fn spots(&mut self, k: f32) {
        let skin = self.whole_skin();
        let (by, bcr) = (self.around(&self.y, &self.skin, 0.03), self.around(&self.cr, &self.skin, 0.03));
        let dark: Vec<f32> = by.par_iter().zip(&self.y).map(|(b, y)| b - y).collect();
        let red: Vec<f32> = self.cr.par_iter().zip(&bcr).map(|(c, b)| c - b).collect();
        // ผิวที่มีเนื้อหยาบหรือนอยส์มาก ต้องต่างมากกว่านั้นจึงนับว่าเป็นจุด
        let noise = |v: &[f32]| {
            let step = (v.len() / 40_000).max(1);
            let mut s: Vec<f32> =
                (0..v.len()).step_by(step).filter(|&i| self.skin[i] > 0.6).map(|i| v[i].abs()).collect();
            if s.is_empty() {
                0.0
            } else {
                quantile(&mut s, 0.5) * 1.5
            }
        };
        let (need_dark, need_red) = (noise(&dark).max(2.5) * 1.6, noise(&red).max(1.0) * 1.8);
        let (dark, red) = (self.blobs(&dark, &skin), self.blobs(&red, &skin));
        let rise = |v: f32, need: f32| smoothstep(f64::from(need), f64::from(need) * 2.2, f64::from(v)) as f32;
        let found: Vec<f32> = (0..dark.len())
            .into_par_iter()
            .map(|i| if skin[i] > 0.0 { rise(dark[i], need_dark).max(rise(red[i], need_red)) } else { 0.0 })
            .collect();
        // ขยายให้คลุมขอบของจุด
        let found: Vec<f32> =
            box_mean(&found, self.w, self.h, self.radius(0.008)).into_par_iter().map(|v| (v * 2.5).min(1.0)).collect();
        let clean: Vec<f32> = self.skin.par_iter().zip(&found).map(|(s, f)| s * (1.0 - f)).collect();
        let fill = [&self.y, &self.cb, &self.cr].map(|v| self.around(v, &clean, 0.02));
        // เนื้อผิวละเอียด (รูขุมขน เกรน) ยังอยู่บนจุดที่เติม ไม่เป็นรอยเรียบ
        let grain = box_mean(&self.y, self.w, self.h, self.radius(0.004));
        let weight = |i: usize| skin[i] * found[i] * k;
        self.y
            .par_iter_mut()
            .enumerate()
            .for_each(|(i, y)| *y += weight(i) * (fill[0][i] + (*y - grain[i]) * 0.7 - *y));
        self.cb.par_iter_mut().enumerate().for_each(|(i, c)| *c += weight(i) * (fill[1][i] - *c));
        self.cr.par_iter_mut().enumerate().for_each(|(i, c)| *c += weight(i) * (fill[2][i] - *c));
    }

    /// ส่วนที่เป็นจุด: หักค่าเฉลี่ยตามทิศที่สูงสุดออก — เส้นยังสูงตามแนวของมัน จุดไม่สูงในทิศไหนเลย
    fn blobs(&self, v: &[f32], skin: &[f32]) -> Vec<f32> {
        let half = (0.045 * self.size).max(2.0);
        let (w, h) = (self.w as i64, self.h as i64);
        // ทิศละ 13 จุดตลอดแนว
        let line = |x: i64, y: i64, dx: f64, dy: f64| {
            let (mut sum, mut n) = (0f32, 0f32);
            for s in -6..=6 {
                let d = f64::from(s) / 6.0 * half;
                let (xx, yy) = (x + (dx * d).round() as i64, y + (dy * d).round() as i64);
                if (0..w).contains(&xx) && (0..h).contains(&yy) {
                    sum += v[(yy * w + xx) as usize];
                    n += 1.0;
                }
            }
            sum / n
        };
        (0..v.len())
            .into_par_iter()
            .map(|k| {
                if skin[k] <= 0.0 || v[k] <= 0.0 {
                    return 0.0;
                }
                let (x, y) = (k as i64 % w, k as i64 / w);
                let along = (0..8)
                    .map(|a| (f64::from(a) * std::f64::consts::PI / 8.0).sin_cos())
                    .map(|(dy, dx)| line(x, y, dx, dy))
                    .fold(f32::MIN, f32::max);
                v[k] - along.max(0.0)
            })
            .collect()
    }

    /// สีผิวเสมอ: รอยแดงและสีที่ต่างกันเป็นหย่อม ๆ เข้าหาสีผิวของคนนั้น ปื้นคล้ำอ่อนลง · แสงเงาของหน้ายังอยู่
    fn even(&mut self, k: f32) {
        let (bcb, bcr) = (self.around(&self.cb, &self.skin, 0.06), self.around(&self.cr, &self.skin, 0.06));
        let (near, wide) = (self.around(&self.y, &self.skin, 0.02), self.around(&self.y, &self.skin, 0.07));
        let skin: Vec<f32> = self.skin.par_iter().zip(&self.bare).map(|(s, b)| (s + b).min(1.0)).collect();
        let tone = self.tone;
        self.cb.par_iter_mut().enumerate().for_each(|(i, c)| *c += skin[i] * k * 0.75 * (tone[1] - bcb[i]));
        self.cr.par_iter_mut().enumerate().for_each(|(i, c)| {
            let blotch = (*c - bcr[i]).max(0.0);
            *c += skin[i] * k * (0.75 * (tone[2] - bcr[i]) - 0.5 * blotch);
        });
        self.y
            .par_iter_mut()
            .enumerate()
            .for_each(|(i, y)| *y += skin[i] * k * 0.4 * (wide[i] - near[i]).clamp(0.0, 30.0));
    }

    /// ลดความมัน: แสงสะท้อนที่สว่างโดดจากผิวรอบ ๆ อ่อนลง และได้สีผิวกลับมา
    fn shine(&mut self, k: f32) {
        let base = self.around(&self.y, &self.skin, 0.1);
        let (bcb, bcr) = (self.around(&self.cb, &self.skin, 0.06), self.around(&self.cr, &self.skin, 0.06));
        let skin = self.whole_skin();
        let mid = self.tone[0];
        let weight: Vec<[f32; 2]> = (0..base.len())
            .into_par_iter()
            .map(|i| {
                let over = (self.y[i] - base[i].max(mid) - 3.0).max(0.0);
                [skin[i] * k * 0.8 * over, skin[i] * k * 0.8 * smoothstep(4.0, 40.0, f64::from(over)) as f32]
            })
            .collect();
        self.y.par_iter_mut().enumerate().for_each(|(i, y)| *y -= weight[i][0]);
        self.cb.par_iter_mut().enumerate().for_each(|(i, c)| *c += weight[i][1] * (bcb[i] - *c));
        self.cr.par_iter_mut().enumerate().for_each(|(i, c)| *c += weight[i][1] * (bcr[i] - *c));
    }

    /// ผิวกระจ่าง: ผิวสว่างขึ้นแบบโทนกลาง (เงาและส่วนสว่างขยับน้อย) สีผิวยังเป็นสีเดิม · ปาก คิ้ว รอบตาสว่างตามครึ่งหนึ่ง ไม่ดูคล้ำ
    /// หรือเป็นขอบขึ้นมาเมื่อผิวสว่าง (ในปากไม่ขยับ ฟันเป็นเรื่องของฟันขาว)
    fn bright(&mut self, k: f32) {
        let mouth = match (self.area(&MOUTH), self.gap()) {
            (Some(area), Some(gap)) => self.weights(&area, 0.0, 0.06 * gap),
            _ => vec![0.0; self.y.len()],
        };
        let skin: Vec<f32> = (0..self.y.len())
            .into_par_iter()
            .map(|i| {
                let feature = (1.0 - self.plain[i]) * (1.0 - mouth[i]);
                (self.skin[i] + 0.5 * (feature + self.bare[i])).min(1.0)
            })
            .collect();
        let power = 1.0 / (1.0 + 0.6 * k);
        let gain: Vec<f32> = self
            .y
            .par_iter_mut()
            .enumerate()
            .map(|(i, y)| {
                let lifted = (y.clamp(1.0, 255.0) / 255.0).powf(power) * 255.0;
                let to = *y + skin[i] * (lifted - *y);
                let gain = (to / y.max(1.0)).powf(0.45);
                *y = to;
                gain
            })
            .collect();
        self.cb.par_iter_mut().zip(&gain).for_each(|(c, g)| *c = 128.0 + (*c - 128.0) * g);
        self.cr.par_iter_mut().zip(&gain).for_each(|(c, g)| *c = 128.0 + (*c - 128.0) * g);
    }

    /// ใต้ตาสว่าง: รอยคล้ำและเงาของถุงใต้ตาเข้าหาสีและความสว่างของแก้มข้างล่าง (เนื้อผิวละเอียดยังอยู่)
    fn under_eye(&mut self, k: f32) {
        for e in 0..2 {
            let Some([zone, cheek]) = self.below_eye(e) else { return };
            let width = dist(zone.points[0], zone.points[4]);
            let on_cheek: Vec<usize> = (0..self.at.len())
                .into_par_iter()
                .filter(|&i| self.skin[i] > 0.5 && cheek.weight(self.at[i], 0.0, 1e-6) > 0.5)
                .collect();
            if on_cheek.len() < 12 {
                continue;
            }
            let to = [&self.y, &self.cb, &self.cr]
                .map(|v| quantile(&mut on_cheek.iter().map(|&i| v[i]).collect::<Vec<_>>(), 0.5));
            let low = [&self.y, &self.cb, &self.cr].map(|v| self.around(v, &self.skin, 0.015));
            let weight: Vec<f32> = (0..self.at.len())
                .into_par_iter()
                .map(|i| self.skin[i] * k * zone.weight(self.at[i], 0.0, 0.3 * width) as f32)
                .collect();
            self.y
                .par_iter_mut()
                .enumerate()
                .for_each(|(i, y)| *y += weight[i] * 0.95 * (to[0] - low[0][i]).clamp(0.0, 70.0));
            self.cb.par_iter_mut().enumerate().for_each(|(i, c)| *c += weight[i] * 0.85 * (to[1] - low[1][i]));
            self.cr.par_iter_mut().enumerate().for_each(|(i, c)| *c += weight[i] * 0.85 * (to[2] - low[2][i]));
        }
    }

    /// บริเวณใต้ตาข้าง `e` และแก้มข้างล่างที่ใช้เทียบ — ห้าจุดแรกของแต่ละบริเวณคือขอบบนจากหัวตาไปหางตา
    fn below_eye(&self, e: usize) -> Option<[Area; 2]> {
        let p = self.shape.as_ref()?;
        let eye = EYES[e];
        // หัวตา ขอบล่าง หางตา
        let lid = [p[eye[4]], p[eye[5]], p[eye[6]], p[eye[7]], p[eye[0]]];
        let width = dist(lid[0], lid[4]).max(1e-9);
        let mouth = LIPS.iter().fold([0.0; 2], |s, &i| [s[0] + p[i][0] / 12.0, s[1] + p[i][1] / 12.0]);
        // ทิศลง: ตั้งฉากกับแนวตา ไปทางปาก
        let along = [(lid[4][0] - lid[0][0]) / width, (lid[4][1] - lid[0][1]) / width];
        let mut down = [-along[1], along[0]];
        if down[0] * (mouth[0] - lid[2][0]) + down[1] * (mouth[1] - lid[2][1]) < 0.0 {
            down = [-down[0], -down[1]];
        }
        let band = |from: [f64; 5], to: [f64; 5]| {
            let shift = |by: [f64; 5]| {
                (0..5).map(move |i| [lid[i][0] + down[0] * by[i] * width, lid[i][1] + down[1] * by[i] * width])
            };
            Area::new(shift(from).chain(shift(to).collect::<Vec<_>>().into_iter().rev()).collect())
        };
        Some([
            band([0.12, 0.14, 0.14, 0.14, 0.12], [0.42, 0.55, 0.6, 0.52, 0.34]),
            band([0.7, 0.8, 0.85, 0.8, 0.7], [1.1, 1.25, 1.3, 1.25, 1.1]),
        ])
    }

    /// ตาใส: ตาขาวขาวขึ้น (เส้นเลือดและสีเหลืองจางลง) ตาดำคมและมีประกาย — ตาหลับหรือแว่นดำไม่มีตาขาวให้เห็น จึงไม่ทำ
    fn eyes(&mut self, k: f32) {
        for eye in &EYES {
            let Some(area) = self.area(eye) else { return };
            let width = dist(area.points[0], area.points[4]).max(1e-9);
            let inside = self.weights(&area, 0.0, 0.1 * width);
            let Some([dark, light]) = self.range(&inside) else { continue };
            let open = smoothstep(0.06, 0.12, area.area() / (width * width));
            let seen = smoothstep(25.0, 60.0, f64::from(light - dark));
            let k = k * (open * seen) as f32;
            if k <= 0.0 {
                continue;
            }
            let (step, to) = (light - dark, self.white());
            // รัศมีราวหนึ่งในสิบของความกว้างตา (ตากว้างราวหนึ่งในสี่ของหน้า)
            let soft = box_mean(&self.y, self.w, self.h, self.radius(0.02));
            let white: Vec<f32> = (0..inside.len())
                .into_par_iter()
                .map(|i| {
                    if inside[i] <= 0.0 {
                        return 0.0;
                    }
                    let bright = smoothstep(0.35, 0.7, f64::from((self.y[i] - dark) / step));
                    // หัวตาและขอบตาแดงไม่ใช่ตาขาว
                    let pale = 1.0 - smoothstep(18.0, 30.0, f64::from(self.cr[i] - 128.0));
                    inside[i] * (bright * pale) as f32
                })
                .collect();
            self.y.par_iter_mut().enumerate().filter(|(i, _)| inside[*i] > 0.0).for_each(|(i, y)| {
                let crisp = inside[i] * 0.55 * (*y - soft[i]);
                let lift = white[i] * 0.3 * (to - *y).max(0.0) + (inside[i] - white[i]) * 0.06 * (*y - dark).max(0.0);
                *y += k * (crisp + lift);
            });
            self.cb.par_iter_mut().zip(&white).for_each(|(c, w)| *c += k * w * 0.7 * (128.0 - *c));
            self.cr.par_iter_mut().zip(&white).for_each(|(c, w)| *c += k * w * 0.7 * (128.0 - *c));
        }
    }

    /// ฟันขาว: ส่วนที่สว่างและไม่แดงในช่องปาก — ปากปิด ลิ้น เหงือก ริมฝีปาก ไม่ใช่ฟัน
    fn teeth(&mut self, k: f32) {
        let Some(area) = self.area(&MOUTH) else { return };
        let width = dist(area.points[0], area.points[4]).max(1e-9);
        let open = smoothstep(0.03, 0.09, area.area() / (width * width));
        let inside = self.weights(&area, 0.01 * width, 0.05 * width);
        let Some([_, light]) = self.range(&inside) else { return };
        let k = k * open as f32;
        // ในช่องปากไม่มีอะไรสว่างเทียบกับผิวเลย = ไม่เห็นฟัน
        if k <= 0.0 || light < self.tone[0] * 0.6 {
            return;
        }
        let tooth: Vec<f32> = (0..inside.len())
            .into_par_iter()
            .map(|i| {
                if inside[i] <= 0.0 {
                    return 0.0;
                }
                let bright = smoothstep(0.45, 0.7, f64::from(self.y[i] / light));
                let pale = 1.0 - smoothstep(14.0, 26.0, f64::from(self.cr[i] - 128.0));
                inside[i] * (bright * pale) as f32
            })
            .collect();
        let tooth = box_mean(&tooth, self.w, self.h, self.radius(0.004));
        let to = self.white();
        self.y.par_iter_mut().zip(&tooth).for_each(|(y, t)| *y += k * t * 0.4 * (to - *y).max(0.0));
        self.cb.par_iter_mut().zip(&tooth).for_each(|(c, t)| *c += k * t * 0.75 * (128.0 - *c));
        self.cr.par_iter_mut().zip(&tooth).for_each(|(c, t)| *c += k * t * 0.6 * (128.0 - *c));
    }

    /// ความสว่างของสีขาวในแสงเดียวกับหน้านี้ — หน้าที่อยู่ในเงา ฟันกับตาขาวไม่จ้ากว่าหน้า
    fn white(&self) -> f32 {
        (self.tone[0] * 1.1 + 62.0).min(245.0)
    }

    fn weights(&self, area: &Area, grow: f64, soft: f64) -> Vec<f32> {
        self.at.par_iter().map(|p| area.weight(*p, grow, soft) as f32).collect()
    }

    /// ส่วนมืดสุดและสว่างสุดในบริเวณ (ไม่นับจุดโดด) — None = บริเวณเล็กเกินไปบนภาพนี้
    fn range(&self, inside: &[f32]) -> Option<[f32; 2]> {
        let mut y: Vec<f32> = (0..inside.len()).filter(|&i| inside[i] > 0.5).map(|i| self.y[i]).collect();
        (y.len() >= 12).then(|| [quantile(&mut y, 0.08), quantile(&mut y, 0.94)])
    }

    /// เขียนกลับเฉพาะพิกเซลที่เปลี่ยน
    fn write(&self, px: &mut [u8], w: usize, stride: usize) {
        px[self.y0 * w * stride..(self.y0 + self.h) * w * stride].par_chunks_mut(w * stride).enumerate().for_each(
            |(row, line)| {
                for col in 0..self.w {
                    let k = row * self.w + col;
                    let i = (self.x0 + col) * stride;
                    let rgb = [line[i], line[i + 1], line[i + 2]];
                    let [cb, cr] = masks::chroma(rgb);
                    let (dy, db, dr) =
                        (f64::from(self.y[k]) - luma(rgb), f64::from(self.cb[k]) - cb, f64::from(self.cr[k]) - cr);
                    if dy.abs().max(db.abs()).max(dr.abs()) < 1e-3 {
                        continue;
                    }
                    let add = [dy + 1.402 * dr, dy - 0.344136 * db - 0.714136 * dr, dy + 1.772 * db];
                    for c in 0..3 {
                        line[i + c] = (f64::from(rgb[c]) + add[c]).round().clamp(0.0, 255.0) as u8;
                    }
                }
            },
        );
    }
}

/// ความสว่างที่คู่กับ [`masks::chroma`]
fn luma([r, g, b]: [u8; 3]) -> f64 {
    0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditSettings;
    use crate::face_shape::{frontal, Attached};
    use image::{Rgb, RgbImage};
    use std::sync::Arc;

    const SKIN: [u8; 3] = [205, 155, 130];
    const SIDE: u32 = 400;
    const FACE: [f64; 4] = [0.25, 0.2, 0.5, 0.6];

    /// ตำแหน่งบนภาพ (พิกเซล) ของจุดในกรอบใบหน้า
    fn at(x: f64, y: f64) -> (u32, u32) {
        (((FACE[0] + FACE[2] * x) * 400.0) as u32, ((FACE[1] + FACE[3] * y) * 400.0) as u32)
    }

    /// หน้าตรงกลางภาพ: ตาขาวอมเหลืองมีตาดำ ใต้ตาคล้ำ ปากแดงเห็นฟันเหลือง จุดเข้มกลางหน้าผาก แก้มซ้าย (ของภาพ) แดง แก้มขวามัน
    fn portrait() -> RgbImage {
        let p = frontal(FACE);
        let area = |of: &[usize]| Area::new(of.iter().map(|&i| p[i]).collect());
        let (eyes, lips, mouth) = ([area(&EYES[0]), area(&EYES[1])], area(&LIPS), area(&MOUTH));
        RgbImage::from_fn(SIDE, SIDE, |x, y| {
            let (u, v) = ((f64::from(x) + 0.5) / 400.0, (f64::from(y) + 0.5) / 400.0);
            let (fx, fy) = ((u - FACE[0]) / FACE[2], (v - FACE[1]) / FACE[3]);
            if ((fx - 0.5) / 0.52).powi(2) + ((fy - 0.5) / 0.6).powi(2) > 1.0 {
                return Rgb([90, 110, 140]);
            }
            let near = |cx: f64, cy: f64, r: f64| (fx - cx).hypot((fy - cy) * 1.2) < r;
            let inside = |a: &Area| a.distance([u, v]) < 0.0;
            if eyes.iter().any(inside) {
                let iris = near(0.29, 0.42, 0.04) || near(0.71, 0.42, 0.04);
                return Rgb(if iris { [50, 35, 30] } else { [205, 195, 175] });
            }
            if inside(&mouth) {
                return Rgb([215, 200, 160]);
            }
            if inside(&lips) {
                return Rgb([170, 80, 85]);
            }
            let under = near(0.29, 0.5, 0.07) || near(0.71, 0.5, 0.07);
            Rgb(match () {
                () if near(0.5, 0.15, 0.012) => [110, 70, 60],
                () if under => [165, 118, 100],
                () if near(0.2, 0.62, 0.05) => [215, 140, 125],
                () if near(0.8, 0.62, 0.04) => [245, 205, 185],
                () => SKIN,
            })
        })
    }

    fn run(img: &RgbImage, look: Look, with_points: bool) -> RgbImage {
        let shape = with_points.then(|| FaceShape(frontal(FACE)));
        let r = Retouch { faces: vec![FACE], look, shapes: Attached(Arc::new(vec![shape])), ..Default::default() };
        let g = Geometry::new(SIDE, SIDE, &EditSettings::default());
        let mut px = img.as_raw().clone();
        apply(&mut px, SIDE as usize, SIDE as usize, 3, &g, Some(&r));
        RgbImage::from_raw(SIDE, SIDE, px).unwrap()
    }

    fn lum(img: &RgbImage, (x, y): (u32, u32)) -> f64 {
        luma(img.get_pixel(x, y).0)
    }

    /// ห่างจากสีเทาแค่ไหน (เหลือง แดง)
    fn tint(img: &RgbImage, (x, y): (u32, u32)) -> f64 {
        let [cb, cr] = masks::chroma(img.get_pixel(x, y).0);
        (cb - 128.0).hypot(cr - 128.0)
    }

    /// แดงกว่าผิวของหน้านี้แค่ไหน
    fn red(img: &RgbImage, (x, y): (u32, u32)) -> f64 {
        masks::chroma(img.get_pixel(x, y).0)[1] - masks::chroma(SKIN)[1]
    }

    #[test]
    fn each_tool_changes_its_own_part_and_nothing_else() {
        let img = portrait();
        let all = Look::default();
        let (forehead, spot) = (at(0.5, 0.25), at(0.5, 0.15));
        let (blush, glare) = (at(0.2, 0.62), at(0.8, 0.62));
        let (under, sclera, iris) = (at(0.29, 0.5), at(0.215, 0.42), at(0.29, 0.42));
        let (tooth, lip, back) = (at(0.5, 0.78), at(0.5, 0.835), at(-0.3, 0.1));
        let base = lum(&img, forehead);
        // ส่วนที่แต่ละเครื่องมือต้องไม่แตะ
        let same = |out: &RgbImage, spots: &[(u32, u32)]| {
            for &p in spots {
                for c in 0..3 {
                    let (a, b) = (out.get_pixel(p.0, p.1)[c], img.get_pixel(p.0, p.1)[c]);
                    assert!(a.abs_diff(b) <= 2, "{p:?}: {b} → {a}");
                }
            }
        };

        let out = run(&img, Look { spots: 100.0, ..all }, true);
        assert!(lum(&img, spot) < base - 60.0 && lum(&out, spot) > base - 8.0, "จุดหายไปกับผิว {}", lum(&out, spot));
        same(&out, &[forehead, sclera, iris, tooth, lip, back]);

        let out = run(&img, Look { even: 100.0, ..all }, true);
        assert!(red(&out, blush) < red(&img, blush) * 0.5, "{} → {}", red(&img, blush), red(&out, blush));
        same(&out, &[sclera, iris, tooth, lip, back]);

        let out = run(&img, Look { shine: 100.0, ..all }, true);
        assert!(lum(&out, glare) - base < (lum(&img, glare) - base) * 0.6);
        same(&out, &[forehead, sclera, iris, tooth, lip, back]);

        let out = run(&img, Look { bright: 100.0, ..all }, true);
        assert!(lum(&out, forehead) > base + 12.0);
        assert!((tint(&out, forehead) / tint(&img, forehead) - 1.0).abs() < 0.2, "สีผิวไม่ซีด");
        let lifted = |p| lum(&out, p) - lum(&img, p);
        assert!(lifted(lip) > 4.0 && lifted(iris) > 4.0, "ปากกับตาไม่ดูคล้ำลงเมื่อผิวสว่าง");
        assert!(lifted(sclera) < lifted(forehead) * 0.7, "ตาขาวไม่จ้าตามผิว");
        same(&out, &[tooth, back]);

        let out = run(&img, Look { under_eye: 100.0, ..all }, true);
        assert!(base - lum(&out, under) < (base - lum(&img, under)) * 0.5, "ใต้ตาสว่างเข้าหาแก้ม");
        same(&out, &[forehead, sclera, iris, tooth, lip, back, glare]);

        let out = run(&img, Look { eyes: 100.0, ..all }, true);
        assert!(tint(&out, sclera) < tint(&img, sclera) * 0.5 && lum(&out, sclera) > lum(&img, sclera));
        assert!(lum(&out, iris) < lum(&img, iris) + 3.0, "ตาดำยังดำ");
        same(&out, &[forehead, spot, blush, under, tooth, lip, back]);

        let out = run(&img, Look { teeth: 100.0, ..all }, true);
        assert!(tint(&out, tooth) < tint(&img, tooth) * 0.4 && lum(&out, tooth) > lum(&img, tooth));
        same(&out, &[forehead, spot, blush, sclera, iris, under, lip, back]);

        // ไม่ใช้อะไรเลย = ภาพเดิมทุกพิกเซล
        assert_eq!(run(&img, all, true), img);
    }

    #[test]
    fn a_face_without_points_keeps_its_eyes_and_teeth_but_skin_tools_still_work() {
        let img = portrait();
        let eyes_and_teeth = Look { eyes: 100.0, teeth: 100.0, under_eye: 100.0, ..Default::default() };
        assert_eq!(run(&img, eyes_and_teeth, false), img);
        let out = run(&img, Look { bright: 100.0, spots: 100.0, ..Default::default() }, false);
        assert!(lum(&out, at(0.5, 0.25)) > lum(&img, at(0.5, 0.25)) + 12.0);
        assert!(lum(&out, at(0.5, 0.15)) > lum(&img, at(0.5, 0.15)) + 50.0);
        assert!(out.get_pixel(5, 5) == img.get_pixel(5, 5));
    }

    /// ภาพเดียวกัน มีขนตาบนและคิ้วให้เห็น
    fn with_lashes_and_brows() -> RgbImage {
        let (mut img, p) = (portrait(), frontal(FACE));
        let brows = BROWS.map(|b| Area::new(b.iter().map(|&i| p[i]).collect()));
        let lids = EYES.map(|e| [0, 1, 2, 3, 4].map(|k| p[e[k]]));
        for (x, y, c) in img.enumerate_pixels_mut() {
            let q = [(f64::from(x) + 0.5) / 400.0, (f64::from(y) + 0.5) / 400.0];
            if lids.iter().any(|l| makeup::along(l, q).0 < 0.003) {
                *c = Rgb([70, 50, 45]);
            } else if brows.iter().any(|b| b.distance(q) < -0.004) {
                *c = Rgb([120, 85, 70]);
            }
        }
        img
    }

    #[test]
    fn makeup_paints_its_own_part_in_the_chosen_colour() {
        let img = with_lashes_and_brows();
        let all = Look::default();
        let (forehead, cheek) = (at(0.5, 0.22), at(0.2, 0.6));
        let (sclera, tooth, lip, back) = (at(0.215, 0.42), at(0.5, 0.78), at(0.5, 0.835), at(-0.3, 0.1));
        let (lid, brow) = (at(0.29, 0.365), at(0.29, 0.31));
        let far = |a: &RgbImage, p: (u32, u32), c: [u8; 3]| {
            let d = |i: usize| f64::from(a.get_pixel(p.0, p.1)[i]) - f64::from(c[i]);
            (d(0).powi(2) + d(1).powi(2) + d(2).powi(2)).sqrt()
        };
        let same = |out: &RgbImage, spots: &[(u32, u32)]| {
            for p in spots {
                assert!(far(out, *p, img.get_pixel(p.0, p.1).0) <= 4.0, "{p:?} เปลี่ยน {:?}", out.get_pixel(p.0, p.1));
            }
        };

        // สีที่เลือกจริง ๆ ไม่ใช่สีตั้งต้น · ฟันไม่โดน
        let (red, berry, coral) = (0xB3202E, 0x8E2A4B, 0xD9614F);
        for (color, others) in [(red, [berry, coral]), (berry, [red, coral]), (coral, [red, berry])] {
            let out = run(&img, Look { lips: 100.0, lip_color: color, ..all }, true);
            let from = |c: u32| far(&out, lip, [(c >> 16) as u8, (c >> 8) as u8, c as u8]);
            assert!(from(color) < 45.0, "{color:06x} ได้ {:?}", out.get_pixel(lip.0, lip.1));
            assert!(others.into_iter().all(|o| from(color) < 0.7 * from(o)), "{color:06x} ไม่เหมือนสีอื่น");
            same(&out, &[forehead, cheek, sclera, tooth, lid, brow, back]);
        }

        let out = run(&img, Look { blush: 100.0, blush_color: 0xEE8095, ..all }, true);
        let pink = |im: &RgbImage| masks::chroma(im.get_pixel(at(0.17, 0.55).0, at(0.17, 0.55).1).0)[0];
        assert!(pink(&out) > pink(&img) + 2.0, "แก้มไปทางชมพู {} → {}", pink(&img), pink(&out));
        same(&out, &[forehead, sclera, tooth, lip, brow, back]);

        let out = run(&img, Look { eye_shadow: 100.0, eye_shadow_color: 0x7D5A86, ..all }, true);
        assert!(far(&out, lid, img.get_pixel(lid.0, lid.1).0) > 15.0, "เปลือกตามีสี");
        same(&out, &[forehead, cheek, sclera, tooth, lip, back]);

        let out = run(&img, Look { eye_liner: 100.0, ..all }, true);
        let darkest =
            |im: &RgbImage| (at(0.29, 0.36).1..at(0.29, 0.41).1).map(|y| lum(im, (at(0.25, 0.4).0, y)) as i32).min();
        assert!(darkest(&out) < darkest(&img).map(|v| v - 12), "{:?} → {:?}", darkest(&img), darkest(&out));
        same(&out, &[forehead, cheek, tooth, lip, brow, back]);

        let out = run(&img, Look { brows: 100.0, ..all }, true);
        assert!(lum(&out, brow) < lum(&img, brow) - 8.0);
        same(&out, &[forehead, cheek, sclera, tooth, lip, back]);

        let out = run(&img, Look { contour: 100.0, ..all }, true);
        let (nose, jaw) = (at(0.5, 0.54), at(0.1, 0.72));
        assert!(lum(&out, nose) > lum(&img, nose) + 5.0 && lum(&out, jaw) < lum(&img, jaw) - 8.0);
        same(&out, &[sclera, tooth, lip, brow, back]);
    }

    /// หน้าในเงาได้สีที่มืดลงตาม ไม่ใช่สีสดลอยออกมาจากหน้า
    #[test]
    fn makeup_takes_the_light_of_the_face() {
        let mut dark = with_lashes_and_brows();
        dark.pixels_mut().for_each(|p| p.0 = p.0.map(|v| (f64::from(v) * 0.4) as u8));
        let look = Look { lips: 100.0, lip_color: 0xD9614F, ..Default::default() };
        let (lit, shade) = (run(&with_lashes_and_brows(), look, true), run(&dark, look, true));
        let lip = at(0.5, 0.835);
        let share = |im: &RgbImage| lum(im, lip) / lum(im, at(0.5, 0.25));
        assert!((share(&lit) - share(&shade)).abs() < 0.08, "{} {}", share(&lit), share(&shade));
    }

    /// มือหรือผ้าบังปาก แว่นดำ: ไม่มีปากและเปลือกตาให้ทา
    #[test]
    fn makeup_is_not_painted_on_what_covers_the_face() {
        let p = frontal(FACE);
        let area = |of: &[usize]| Area::new(of.iter().map(|&i| p[i]).collect());
        let (lips, eyes) = (area(&LIPS), [area(&EYES[0]), area(&EYES[1])]);
        let covered = |mouth: [u8; 3]| {
            let mut img = with_lashes_and_brows();
            for (x, y, c) in img.enumerate_pixels_mut() {
                let q = [(f64::from(x) + 0.5) / 400.0, (f64::from(y) + 0.5) / 400.0];
                if lips.distance(q) < 0.03 {
                    *c = Rgb(mouth);
                } else if eyes.iter().any(|e| e.distance(q) < 0.045) {
                    *c = Rgb([32, 30, 34]);
                }
            }
            img
        };
        let look = Look { lips: 100.0, eye_shadow: 100.0, eye_liner: 100.0, ..Default::default() };
        for (what, color) in [("มือ", SKIN), ("หน้ากากขาว", [225, 230, 235])] {
            let img = covered(color);
            let out = run(&img, look, true);
            let most = img.as_raw().iter().zip(out.as_raw()).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(most <= Some(3), "{what}: เปลี่ยนมากสุด {most:?}");
        }
        assert_eq!(run(&portrait(), look, false), portrait(), "หาจุดไม่ได้ = ไม่แต่ง");
    }

    /// แว่นดำหรือตาหลับ: บริเวณตาเป็นสีเดียวทั้งหมด ไม่มีตาขาวให้ทำ · ปากปิดไม่มีฟัน
    #[test]
    fn nothing_is_painted_where_the_eye_or_teeth_cannot_be_seen() {
        let mut img = portrait();
        let p = frontal(FACE);
        let cover: Vec<Area> =
            [&EYES[0][..], &EYES[1], &MOUTH].map(|of| Area::new(of.iter().map(|&i| p[i]).collect())).into();
        for (x, y, c) in img.enumerate_pixels_mut() {
            let q = [(f64::from(x) + 0.5) / 400.0, (f64::from(y) + 0.5) / 400.0];
            if cover.iter().any(|a| a.distance(q) < 0.02) {
                *c = Rgb([35, 30, 32]);
            }
        }
        assert_eq!(run(&img, Look { eyes: 100.0, teeth: 100.0, ..Default::default() }, true), img);
    }
}
