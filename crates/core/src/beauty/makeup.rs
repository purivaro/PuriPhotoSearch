//! เมคอัพ (DECISIONS ข้อ 100): ลิปสติก ปัดแก้ม อายแชโดว์ อายไลเนอร์ คิ้ว คอนทัวร์
//!
//! - ทำหลังเครื่องมือของผิว ตา ฟัน ทีละหน้า · จุดบอกที่ สีและขอบในภาพบอกว่าใช่ไหม แบบเดียวกับ [`super`]: ฟัน มือที่บังปาก ผม แว่นดำ ไม่ถูกทา
//! - **แสงในภาพยังเป็นของภาพ:** สีที่เลือกคือสีบนผิวที่ได้แสงเต็ม หน้าที่อยู่ในเงาได้สีที่มืดลงตาม · เนื้อปาก ริ้ว และประกายยังอยู่
//! - สีเก็บเป็นค่าสีเอง (ไม่ใช่เลขของจานสี) จานสีใน UI เปลี่ยนได้โดยรูปที่แต่งไว้ไม่เปลี่ยน

use super::{dist, luma, quantile, Area, Face, Point};
use crate::face_shape::{mean, Frame, BROWS, CONTOUR, EYES, LIPS, MOUTH, NOSE_TIP, NOSTRILS};
use crate::local::follow_edges;
use crate::masks;
use crate::retouch::{smoothstep, Look};
use rayon::prelude::*;

/// ความสว่างของผิวที่ได้แสงเต็ม: สีที่เลือกคือสีที่เห็นบนผิวแบบนี้
const LIT: f32 = 190.0;
/// สีเมื่อไม่ได้เลือก
const LIP: u32 = 0xB8475A;
const BLUSH: u32 = 0xEE8095;
const SHADOW: u32 = 0x8A5A44;

/// สีที่ทา: Y Cb Cr
struct Paint([f32; 3]);

impl Paint {
    fn of(color: u32, otherwise: u32) -> Paint {
        let c = if color == 0 { otherwise } else { color };
        let rgb = [(c >> 16) as u8, (c >> 8) as u8, c as u8];
        let [cb, cr] = masks::chroma(rgb);
        Paint([luma(rgb) as f32, cb as f32, cr as f32])
    }

    /// Cb Cr ของสีนี้ที่ความสว่าง `y` (สีเดิม มืดลงหรือสว่างขึ้น)
    fn at(&self, y: f32) -> [f32; 2] {
        let scale = (y / self.0[0].max(1.0)).clamp(0.0, 1.25);
        [128.0 + (self.0[1] - 128.0) * scale, 128.0 + (self.0[2] - 128.0) * scale]
    }
}

/// เส้นผ่านจุดที่ให้มา พร้อมตำแหน่งบนเส้น 0–1
pub(super) fn along(line: &[Point], p: Point) -> (f64, f64) {
    let n = (line.len() - 1) as f64;
    let mut best = (f64::MAX, 0.0);
    for (k, s) in line.windows(2).enumerate() {
        let (ab, ap) = ([s[1][0] - s[0][0], s[1][1] - s[0][1]], [p[0] - s[0][0], p[1] - s[0][1]]);
        let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-18)).clamp(0.0, 1.0);
        let d = (ap[0] - ab[0] * t).hypot(ap[1] - ab[1] * t);
        if d < best.0 {
            best = (d, (k as f64 + t) / n);
        }
    }
    best
}

impl Face {
    pub(super) fn make_up(&mut self, look: &Look) {
        let Some(points) = self.shape.clone() else { return };
        let Some(frame) = Frame::of(&points) else { return };
        let of = |v: f64| (v / 100.0) as f32;
        if look.contour > 0.0 {
            self.contour(of(look.contour), &points, &frame);
        }
        if look.blush > 0.0 {
            self.blush(of(look.blush), &Paint::of(look.blush_color, BLUSH), &points, &frame);
        }
        if look.brows > 0.0 {
            self.brows(of(look.brows), frame.gap);
        }
        if look.eye_shadow > 0.0 {
            self.eye_shadow(of(look.eye_shadow), &Paint::of(look.eye_shadow_color, SHADOW), &points);
        }
        if look.eye_liner > 0.0 {
            self.eye_liner(of(look.eye_liner), &points, &frame);
        }
        if look.lips > 0.0 {
            self.lips(of(look.lips), &Paint::of(look.lip_color, LIP), &points);
        }
    }

