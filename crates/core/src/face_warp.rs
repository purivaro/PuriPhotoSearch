//! ปรับรูปตา จมูก คาง ปาก (DECISIONS ข้อ 99): ขยับเนื้อภาพรอบจุดบนใบหน้าแบบนุ่ม หมดลงก่อนถึงส่วนอื่นของหน้า
//!
//! - คิดในกรอบของใบหน้าเอง: จุดเริ่มกลางตาสองข้าง แกนนอนตามแนวตา หน่วย = ระยะระหว่างตา — หน้าเอียง หน้าใกล้ หน้าไกล ได้ผลแบบเดียวกัน
//! - ทุกสูตรบอกว่าจุดในภาพผล**นำสีมาจาก**จุดไหน และชันไม่ถึง 1 เนื้อภาพจึงไม่พับทับกัน (มีเทสต์ที่ค่าสุดทุกแถบพร้อมกัน)

use crate::face_shape::{CONTOUR, EYES, LIPS, NOSTRILS};
use crate::retouch::{smoothstep, Look};

type Point = [f64; 2];

/// ระยะที่ค่า 100 ขยับ (สัดส่วนที่ขยายหรือย่อ · จำนวนเท่าของระยะระหว่างตา)
const EYE_GROW: f64 = 0.3;
const NOSE_SLIM: f64 = 0.38;
const CHIN_MOVE: f64 = 0.16;
const MOUTH_GROW: f64 = 0.26;
/// มุมปาก: ออกข้าง และขึ้น
const SMILE: Point = [0.035, 0.1];

/// การขยับหนึ่งอย่าง (หน่วยของใบหน้า)
enum Move {
    /// ขยาย (+) หรือย่อ (−) รอบจุด หมดที่ขอบวงรี
    Scale { at: Point, radius: Point, by: f64 },
    /// บีบเข้าหาแนวกลางตามแนวนอน เต็มที่ระดับ `y` หมดที่ระดับ `top` และ `end`
    Pinch { x: f64, radius: f64, top: f64, y: f64, end: f64, by: f64 },
    /// เลื่อนทั้งวง `by` หมดที่รัศมี
    Shift { at: Point, radius: f64, by: Point },
    /// เลื่อนคางตามแนวตั้ง: เต็มที่ปลายคาง หมดที่ใต้ปาก ใต้คาง และสองข้างกราม
    Chin { x: f64, top: f64, y: f64, by: f64 },
}

/// ใต้ปลายคางและข้างกรามที่ยังขยับตาม
const CHIN_BELOW: f64 = 0.7;
const CHIN_SIDE: (f64, f64) = (0.25, 1.15);

/// นุ่มจาก 1 ที่กลางวงถึง 0 ที่ขอบ · `r2` = ระยะยกกำลังสองเทียบกับรัศมี
fn bump(r2: f64) -> f64 {
    let k = (1.0 - r2).max(0.0);
    k * k
}
/// ค่ามากสุดของ r·bump(r²)
const BUMP_REACH: f64 = 0.2862;

impl Move {
    fn source(&self, [x, y]: Point) -> Point {
        match *self {
            Move::Scale { at, radius, by } => {
                let d = [x - at[0], y - at[1]];
                let k = by * bump((d[0] / radius[0]).powi(2) + (d[1] / radius[1]).powi(2));
                [x - d[0] * k, y - d[1] * k]
            }
            Move::Pinch { x: cx, radius, top, y: at, end, by } => {
                let d = x - cx;
                let level = smoothstep(top, at, y) * (1.0 - smoothstep(at, end, y));
                [x + d * by * level * bump((d / radius).powi(2)), y]
            }
            Move::Shift { at, radius, by } => {
                let k = bump(((x - at[0]).powi(2) + (y - at[1]).powi(2)) / (radius * radius));
                [x - by[0] * k, y - by[1] * k]
            }
            Move::Chin { x: cx, top, y: chin, by } => {
                let level = smoothstep(top, chin, y) * (1.0 - smoothstep(chin, chin + CHIN_BELOW, y));
                [x, y - by * level * (1.0 - smoothstep(CHIN_SIDE.0, CHIN_SIDE.1, (x - cx).abs()))]
            }
        }
    }