    /// แสงบนหน้านี้เทียบกับผิวที่ได้แสงเต็ม
    fn light(&self) -> f32 {
        (self.tone[0] / LIT).clamp(0.15, 1.15)
    }

    /// จุดของแต่ละพิกเซลในกรอบของใบหน้า → น้ำหนัก
    fn by_place(&self, frame: &Frame, weight: impl Fn(Point) -> f64 + Sync) -> Vec<f32> {
        self.at.par_iter().map(|p| weight(frame.inside([f64::from(p[0]), f64::from(p[1])])) as f32).collect()
    }

    /// ทาสี: สีเข้าหา `paint` ที่ความสว่างของพิกเซลนั้น
    fn tint(&mut self, paint: &Paint, weight: &[f32]) {
        let y = &self.y;
        self.cb.par_iter_mut().enumerate().for_each(|(i, c)| *c += weight[i] * (paint.at(y[i])[0] - *c));
        self.cr.par_iter_mut().enumerate().for_each(|(i, c)| *c += weight[i] * (paint.at(y[i])[1] - *c));
    }

    /// ลิปสติก: ริมฝีปากบนและล่าง ขอบตามขอบปากในภาพ ฟันและลิ้นไม่โดน
    fn lips(&mut self, k: f32, paint: &Paint, p: &[Point]) {
        let (Some(outer), Some(inner)) = (self.area(&LIPS), self.area(&MOUTH)) else { return };
        let width = dist(p[LIPS[0]], p[LIPS[6]]).max(1e-9);
        let open = smoothstep(0.02, 0.06, inner.area() / (width * width));
        let shape: Vec<f32> = self
            .at
            .par_iter()
            .map(|q| (outer.weight(*q, 0.0, 0.04 * width) * (1.0 - open * inner.weight(*q, 0.0, 0.04 * width))) as f32)
            .collect();
        let core: Vec<usize> = (0..shape.len()).filter(|&i| shape[i] > 0.9).collect();
        if core.len() < 12 {
            return;
        }
        let middle = |v: &[f32]| quantile(&mut core.iter().map(|&i| v[i]).collect::<Vec<_>>(), 0.5);
        let lip = [middle(&self.y), middle(&self.cb), middle(&self.cr)];
        // ปากแดงหรือเข้มกว่าผิว · เหมือนผิวทุกอย่าง = มือหรืออะไรบังอยู่
        let seen = smoothstep(0.5, 4.0, f64::from((lip[2] - self.tone[2]) + 0.15 * (self.tone[0] - lip[0]).abs()));
        // ฟัน (และหน้ากาก) ซีดกว่าปากมาก
        let red = (lip[2] - 128.0).max(6.0);
        let guide: Vec<f32> =
            self.y.par_iter().zip(&self.cr).map(|(y, cr)| (0.6 * (255.0 - y) + 2.0 * (cr - 128.0)) / 255.0).collect();
        let size = (0.35 * width / dist(p[EYES[0][0]], p[EYES[1][0]]).max(1e-9) * 0.25 * self.size).max(2.0);
        let edge = follow_edges(&guide, &shape, self.w, self.h, size.round() as usize, 2e-4);
        let weight: Vec<f32> = (0..shape.len())
            .into_par_iter()
            .map(|i| {
                let snapped = edge[i].clamp(0.0, 1.0);
                let reach = outer.weight(self.at[i], 0.05 * width, 0.05 * width);
                let teeth = open * inner.weight(self.at[i], -0.01 * width, 0.03 * width);
                let near = shape[i].max(snapped * (reach * (1.0 - teeth)) as f32);
                let here = near.min(snapped * 1.15).min(1.0);
                let pale = smoothstep(0.45, 0.8, f64::from((self.cr[i] - 128.0) / red)) as f32;
                here * pale * seen as f32
            })
            .collect();
        // ความสว่างของปากเข้าหาสีที่เลือกในแสงของหน้านี้ เนื้อปากและประกายยังเป็นสัดส่วนเดิม
        let to = paint.0[0] * self.light();
        let gain = (to / lip[0].max(8.0)).clamp(0.35, 1.5);
        self.y.par_iter_mut().zip(&weight).for_each(|(y, w)| *y *= 1.0 + w * k * 0.8 * (gain - 1.0));
        let weight: Vec<f32> = weight.iter().map(|w| w * k * 0.95).collect();
        self.tint(paint, &weight);
    }

    /// ปัดแก้ม: เนินแก้มสองข้าง เฉียงขึ้นไปทางขมับ จางลงทุกทิศ เฉพาะบนผิว
    fn blush(&mut self, k: f32, paint: &Paint, p: &[Point], frame: &Frame) {
        let p: Vec<Point> = p.iter().map(|p| frame.inside(*p)).collect();
        let cheeks: Vec<(Point, Point, f64)> = [(0, 0, -1.0), (1, 6, 1.0)]
            .into_iter()
            .map(|(eye, corner, side): (usize, usize, f64)| {
                let (top, low) = (mean(&p, &EYES[eye])[1], p[LIPS[corner]][1]);
                let y = top + (low - top) * 0.52;
                let inner = p[NOSTRILS[corner]][0];
                // ขอบหน้าข้างนั้นที่ระดับแก้ม
                let edge = CONTOUR.iter().map(|&i| p[i]).filter(|q| (q[0] - inner) * side > 0.0);
                let edge =
                    edge.min_by(|a, b| (a[1] - y).abs().total_cmp(&(b[1] - y).abs())).map_or(inner + side, |q| q[0]);
                let wide = (edge - inner).abs();
                // แก้มข้างที่หันไปเห็นแคบ ปัดน้อยลงตาม
                ([inner + side * wide * 0.56, y], [wide * 0.72, 0.5], side * smoothstep(0.15, 0.45, wide))
            })
            .collect();
        let skin = self.whole_skin();
        let place = self.by_place(frame, |q| {
            cheeks.iter().fold(0.0, |sum, (c, r, side)| {
                let d = [(q[0] - c[0]) * side.signum(), q[1] - c[1]];
                let (a, b) = (d[0] * 0.92 - d[1] * 0.39, d[1] * 0.92 + d[0] * 0.39);
                let away = (a / r[0].max(0.05)).powi(2) + (b / r[1]).powi(2);
                sum + side.abs() * (1.0 - away).max(0.0).powi(2)
            })
        });
        let weight: Vec<f32> = place.par_iter().zip(&skin).map(|(a, s)| a * s * k).collect();
        self.y.par_iter_mut().zip(&weight).for_each(|(y, w)| *y *= 1.0 - 0.06 * w);
        self.tint(paint, &weight.iter().map(|w| w * 0.4).collect::<Vec<_>>());
    }

    /// อายแชโดว์: เปลือกตาบน เข้มที่ขอบตา จางขึ้นไปทางคิ้ว
    fn eye_shadow(&mut self, k: f32, paint: &Paint, p: &[Point]) {
        for (e, eye) in EYES.iter().enumerate() {
            let Some((lid, up, rise)) = upper_lid(p, e) else { continue };
            let Some(eye) = self.area(eye) else { return };
            let width = dist(lid[0], lid[4]);
            let band = |share: f64| {
                let heights = [0.75, 0.95, 1.0, 0.9, 0.6].map(|s| s * share * rise);
                // หางตาเลยออกไปเล็กน้อย
                let out = [lid[0][0] + (lid[0][0] - lid[4][0]) * 0.1, lid[0][1] + (lid[0][1] - lid[4][1]) * 0.1];
                let base = [out, lid[1], lid[2], lid[3], lid[4]];
                let top = (0..5).rev().map(|i| [base[i][0] + up[0] * heights[i], base[i][1] + up[1] * heights[i]]);
                Area::new(base.into_iter().chain(top).collect())
            };
            let (near, far) = (band(0.45), band(0.85));
            let place: Vec<f32> = self
                .at
                .par_iter()
                .map(|q| {
                    let w = 0.5 * near.weight(*q, 0.0, 0.2 * width) + 0.5 * far.weight(*q, 0.0, 0.35 * width);
                    (w * (1.0 - eye.weight(*q, 0.0, 0.05 * width))) as f32
                })
                .collect();
            let Some(seen) = self.lid_seen(&place) else { continue };
            let light = self.light();
            let weight: Vec<f32> = place.into_iter().map(|w| w * k * seen).collect();
            let gain = (paint.0[0] * light / self.tone[0]).clamp(0.3, 1.1);
            self.y.par_iter_mut().zip(&weight).for_each(|(y, w)| *y *= 1.0 + 0.8 * w * (gain - 1.0));
            self.tint(paint, &weight.iter().map(|w| w * 0.9).collect::<Vec<_>>());
        }
    }