    /// กรอบที่ขยับ x0 y0 x1 y1 และระยะมากสุดที่ขยับ
    fn extent(&self) -> ([f64; 4], f64) {
        match *self {
            Move::Scale { at, radius, by } => (
                [at[0] - radius[0], at[1] - radius[1], at[0] + radius[0], at[1] + radius[1]],
                by.abs() * BUMP_REACH * radius[0].max(radius[1]),
            ),
            Move::Pinch { x, radius, top, end, by, .. } => {
                ([x - radius, top, x + radius, end], by.abs() * BUMP_REACH * radius)
            }
            Move::Shift { at, radius, by } => {
                ([at[0] - radius, at[1] - radius, at[0] + radius, at[1] + radius], by[0].hypot(by[1]))
            }
            Move::Chin { x, top, y, by } => ([x - CHIN_SIDE.1, top, x + CHIN_SIDE.1, y + CHIN_BELOW], by.abs()),
        }
    }
}

/// การขยับทั้งหมดของใบหน้าหนึ่งใบ
pub(crate) struct Features {
    /// กลางตาสองข้าง และแกนตามแนวตา (หน่วยความสูงของภาพเดิม)
    at: Point,
    axis: Point,
    gap: f64,
    moves: Vec<Move>,
}

impl Features {
    /// `points` = จุดบนใบหน้า หน่วยความสูงของภาพเดิมทั้งสองแกน · None = ไม่ขยับอะไร
    pub(crate) fn of(points: &[Point], look: &Look) -> Option<Features> {
        if !look.reshapes() {
            return None;
        }
        let mean = |p: &[Point], of: &[usize]| {
            let n = of.len() as f64;
            [of.iter().map(|&i| p[i][0]).sum::<f64>() / n, of.iter().map(|&i| p[i][1]).sum::<f64>() / n]
        };
        let (l, r) = (mean(points, &EYES[0]), mean(points, &EYES[1]));
        let gap = (r[0] - l[0]).hypot(r[1] - l[1]);
        if gap <= 1e-6 {
            return None;
        }
        let mut f = Features {
            at: [(l[0] + r[0]) / 2.0, (l[1] + r[1]) / 2.0],
            axis: [(r[0] - l[0]) / gap, (r[1] - l[1]) / gap],
            gap,
            moves: vec![],
        };
        let p: Vec<Point> = points.iter().map(|p| f.inside(*p)).collect();
        let [eye_size, nose_slim, chin_length, mouth_size, smile] =
            [look.eye_size, look.nose_slim, look.chin_length, look.mouth_size, look.smile].map(|v| v / 100.0);
        let low = |of: &[usize]| of.iter().map(|&i| p[i][1]).fold(f64::MIN, f64::max);
        let (lips, left, right) = (mean(&p, &LIPS), p[LIPS[0]], p[LIPS[6]]);
        let mouth = (right[0] - left[0]).abs() / 2.0;
        if eye_size > 0.0 {
            f.moves.extend(EYES.map(|e| Move::Scale {
                at: mean(&p, &e),
                radius: [0.46, 0.42],
                by: eye_size * EYE_GROW,
            }));
        }
        if nose_slim > 0.0 {
            let (a, b) = (p[NOSTRILS[0]], p[NOSTRILS[6]]);
            let y = (a[1] + b[1]) / 2.0;
            let half = ((b[0] - a[0]).abs() / 2.0).clamp(0.2, 0.45);
            let lip = LIPS.iter().map(|&i| p[i][1]).fold(f64::MAX, f64::min).max(y + 0.12);
            f.moves.push(Move::Pinch {
                x: (a[0] + b[0]) / 2.0,
                radius: 2.2 * half,
                top: 0.1,
                y: y.max(0.3),
                end: lip + 0.05,
                by: nose_slim * NOSE_SLIM,
            });
        }
        if chin_length != 0.0 {
            let chin = p[CONTOUR[16]];
            let top = low(&LIPS) + 0.04;
            // คางที่เห็นสั้น (ก้ม หัวเราะ) ขยับได้น้อยลงตามส่วน
            let room = ((chin[1] - top) / 0.4).clamp(0.0, 1.0);
            let by = chin_length * CHIN_MOVE * room;
            if room > 0.25 {
                f.moves.push(Move::Chin { x: chin[0], top, y: chin[1] + by, by });
            }
        }
        if mouth_size != 0.0 {
            let radius = [(1.75 * mouth).clamp(0.45, 0.85), (1.25 * mouth).clamp(0.32, 0.55)];
            f.moves.push(Move::Scale { at: lips, radius, by: mouth_size * MOUTH_GROW });
        }
        if smile > 0.0 {
            let by = |side: f64| [side * smile * SMILE[0], -smile * SMILE[1]];
            f.moves.extend([(left, by(-1.0)), (right, by(1.0))].map(|(c, by)| Move::Shift {
                at: [c[0] + by[0], c[1] + by[1]],
                radius: 0.4,
                by,
            }));
        }
        (!f.moves.is_empty()).then_some(f)
    }