    /// เปลือกตาที่เห็นเป็นผิวจริงแค่ไหน 0–1 (แว่นดำ ผมบัง = 0) — None = เล็กเกินไป
    fn lid_seen(&self, place: &[f32]) -> Option<f32> {
        let inside: Vec<usize> = (0..place.len()).filter(|&i| place[i] > 0.35).collect();
        if inside.len() < 6 {
            return None;
        }
        let middle = |v: &[f32]| quantile(&mut inside.iter().map(|&i| v[i]).collect::<Vec<_>>(), 0.5);
        let [y, cb, cr] = [middle(&self.y), middle(&self.cb), middle(&self.cr)];
        let off = f64::from((cb - self.tone[1]).hypot(cr - self.tone[2]));
        let dark = f64::from(y / self.tone[0].max(1.0));
        Some((smoothstep(0.3, 0.5, dark) * (1.0 - smoothstep(14.0, 24.0, off))) as f32)
    }

    /// อายไลเนอร์: เส้นตามโคนขนตาบนในภาพ บางที่หัวตา หนาที่หางตา และตวัดเล็กน้อย
    fn eye_liner(&mut self, k: f32, p: &[Point], frame: &Frame) {
        for e in 0..2 {
            let Some((lid, up, _)) = upper_lid(p, e) else { continue };
            let width = dist(lid[0], lid[4]);
            let Some((line, depth)) = self.lash_line(&lid, up, width) else { continue };
            // ไม่เห็นเส้นขนตา (แว่นดำ ผมบัง เบลอ) = ไม่วาด
            let seen = smoothstep(0.1, 0.25, f64::from(depth)) as f32;
            if seen <= 0.0 {
                continue;
            }
            // ตวัดหางตา: ต่อแนวเส้นออกไป เชิดขึ้นเล็กน้อย
            let out = [(line[0][0] - line[8][0]) / width, (line[0][1] - line[8][1]) / width];
            let wing = [
                line[0][0] + (out[0] * 0.13 + up[0] * 0.05) * width,
                line[0][1] + (out[1] * 0.13 + up[1] * 0.05) * width,
            ];
            let full: Vec<Point> = std::iter::once(wing).chain(line).collect();
            // หนึ่งพิกเซลในหน่วยเดียวกับจุด: เส้นไม่บางกว่าที่ภาพนี้แสดงได้
            let px = frame.gap / (0.45 * self.size).max(1.0);
            let weight: Vec<f32> = self
                .at
                .par_iter()
                .map(|q| {
                    let (d, t) = along(&full, [f64::from(q[0]), f64::from(q[1])]);
                    let thick = width * (0.03 * (1.0 - t) + 0.01) * smoothstep(-0.02, 0.12, t).max(0.25);
                    let soft = (0.03 * width).max(px);
                    (1.0 - smoothstep(thick, thick + soft, d)) as f32 * k * seen
                })
                .collect();
            let dark = (self.tone[0] * 0.13).max(8.0);
            self.y.par_iter_mut().zip(&weight).for_each(|(y, w)| *y += w * 0.9 * (dark - *y).min(0.0));
            self.cb.par_iter_mut().zip(&weight).for_each(|(c, w)| *c += w * 0.8 * (128.0 - *c));
            self.cr.par_iter_mut().zip(&weight).for_each(|(c, w)| *c += w * 0.8 * (130.0 - *c));
        }
    }

    /// แนวโคนขนตาบนในภาพ (เก้าจุดจากหางตาไปหัวตา) และความเข้มของมันเทียบกับผิว 0–1: จุดของตัวหาจุดเลื่อนได้เท่าความหนาของเส้น
    /// จึงหาแนวที่เข้มที่สุดใกล้ ๆ แล้วเกลี่ยให้ต่อเนื่อง
    fn lash_line(&self, lid: &[Point; 5], up: Point, width: f64) -> Option<(Vec<Point>, f32)> {
        let start: Vec<Point> = (0..9)
            .map(|k| {
                let (a, b, t) = (lid[k / 2], lid[(k / 2 + 1).min(4)], (k % 2) as f64 / 2.0);
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
            })
            .collect();
        const REACH: i32 = 6;
        let best: Vec<(f64, f32)> = start
            .iter()
            .map(|s| {
                let step = 0.12 / f64::from(REACH) * width;
                let values = (-REACH..=REACH).filter_map(|n| {
                    let d = f64::from(n) * step;
                    let y = self.luma_at([s[0] + up[0] * d, s[1] + up[1] * d])?;
                    Some((d, y * (1.0 + 0.25 * (d / (0.12 * width)).powi(2) as f32)))
                });
                values.min_by(|a, b| a.1.total_cmp(&b.1))
            })
            .collect::<Option<_>>()?;
        let moved = |k: usize| {
            let near = &best[k.saturating_sub(2)..(k + 3).min(9)];
            near.iter().map(|b| b.0).sum::<f64>() / near.len() as f64
        };
        let line = (0..9).map(|k| [start[k][0] + up[0] * moved(k), start[k][1] + up[1] * moved(k)]).collect();
        let depth = quantile(&mut best.iter().map(|b| b.1).collect::<Vec<_>>(), 0.5);
        // ผิวเหนือเส้น
        let lid_skin: Vec<f32> = start
            .iter()
            .filter_map(|s| self.luma_at([s[0] + up[0] * 0.3 * width, s[1] + up[1] * 0.3 * width]))
            .collect();
        let skin = (!lid_skin.is_empty()).then(|| quantile(&mut lid_skin.clone(), 0.5))?;
        Some((line, (skin - depth) / self.tone[0].max(1.0)))
    }