    /// จุดบนภาพ → กรอบของใบหน้า
    fn inside(&self, p: Point) -> Point {
        let (d, [ax, ay]) = ([p[0] - self.at[0], p[1] - self.at[1]], self.axis);
        [(d[0] * ax + d[1] * ay) / self.gap, (d[1] * ax - d[0] * ay) / self.gap]
    }

    fn outside(&self, [x, y]: Point) -> Point {
        let [ax, ay] = self.axis;
        [self.at[0] + (x * ax - y * ay) * self.gap, self.at[1] + (x * ay + y * ax) * self.gap]
    }

    /// จุดในภาพผลนำสีมาจากจุดไหน (หน่วยความสูงของภาพเดิม)
    pub(crate) fn source(&self, p: Point) -> Point {
        let here = self.inside(p);
        let from = self.moves.iter().fold(here, |q, m| m.source(q));
        // ไม่ขยับ = จุดเดิมเป๊ะ ไม่ผ่านการแปลงไปกลับ
        if from == here {
            p
        } else {
            self.outside(from)
        }
    }

    /// กรอบบนภาพที่อาจขยับ x0 y0 x1 y1 และระยะมากสุดที่ขยับ (หน่วยความสูงของภาพเดิม)
    pub(crate) fn extent(&self) -> ([f64; 4], f64) {
        let mut out = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        let reach = self.moves.iter().map(|m| m.extent().1).sum::<f64>();
        for m in &self.moves {
            let [x0, y0, x1, y1] = m.extent().0;
            for q in [[x0, y0], [x1, y0], [x0, y1], [x1, y1]] {
                let [x, y] = self.outside(q);
                let grow = reach * self.gap;
                out = [out[0].min(x - grow), out[1].min(y - grow), out[2].max(x + grow), out[3].max(y + grow)];
            }
        }
        (out, reach * self.gap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::face_shape::frontal;

    /// หน้าตรงในกรอบที่สัดส่วนใกล้หน้าจริง
    fn face() -> Vec<Point> {
        frontal([0.3, 0.2, 0.4, 0.5])
    }

    fn strongest(signed: f64) -> Look {
        Look {
            eye_size: 100.0,
            nose_slim: 100.0,
            chin_length: signed,
            mouth_size: signed,
            smile: 100.0,
            ..Default::default()
        }
    }

    #[test]
    fn the_picture_never_folds_even_with_everything_at_its_strongest() {
        for signed in [100.0, -100.0] {
            let f = Features::of(&face(), &strongest(signed)).unwrap();
            let ([x0, y0, x1, y1], reach) = f.extent();
            let (n, e) = (240, 1e-5);
            for i in 0..=n {
                for j in 0..=n {
                    let t = |a: f64, b: f64, k: i32| a + (b - a) * f64::from(k) / f64::from(n);
                    let p = [t(x0, x1, i), t(y0, y1, j)];
                    let (o, a, b) = (f.source(p), f.source([p[0] + e, p[1]]), f.source([p[0], p[1] + e]));
                    let area = ((a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])) / (e * e);
                    assert!(area > 0.15, "พับที่ {p:?}: {area}");
                    let moved = (o[0] - p[0]).hypot(o[1] - p[1]);
                    assert!(moved <= reach + 1e-9, "ขยับเกินที่บอก {moved} > {reach}");
                    if i == 0 || j == 0 || i == n || j == n {
                        assert_eq!(o, p, "ขอบกรอบต้องไม่ขยับ");
                    }
                }
            }
        }
    }

    #[test]
    fn each_tool_moves_its_own_part_the_right_way() {
        let p = face();
        let of = |look: Look| Features::of(&p, &look).unwrap();
        // เนื้อภาพที่เห็นที่ `to` มาจากที่ใกล้ `from` กว่าเดิม
        let pulls = |f: &Features, to: Point, from: Point| {
            let s = f.source(to);
            (s[0] - from[0]).hypot(s[1] - from[1]) < (to[0] - from[0]).hypot(to[1] - from[1]) - 1e-4
        };
        let mean = |of: &[usize]| {
            let n = of.len() as f64;
            [of.iter().map(|&i| p[i][0]).sum::<f64>() / n, of.iter().map(|&i| p[i][1]).sum::<f64>() / n]
        };
        let (eye, mouth, chin) = (mean(&EYES[0]), mean(&LIPS), p[CONTOUR[16]]);
        let (corner, wing) = (p[LIPS[0]], p[NOSTRILS[0]]);

        let big_eyes = of(Look { eye_size: 80.0, ..Default::default() });
        assert!(pulls(&big_eyes, p[EYES[0][0]], eye), "ที่หางตาเห็นเนื้อภาพที่ใกล้กลางตากว่า = ตาโตขึ้น");
        assert_eq!(big_eyes.source(mouth), mouth);
        assert_eq!(big_eyes.source(chin), chin);

        let nose = of(Look { nose_slim: 80.0, ..Default::default() });
        assert!(nose.source(wing)[0] < wing[0] - 1e-4, "ปีกจมูกแคบเข้า");
        assert_eq!(nose.source(eye), eye);

        let longer = of(Look { chin_length: 80.0, ..Default::default() });
        let shorter = of(Look { chin_length: -80.0, ..Default::default() });
        assert!(longer.source(chin)[1] < chin[1] - 1e-4 && shorter.source(chin)[1] > chin[1] + 1e-4);
        assert_eq!(longer.source(mouth), mouth);

        let big = of(Look { mouth_size: 80.0, ..Default::default() });
        let small = of(Look { mouth_size: -80.0, ..Default::default() });
        assert!(pulls(&big, corner, mouth));
        assert!(small.source(corner)[0] < corner[0] - 1e-4);

        let smile = of(Look { smile: 80.0, ..Default::default() });
        assert!(smile.source(corner)[1] > corner[1] + 1e-4, "ที่มุมปากเห็นเนื้อภาพจากข้างล่าง = มุมปากยกขึ้น");
        assert_eq!(smile.source(chin), chin);
    }

    #[test]
    fn a_tilted_face_moves_the_same_way_along_its_own_axes() {
        let (sin, cos) = 0.4_f64.sin_cos();
        let turn =
            |p: Point| [0.5 + (p[0] - 0.5) * cos - (p[1] - 0.5) * sin, 0.5 + (p[0] - 0.5) * sin + (p[1] - 0.5) * cos];
        let (look, upright) = (strongest(60.0), face());
        let (a, b) = (
            Features::of(&upright, &look).unwrap(),
            Features::of(&upright.iter().map(|p| turn(*p)).collect::<Vec<_>>(), &look).unwrap(),
        );
        for p in upright {
            let (want, got) = (turn(a.source(p)), b.source(turn(p)));
            assert!((want[0] - got[0]).hypot(want[1] - got[1]) < 1e-9);
        }
    }
}