    /// ความสว่างที่จุดบนภาพเดิม (พิกเซลที่ใกล้ที่สุด)
    fn luma_at(&self, p: Point) -> Option<f32> {
        // ค้นจากแถวและช่องที่ใกล้: พิกัดของพิกเซลเรียงเป็นระเบียบ (ภาพหมุนหรือเนื้อภาพขยับก็ยังต่อเนื่อง) ไล่ลงตามระยะจนถึงที่ใกล้สุด
        let far = |i: usize| (f64::from(self.at[i][0]) - p[0]).powi(2) + (f64::from(self.at[i][1]) - p[1]).powi(2);
        let (mut x, mut y, mut step) = (self.w / 2, self.h / 2, (self.w.max(self.h) / 4).max(1));
        let mut here = far(y * self.w + x);
        loop {
            let around = [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)].map(|(dx, dy)| {
                let nx = (x as i64 + dx * step as i64).clamp(0, self.w as i64 - 1) as usize;
                let ny = (y as i64 + dy * step as i64).clamp(0, self.h as i64 - 1) as usize;
                (far(ny * self.w + nx), nx, ny)
            });
            let best = around.into_iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
            if best.0 < here {
                (here, x, y) = best;
            } else if step > 1 {
                step /= 2;
            } else {
                break;
            }
        }
        // ไกลกว่าหนึ่งพิกเซลครึ่ง = อยู่นอกภาพ
        let pixel = dist(self.at[0].map(f64::from), self.at[1].map(f64::from));
        (here.sqrt() <= 1.5 * pixel).then(|| self.y[y * self.w + x])
    }

    /// คิ้ว: ขนคิ้วเข้มขึ้น ส่วนที่บางเติมอ่อน ๆ ตามทรงเดิม
    fn brows(&mut self, k: f32, gap: f64) {
        for brow in &BROWS {
            let Some(area) = self.area(brow) else { return };
            let place = self.weights(&area, 0.0, 0.09 * gap);
            let inside: Vec<usize> = (0..place.len()).filter(|&i| place[i] > 0.6).collect();
            if inside.len() < 12 {
                continue;
            }
            let hair = quantile(&mut inside.iter().map(|&i| self.y[i]).collect::<Vec<_>>(), 0.12);
            // คิ้วในแสงของหน้านี้ ไม่ดำกว่าที่คิ้วจริงเป็น
            let to = hair.min(self.tone[0] * 0.42);
            let bare = &self.bare;
            let weight: Vec<f32> = place.par_iter().zip(bare).map(|(a, b)| a * k * (1.0 - 0.45 * b)).collect();
            self.y.par_iter_mut().zip(&weight).for_each(|(y, w)| *y += w * 0.55 * (to - *y).min(0.0));
            self.cb.par_iter_mut().zip(&weight).for_each(|(c, w)| *c += w * 0.5 * (124.0 - *c));
            self.cr.par_iter_mut().zip(&weight).for_each(|(c, w)| *c += w * 0.5 * (133.0 - *c));
        }
    }

    /// คอนทัวร์: สันจมูก หน้าผาก ใต้ตา ปลายคางสว่างขึ้น ข้างแก้ม แนวกราม ข้างจมูกเข้มลง — นุ่มและกว้าง ไม่เป็นเส้น
    fn contour(&mut self, k: f32, p: &[Point], frame: &Frame) {
        let p: Vec<Point> = p.iter().map(|p| frame.inside(*p)).collect();
        let (tip, chin) = (p[NOSE_TIP], p[CONTOUR[16]]);
        let bridge = [[tip[0] * 0.15, 0.02], [tip[0], tip[1]]];
        let jaw = Area::new(CONTOUR.iter().map(|&i| p[i]).collect());
        let glow = |q: Point, c: Point, r: Point| {
            (1.0 - ((q[0] - c[0]) / r[0]).powi(2) - ((q[1] - c[1]) / r[1]).powi(2)).max(0.0).powi(2)
        };
        let eyes = [mean(&p, &EYES[0]), mean(&p, &EYES[1])];
        let place = self.by_place(frame, |q| {
            let (d, t) = along(&bridge, q);
            let ends = smoothstep(0.0, 0.15, t) * (1.0 - 0.5 * smoothstep(0.85, 1.0, t));
            let nose = (1.0 - (d / 0.1).powi(2)).max(0.0) * ends;
            let beside = (1.0 - ((d - 0.2) / 0.09).powi(2)).max(0.0)
                * smoothstep(0.15, 0.4, t)
                * (1.0 - smoothstep(0.7, 0.95, t));
            let light = nose
                + 0.8 * glow(q, [tip[0] * 0.2, -0.75], [0.6, 0.35])
                + 0.7 * glow(q, [chin[0], chin[1] - 0.18], [0.28, 0.2])
                + 0.6 * eyes.iter().map(|e| glow(q, [e[0] * 1.02, e[1] + 0.38], [0.42, 0.26])).sum::<f64>();
            // ขอบหน้าใต้ระดับตา: แก้มตอบถึงกราม
            let side = 1.0 - smoothstep(0.02, 0.34, (-jaw.distance(q)).max(0.0));
            let side =
                side * smoothstep(0.15, 0.7, q[1]) * (1.0 - 0.6 * smoothstep(0.1, 0.45, 0.45 - (q[0] - chin[0]).abs()));
            light.min(1.0) * 0.5 - (side + 0.35 * beside).min(1.0)
        });
        let skin = self.whole_skin();
        let weight: Vec<f32> = place.par_iter().zip(&skin).map(|(a, s)| a * s * k).collect();
        let gain: Vec<f32> = (self.y.par_iter_mut().zip(&weight))
            .map(|(y, w)| {
                // สว่างขึ้นแบบโทนกลาง ไม่จ้าเพิ่มตรงที่สว่างจัดอยู่แล้ว
                let to = if *w > 0.0 { *y + w * 0.3 * *y * (1.0 - *y / 255.0) } else { *y * (1.0 + 0.26 * w) };
                let gain = to / y.max(1.0);
                *y = to;
                gain
            })
            .collect();
        self.cb.par_iter_mut().zip(&gain).for_each(|(c, g)| *c = 128.0 + (*c - 128.0) * g.sqrt());
        self.cr.par_iter_mut().zip(&gain).for_each(|(c, g)| *c = 128.0 + (*c - 128.0) * g.sqrt());
    }
}

/// เปลือกตาบนของตาข้าง `e`: ขอบตาจากหางตาไปหัวตา ทิศขึ้นไปทางคิ้ว และระยะถึงคิ้ว
fn upper_lid(p: &[Point], e: usize) -> Option<([Point; 5], Point, f64)> {
    let eye = EYES[e];
    let lid = [0, 1, 2, 3, 4].map(|i| p[eye[i]]);
    let width = dist(lid[0], lid[4]);
    let (brow, middle) = (mean(p, &BROWS[e]), mean(p, &eye));
    let along = [(lid[4][0] - lid[0][0]) / width, (lid[4][1] - lid[0][1]) / width];
    let to = [brow[0] - middle[0], brow[1] - middle[1]];
    let up = if to[0] * -along[1] + to[1] * along[0] > 0.0 { [-along[1], along[0]] } else { [along[1], -along[0]] };
    let rise = to[0] * up[0] + to[1] * up[1];
    (width > 1e-9 && rise > 0.0).then_some((lid, up, rise.min(0.9 * width)))
}
