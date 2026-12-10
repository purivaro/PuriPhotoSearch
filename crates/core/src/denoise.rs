//! ลดนอยส์ (DECISIONS ข้อ 48): หดรายละเอียดเล็ก ๆ ของความสว่างและของสีแยกกัน ด้วย wavelet แบบไม่ย่อภาพ (à trous, B3 spline)
//!
//! ทำกับภาพ**ก่อน**ปรับแสงสี (ภาพตั้งต้นที่ยังไม่แต่ง): ค่าแถบเลื่อนเดียวกันจึงให้ผลเท่าเดิมไม่ว่าจะเร่งแสงภายหลังเท่าไร
//! และขั้นหลัง (Texture / Clarity / ความคม) ไม่ขยายนอยส์ที่ยังไม่ถูกลบ
//!
//! - **ความสว่าง:** แยกเป็นชั้นตามขนาด (1, 2, 4, 8 พิกเซลของภาพเต็ม) ค่าที่เล็กกว่าเกณฑ์ของชั้นถือเป็นนอยส์และถูกลบ
//!   ค่าที่ใหญ่กว่าสองเท่าของเกณฑ์ (ขอบและลวดลายจริง) ไม่ถูกแตะ ระหว่างนั้นไล่ระดับ · ตอนแยกชั้นไม่เกลี่ยข้ามจุดที่ค่าต่างกัน
//!   เกินสองเท่าของเกณฑ์ (edge-avoiding à trous) ขอบจึงไม่เบลอและสีไม่ไหลข้ามขอบ
//! - **สี:** ทำแบบเดียวกันกับส่วนต่างสีสองช่อง (แดง−สว่าง, น้ำเงิน−สว่าง) และมีชั้นที่ใหญ่กว่า (ถึง 16 พิกเซล) เพราะนอยส์สีเป็นปื้น
//!   ความสว่างไม่ถูกแตะ รายละเอียดจึงอยู่ครบ
//!
//! ขนาดของชั้นอ้างภาพเต็มที่ด้านยาว [`REFERENCE_LONG`] แบบเดียวกับความคม (ข้อ 36): ภาพย่อข้ามชั้นที่เล็กกว่าพิกเซลของมัน
//! (นอยส์ระดับนั้นหายไปกับการย่อแล้ว) ผลบนภาพย่อจึง**น้อยกว่า**บนไฟล์เต็มขนาด · ข้อจำกัดของวิธีนี้: ไฟล์ที่เล็กมาก
//! (ด้านยาวไม่ถึงราว 3000 พิกเซล) ถูกมองเหมือนภาพย่อ นอยส์ระดับพิกเซลของไฟล์แบบนั้นจึงลดได้น้อยกว่า

use crate::adjust::Denoise;
use rayon::prelude::*;

/// ด้านยาวของภาพเต็มที่ขนาดชั้นอ้างถึง (พิกเซล) — ค่าเดียวกับของความคม
const REFERENCE_LONG: f64 = 6000.0;
/// ระยะก้าวของแต่ละชั้นบนภาพเต็ม (พิกเซล) และขนาดของนอยส์ที่แถบเลื่อน 100 ลบได้ในชั้นนั้น (สัดส่วนของช่วง 0–1)
/// — ตั้งจากนอยส์ที่วัดในบริเวณเรียบของไฟล์ ARW ISO 5000 (Sony A7C II) ด้วย `examples/denoise_probe`: ราว 5 เท่าของ
/// ส่วนเบี่ยงเบนในชั้นนั้น (ค่า 50–75 จึงลบนอยส์ของ ISO 5000 ได้เกือบหมด) · สี 25 ซึ่งเป็นค่าตั้งต้นของ Lightroom ลบจุดสีของ
/// ISO ราว 2000 ได้เกือบหมด โดยจุดสีจริงเล็ก ๆ (คราบ ลายผ้า) ของรูป ISO ต่ำยังอยู่ — เกณฑ์ไม่ขึ้นกับ ISO ของรูป
pub const LUMA_LEVELS: [(f64, f64); 4] = [(1.0, 0.060), (2.0, 0.028), (4.0, 0.014), (8.0, 0.007)];
pub const CHROMA_LEVELS: [(f64, f64); 5] = [(1.0, 0.090), (2.0, 0.058), (4.0, 0.030), (8.0, 0.025), (16.0, 0.013)];
/// ชั้นที่ก้าวเล็กกว่านี้ (พิกเซลของภาพที่ทำ) ข้าม
const MIN_STEP: f64 = 0.5;
/// ค่าที่ใหญ่กว่าเกณฑ์กี่เท่าจึงไม่ถูกแตะเลย
const KEEP_FROM: f32 = 2.0;

const KERNEL: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];

/// ชั้นที่ใช้กับภาพที่ด้านยาวของกรอบเป็น `long` พิกเซล: (ระยะก้าวเป็นพิกเซลของภาพนี้, เกณฑ์ที่แถบเลื่อน 100)
pub fn levels(table: &[(f64, f64)], long: f64) -> Vec<(usize, f32)> {
    // ภาพที่ใหญ่กว่าภาพอ้างอิง (เช่นไฟล์ 61 ล้านพิกเซล): นอยส์ยังอยู่ที่ระดับพิกเซลของมัน — ชั้นไม่ขยายตาม
    let scale = (long / REFERENCE_LONG).min(1.0);
    let mut out: Vec<(usize, f32)> = Vec::new();
    for (full, threshold) in table {
        let step = full * scale;
        if step < MIN_STEP {
            continue;
        }
        let step = step.round().max(1.0) as usize;
        // ภาพย่อ: สองชั้นปัดได้ก้าวเดียวกัน — ทำครั้งเดียว ด้วยเกณฑ์ของชั้นที่ละเอียดกว่า
        if out.last().is_none_or(|(last, _)| *last != step) {
            out.push((step, *threshold as f32));
        }
    }
    out
}

/// ภาพใหญ่ลดนอยส์ทีละภาพ: ระหว่างทำใช้หน่วยความจำราว 30 ไบต์ต่อพิกเซล (24 ล้านพิกเซล ≈ 0.8 GB) — งานส่งออกทำ
/// พร้อมกันได้ถึง 4 รูป ถ้าไม่กันไว้จะบวกกันทุกรูป · แต่ละภาพใช้ทุกแกนอยู่แล้ว ทำทีละภาพจึงไม่ช้าลง
static LARGE: std::sync::Mutex<()> = std::sync::Mutex::new(());
const LARGE_PIXELS: usize = 8_000_000;

fn one_large_at_a_time(w: usize, h: usize) -> Option<std::sync::MutexGuard<'static, ()>> {
    // thread ของ rayon ไม่รอกัน: ระหว่างรองานย่อยมันหยิบงานอื่นมาทำได้ ถ้างานนั้นมารอตัวกันนี้อีกจะค้างตลอดไป
    if w * h < LARGE_PIXELS || rayon::current_thread_index().is_some() {
        return None;
    }
    Some(LARGE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// ระยะ (พิกเซล) ที่พิกเซลรอบ ๆ มีผลต่อพิกเซลหนึ่ง: แต่ละชั้นเกลี่ยไกลสองก้าว ต่อจากชั้นก่อน — ช่องขยาย 100%
/// (DECISIONS ข้อ 49) วาดเผื่อขอบเท่านี้
pub(crate) fn reach(long: f64, d: &Denoise) -> usize {
    let of = |on: bool, table: &[(f64, f64)]| -> usize {
        if on {
            levels(table, long).iter().map(|(step, _)| 2 * step).sum()
        } else {
            0
        }
    };
    of(d.luminance > 0.0, &LUMA_LEVELS).max(of(d.color > 0.0, &CHROMA_LEVELS))
}

/// เกลี่ยด้วย B3 spline 5 จุดที่ห่างกัน `step` (แถวแล้วคอลัมน์) **โดยไม่เกลี่ยข้ามขอบ**: จุดที่ค่าต่างจากจุดกลางเกิน `range`
/// แทบไม่ถูกนับ (น้ำหนัก 1 ÷ (1 + (ต่าง ÷ range)⁴)²) — ขอบและสีจริงจึงไม่ไหลเข้าหากัน · `range` = อนันต์ คือเกลี่ยธรรมดา
/// · ขอบภาพใช้ค่าที่ขอบ · แบ่งแถวให้ทุกแกน ผลเท่ากันทุกบิต
pub fn smooth(src: &[f32], w: usize, h: usize, step: usize, range: f32) -> Vec<f32> {
    let at = |i: usize, k: usize, n: usize| -> usize {
        (i as isize + (k as isize - 2) * step as isize).clamp(0, n as isize - 1) as usize
    };
    let scale = if range.is_finite() && range > 0.0 { 1.0 / (range * range) } else { 0.0 };
    let weight = move |k: usize, value: f32, center: f32| -> f32 {
        let q = (value - center) * (value - center) * scale;
        let fall = 1.0 + q * q;
        KERNEL[k] / (fall * fall)
    };
    let mut rows = vec![0f32; w * h];
    rows.par_chunks_mut(w).enumerate().for_each(|(y, line)| {
        let row = &src[y * w..y * w + w];
        for (x, o) in line.iter_mut().enumerate() {
            let (mut sum, mut total) = (0f32, 0f32);
            for k in 0..5 {
                let v = row[at(x, k, w)];
                let g = weight(k, v, row[x]);
                sum += g * v;
                total += g;
            }
            *o = sum / total;
        }
    });
    let mut out = vec![0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each_init(
        || vec![0f32; w],
        |total, (y, line)| {
            total.fill(0.0);
            let center = &rows[y * w..y * w + w];
            for k in 0..5 {
                let row = &rows[at(y, k, h) * w..at(y, k, h) * w + w];
                for (((o, t), v), c) in line.iter_mut().zip(total.iter_mut()).zip(row).zip(center) {
                    let g = weight(k, *v, *c);
                    *o += g * v;
                    *t += g;
                }
            }
            for (o, t) in line.iter_mut().zip(total.iter()) {
                *o /= t;
            }
        },
    );
    out
}

/// ค่าของชั้นหลังลบนอยส์: เล็กกว่า `t` = 0 · ใหญ่กว่า `KEEP_FROM`·`t` = เท่าเดิม · ระหว่างนั้นไล่ระดับ (ไม่มีรอยต่อ)
fn shrink(v: f32, t: f32) -> f32 {
    let size = v.abs();
    if size <= t {
        0.0
    } else if size >= KEEP_FROM * t {
        v
    } else {
        v.signum() * KEEP_FROM * (size - t) / (KEEP_FROM - 1.0)
    }
}

/// ลบนอยส์ของระนาบเดียวในที่ · `strength` คูณเกณฑ์ของทุกชั้น (0 = ไม่ทำ)
fn clean(plane: &mut [f32], w: usize, h: usize, levels: &[(usize, f32)], strength: f32) {
    if strength <= 0.0 || levels.is_empty() {
        return;
    }
    // ภาพ = ชั้นเกลี่ยสุดท้าย + ผลรวมของทุกชั้นรายละเอียด → ประกอบกลับจากชั้นรายละเอียดที่ลบนอยส์แล้ว
    let mut current = plane.to_vec();
    plane.fill(0.0);
    for (step, threshold) in levels {
        let t = threshold * strength;
        // ค่าที่ต่างกันเกินระดับที่ "ไม่ถูกแตะ" ถือเป็นขอบจริง — ไม่เกลี่ยข้าม
        let smoothed = smooth(&current, w, h, *step, KEEP_FROM * t);
        plane
            .par_iter_mut()
            .zip(current.par_iter().zip(smoothed.par_iter()))
            .for_each(|(p, (c, s))| *p += shrink(c - s, t));
        current = smoothed;
    }
    plane.par_iter_mut().zip(current.par_iter()).for_each(|(p, c)| *p += c);
}

/// ความสว่างของพิกเซล (Rec. 709) — สีคือ แดง−สว่าง และ น้ำเงิน−สว่าง
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// ลดนอยส์ภาพสามระนาบ (แดง เขียว น้ำเงิน ค่า 0–1 โดยประมาณ) ในที่ · `long` = ด้านยาวของกรอบก่อนตัดเป็นพิกเซลของภาพนี้
pub fn apply_planes(rgb: [&mut [f32]; 3], w: usize, h: usize, long: f64, d: &Denoise) {
    let [r, g, b] = rgb;
    let n = w * h;
    if !d.is_active() || n == 0 || r.len() < n || g.len() < n || b.len() < n {
        return;
    }
    // รายละเอียด: สูง = เกณฑ์ต่ำลง (เก็บลวดลายมากขึ้น นอยส์เหลือมากขึ้น) — 50 = เกณฑ์ตามแถบความสว่างพอดี
    let luma_strength = (d.luminance / 100.0 * (1.5 - d.detail / 100.0)) as f32;
    let chroma_strength = (d.color / 100.0) as f32;

    // ภาพเล็กจนทุกชั้นเล็กกว่าพิกเซล (ภาพย่อ): นอยส์ระดับนั้นหายไปกับการย่อแล้ว — ไม่แตะภาพ
    let (luma_levels, chroma_levels) = (levels(&LUMA_LEVELS, long), levels(&CHROMA_LEVELS, long));
    if (luma_levels.is_empty() || luma_strength <= 0.0) && (chroma_levels.is_empty() || chroma_strength <= 0.0) {
        return;
    }
    // แยกเป็น ความสว่าง + ส่วนต่างสีสองช่อง ในที่ของระนาบแดงและน้ำเงิน (ส่วนต่างคิดจากความสว่าง**ก่อน**ลบนอยส์
    // นอยส์ของความสว่างจึงไม่ไหลเข้าช่องสี) — ใช้หน่วยความจำเพิ่มแค่ระนาบความสว่างกับที่พักของ `clean`
    let mut y: Vec<f32> = (0..n).into_par_iter().map(|i| LUMA[0] * r[i] + LUMA[1] * g[i] + LUMA[2] * b[i]).collect();
    r[..n].par_iter_mut().zip(y.par_iter()).for_each(|(v, y)| *v -= y);
    b[..n].par_iter_mut().zip(y.par_iter()).for_each(|(v, y)| *v -= y);
    clean(&mut r[..n], w, h, &chroma_levels, chroma_strength);
    clean(&mut b[..n], w, h, &chroma_levels, chroma_strength);
    clean(&mut y, w, h, &luma_levels, luma_strength);
    r[..n].par_iter_mut().zip(g[..n].par_iter_mut()).zip(b[..n].par_iter_mut()).zip(y.par_iter()).for_each(
        |(((r, g), b), y)| {
            let (red, blue) = (*r + y, *b + y);
            *r = red;
            *b = blue;
            *g = (y - LUMA[0] * red - LUMA[2] * blue) / LUMA[1];
        },
    );
}

/// ลดนอยส์ภาพ 8 บิตในที่: `px` พิกเซลละ `stride` ไบต์ (3 = RGB, 4 = RGBA — ช่องที่สี่ไม่แตะ)
pub fn apply(px: &mut [u8], w: usize, h: usize, stride: usize, long: f64, d: &Denoise) {
    if !d.is_active() || w == 0 || h == 0 || px.len() < w * h * stride {
        return;
    }
    let _one = one_large_at_a_time(w, h);
    let plane =
        |c: usize| -> Vec<f32> { px[..w * h * stride].par_chunks_exact(stride).map(|p| p[c] as f32 / 255.0).collect() };
    let (mut r, mut g, mut b) = (plane(0), plane(1), plane(2));
    apply_planes([&mut r, &mut g, &mut b], w, h, long, d);
    px[..w * h * stride].par_chunks_exact_mut(stride).enumerate().for_each(|(i, p)| {
        for (v, plane) in p.iter_mut().zip([&r, &g, &b]) {
            *v = (plane[i].clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    });
}

/// จำนวนค่าของตารางโทนและตารางย้อน
const TONE_TABLE: usize = 4096;
/// แสงเชิงเส้นที่เลิกใช้โทนตั้งต้น (ครึ่งหนึ่งของขาวของเซนเซอร์ — ค่าที่แสดงราว 0.91): สว่างกว่านี้โทนตั้งต้นบีบจนแทบแบน
/// (ขาวถึงสองเท่าของขาวต่างกันไม่ถึง 1%) ถ้าลดนอยส์บนค่านั้น รายละเอียดของส่วนสว่างที่ดึงกลับได้จะถูกลบเป็นนอยส์หมด
/// — เหนือระดับนี้จึงต่อเป็นเส้นตรงด้วยความชันเดิม
const TONE_KNEE: f64 = 0.5;

/// โทนที่ลดนอยส์: โทนตั้งต้นของ RAW ถึง [`TONE_KNEE`] แล้วต่อเป็นเส้นตรง
fn tone(x: f64) -> f64 {
    if x <= TONE_KNEE {
        return crate::adjust::raw_tone(x);
    }
    let (at, before) = (crate::adjust::raw_tone(TONE_KNEE), crate::adjust::raw_tone(TONE_KNEE - 1e-3));
    at + (at - before) / 1e-3 * (x - TONE_KNEE)
}

/// [`tone`] เป็นตาราง: [ราก(แสง ÷ ช่วงที่เก็บ)] → ค่าโทน ÷ ค่าโทนสูงสุด และย้อน [ค่าโทน ÷ สูงสุด] → ราก(แสง ÷ ช่วงที่เก็บ)
/// พร้อมค่าโทนสูงสุด
fn tone_tables() -> &'static (Vec<f32>, Vec<f32>, f32) {
    static TABLES: std::sync::OnceLock<(Vec<f32>, Vec<f32>, f32)> = std::sync::OnceLock::new();
    TABLES.get_or_init(|| {
        let h = f64::from(crate::raw::HEADROOM);
        let top = tone(h);
        let at = |i: usize| i as f64 / (TONE_TABLE - 1) as f64;
        let forward = (0..TONE_TABLE).map(|i| (tone(at(i) * at(i) * h) / top) as f32).collect();
        // โทนเพิ่มตลอด: ค้นแบบแบ่งครึ่ง
        let inverse = (0..TONE_TABLE)
            .map(|i| {
                let (mut lo, mut hi) = (0.0, h);
                for _ in 0..50 {
                    let mid = (lo + hi) / 2.0;
                    if tone(mid) < at(i) * top {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                ((lo + hi) / 2.0 / h).sqrt() as f32
            })
            .collect();
        (forward, inverse, top as f32)
    })
}

/// อ่านตารางที่ตำแหน่ง `t` (0–1) ประมาณค่าระหว่างช่อง
fn table_at(table: &[f32], t: f32) -> f32 {
    let s = t.clamp(0.0, 1.0) * (table.len() - 1) as f32;
    let i = (s as usize).min(table.len() - 2);
    table[i] + (table[i + 1] - table[i]) * (s - i as f32)
}

/// ลดนอยส์ภาพ RAW ที่ล้างแล้ว (แสงเชิงเส้น ทศนิยม) → ภาพใหม่ในแสงเชิงเส้น · ทำบนค่าของโทนตั้งต้น — ภาพเดียวกับภาพ 8 บิต
/// ที่ตัวอย่างสดลดนอยส์ ([`apply`]) ผลจึงตรงกัน (ยกเว้นส่วนที่สว่างเกิน [`TONE_KNEE`] ซึ่งที่นี่ไม่บีบ) · ส่วนที่ไม่ถูกแตะ
/// ได้ค่าเดิม รวมแสงที่สว่างเกินขาว (เลื่อนเฉพาะส่วนต่าง)
pub fn linear(img: &image::Rgb32FImage, long: f64, d: &Denoise) -> image::Rgb32FImage {
    if !d.is_active() {
        return img.clone();
    }
    let (w, h) = (img.width() as usize, img.height() as usize);
    let _one = one_large_at_a_time(w, h);
    let (forward, inverse, top) = tone_tables();
    let root = |x: f32| (x / crate::raw::HEADROOM).clamp(0.0, 1.0).sqrt();
    let plane =
        |c: usize| -> Vec<f32> { img.par_chunks_exact(3).map(|p| table_at(forward, root(p[c])) * top).collect() };
    let (mut r, mut g, mut b) = (plane(0), plane(1), plane(2));
    apply_planes([&mut r, &mut g, &mut b], w, h, long, d);
    let mut out = img.clone();
    out.par_chunks_exact_mut(3).enumerate().for_each(|(i, p)| {
        for (v, plane) in p.iter_mut().zip([&r, &g, &b]) {
            let s = root(*v);
            let moved = table_at(inverse, plane[i] / top) - table_at(inverse, table_at(forward, s));
            if moved != 0.0 {
                let s = (s + moved).clamp(0.0, 1.0);
                *v = s * s * crate::raw::HEADROOM;
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// เลขสุ่มซ้ำได้ (xorshift) → ค่าราว ๆ แจกแจงปกติ ส่วนเบี่ยงเบน 1
    struct Noise(u64);
    impl Noise {
        fn next(&mut self) -> f32 {
            let mut sum = 0f32;
            for _ in 0..12 {
                self.0 ^= self.0 << 13;
                self.0 ^= self.0 >> 7;
                self.0 ^= self.0 << 17;
                sum += (self.0 >> 40) as f32 / (1u64 << 24) as f32;
            }
            sum - 6.0
        }
    }

    /// ภาพ RGB 8 บิตจากสีของแต่ละจุด (ค่า 0–1) บวกนอยส์: `luma` เท่ากันทุกช่อง · `chroma` แยกช่อง
    fn noisy(w: usize, h: usize, luma: f32, chroma: f32, color: impl Fn(usize, usize) -> [f32; 3]) -> Vec<u8> {
        let mut rng = Noise(0x9E37_79B9_7F4A_7C15);
        let mut px = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let shared = rng.next() * luma;
                for v in color(x, y) {
                    px.push(((v + shared + rng.next() * chroma).clamp(0.0, 1.0) * 255.0).round() as u8);
                }
            }
        }
        px
    }

    /// ส่วนเบี่ยงเบนของ (ความสว่าง, แดง−สว่าง) ในสี่เหลี่ยม · ค่า 0–1
    fn spread(px: &[u8], w: usize, x: std::ops::Range<usize>, y: std::ops::Range<usize>) -> (f32, f32) {
        let mut values: Vec<(f32, f32)> = Vec::new();
        for row in y {
            for col in x.clone() {
                let p = &px[(row * w + col) * 3..];
                let [r, g, b] = [p[0], p[1], p[2]].map(|v| v as f32 / 255.0);
                let luma = LUMA[0] * r + LUMA[1] * g + LUMA[2] * b;
                values.push((luma, r - luma));
            }
        }
        let n = values.len() as f32;
        let mean = values.iter().fold((0.0, 0.0), |a, v| (a.0 + v.0 / n, a.1 + v.1 / n));
        let var =
            values.iter().fold((0.0, 0.0), |a, v| (a.0 + (v.0 - mean.0).powi(2) / n, a.1 + (v.1 - mean.1).powi(2) / n));
        (var.0.sqrt(), var.1.sqrt())
    }

    fn mean(px: &[u8], w: usize, x: std::ops::Range<usize>, y: std::ops::Range<usize>, c: usize) -> f32 {
        let n = (x.len() * y.len()) as f32;
        y.flat_map(|row| x.clone().map(move |col| (row, col)))
            .map(|(row, col)| px[(row * w + col) * 3 + c] as f32)
            .sum::<f32>()
            / n
    }

    fn cleaned(px: &[u8], w: usize, h: usize, d: Denoise) -> Vec<u8> {
        let mut out = px.to_vec();
        // ด้านยาว 6000 = ชั้นตามที่ตั้ง (1, 2, 4, 8 และ 16 พิกเซล) แม้ภาพทดสอบจะเล็ก
        apply(&mut out, w, h, 3, REFERENCE_LONG, &d);
        out
    }

    const LUMA_ONLY: Denoise = Denoise { luminance: 50.0, detail: 50.0, color: 0.0 };
    const COLOR_ONLY: Denoise = Denoise { luminance: 0.0, detail: 50.0, color: 25.0 };

    #[test]
    fn nothing_set_or_an_image_too_small_for_any_level_is_left_byte_for_byte() {
        let (w, h) = (96, 64);
        let px = noisy(w, h, 0.02, 0.03, |x, _| [0.2 + 0.5 * x as f32 / 95.0, 0.4, 0.5]);
        assert_eq!(cleaned(&px, w, h, Denoise::default()), px);
        // ค่าอื่นของแถบที่ไม่ได้เปิด (รายละเอียด) ไม่นับว่าแต่ง
        assert!(!Denoise { luminance: 0.0, detail: 90.0, color: 0.0 }.is_active());
        // ภาพย่อ (ด้านยาว 180): ทุกชั้นเล็กกว่าครึ่งพิกเซล — ไม่แตะเลย
        let mut thumb = px.clone();
        apply(&mut thumb, w, h, 3, 180.0, &Denoise { luminance: 100.0, detail: 0.0, color: 100.0 });
        assert_eq!(thumb, px);
        assert!(levels(&LUMA_LEVELS, 180.0).is_empty() && levels(&CHROMA_LEVELS, 180.0).is_empty());
        // ช่องที่สี่ (ความโปร่ง) ไม่ถูกแตะ
        let mut rgba: Vec<u8> = px.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 77]).collect();
        apply(&mut rgba, w, h, 4, REFERENCE_LONG, &LUMA_ONLY);
        assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 77));
        assert_eq!(
            rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect::<Vec<u8>>(),
            cleaned(&px, w, h, LUMA_ONLY)
        );
    }

    #[test]
    fn levels_follow_the_size_of_the_image() {
        let steps = |table: &[(f64, f64)], long: f64| levels(table, long).iter().map(|l| l.0).collect::<Vec<_>>();
        assert_eq!(steps(&LUMA_LEVELS, 6000.0), [1, 2, 4, 8]);
        assert_eq!(steps(&CHROMA_LEVELS, 6000.0), [1, 2, 4, 8, 16]);
        // ไฟล์ที่ใหญ่กว่าภาพอ้างอิง: ชั้นละเอียดสุดยังเป็นพิกเซลติดกัน
        assert_eq!(steps(&LUMA_LEVELS, 9504.0), [1, 2, 4, 8]);
        // ภาพของตัวอย่างสด (2400): ชั้น 1 พิกเซลของภาพเต็มเล็กกว่าครึ่งพิกเซล — ข้าม · ที่เหลือย่อตามส่วน
        assert_eq!(steps(&LUMA_LEVELS, 2400.0), [1, 2, 3]);
        assert_eq!(levels(&LUMA_LEVELS, 2400.0)[0].1, LUMA_LEVELS[1].1 as f32);
        assert_eq!(steps(&CHROMA_LEVELS, 1200.0), [1, 2, 3]);
    }

    #[test]
    fn luminance_noise_on_a_flat_area_is_removed_and_the_brightness_stays() {
        let (w, h) = (160, 120);
        // นอยส์ระดับเดียวกับที่วัดจากไฟล์ ISO 5000 (ส่วนเบี่ยงเบนราว 0.02)
        let px = noisy(w, h, 0.02, 0.0, |_, _| [0.45, 0.40, 0.35]);
        let area = || (20..140, 20..100);
        let before = spread(&px, w, area().0, area().1).0;
        let after = |d| spread(&cleaned(&px, w, h, d), w, area().0, area().1).0;
        assert!(after(LUMA_ONLY) < before * 0.35, "{} → {}", before, after(LUMA_ONLY));
        // ค่ามาก = ลบมากขึ้น · รายละเอียดสูง = เหลือมากขึ้น · ต่ำ = ลบมากขึ้น
        assert!(after(Denoise { luminance: 100.0, ..LUMA_ONLY }) < after(LUMA_ONLY));
        assert!(after(Denoise { luminance: 20.0, ..LUMA_ONLY }) > after(LUMA_ONLY));
        assert!(after(Denoise { detail: 100.0, ..LUMA_ONLY }) > after(LUMA_ONLY));
        assert!(after(Denoise { detail: 0.0, ..LUMA_ONLY }) < after(LUMA_ONLY));
        let out = cleaned(&px, w, h, LUMA_ONLY);
        for c in 0..3 {
            let (a, b) = (mean(&px, w, area().0, area().1, c), mean(&out, w, area().0, area().1, c));
            assert!((a - b).abs() < 0.5, "ช่อง {c}: {a} → {b}");
        }
    }

    #[test]
    fn a_real_edge_keeps_its_contrast_and_position() {
        let (w, h) = (160, 80);
        let px = noisy(w, h, 0.02, 0.0, |x, _| if x < 80 { [0.25; 3] } else { [0.70; 3] });
        let out = cleaned(&px, w, h, LUMA_ONLY);
        // สองคอลัมน์ที่ติดขอบ: ความต่างยังเท่าเดิม (ขอบไม่เบลอ)
        let step = |p: &[u8]| mean(p, w, 80..81, 10..70, 1) - mean(p, w, 79..80, 10..70, 1);
        assert!((step(&out) - step(&px)).abs() < 3.0, "{} → {}", step(&px), step(&out));
        assert!(step(&out) > 0.42 * 255.0);
        // และสองฝั่งเรียบขึ้น
        assert!(spread(&out, w, 10..70, 10..70).0 < spread(&px, w, 10..70, 10..70).0 * 0.4);
        assert!(spread(&out, w, 90..150, 10..70).0 < spread(&px, w, 90..150, 10..70).0 * 0.4);
    }

    #[test]
    fn color_noise_is_removed_without_touching_the_brightness_or_real_colors() {
        let (w, h) = (160, 120);
        // ครึ่งซ้ายส้ม ครึ่งขวาน้ำเงิน · นอยส์แยกช่อง (จุดสี) ระดับเดียวกับที่วัดจากไฟล์ ISO 2000
        let color = |x: usize, _: usize| if x < 80 { [0.60, 0.40, 0.25] } else { [0.25, 0.35, 0.60] };
        let px = noisy(w, h, 0.0, 0.011, color);
        let out = cleaned(&px, w, h, COLOR_ONLY);
        let (luma_before, chroma_before) = spread(&px, w, 10..70, 20..100);
        let (luma_after, chroma_after) = spread(&out, w, 10..70, 20..100);
        assert!(chroma_after < chroma_before * 0.3, "{chroma_before} → {chroma_after}");
        // จุดสีของ ISO สูงมาก (ราว 5000) ต้องใช้ค่ามากขึ้น: 25 ลดได้บางส่วน · 100 เกือบหมด
        let heavy = noisy(w, h, 0.0, 0.03, color);
        let left = |d| spread(&cleaned(&heavy, w, h, d), w, 10..70, 20..100).1 / spread(&heavy, w, 10..70, 20..100).1;
        let (at_25, at_100) = (left(COLOR_ONLY), left(Denoise { color: 100.0, ..COLOR_ONLY }));
        assert!(at_25 < 0.9 && at_25 > at_100 && at_100 < 0.25, "เหลือ {at_25} ที่ 25 · {at_100} ที่ 100");
        // ความสว่างของแต่ละพิกเซลไม่ถูกแตะ (ต่างได้แค่การปัดเป็น 8 บิต)
        assert!((luma_after - luma_before).abs() < 0.002, "{luma_before} → {luma_after}");
        let luma = |p: &[u8; 3]| LUMA[0] * p[0] as f32 + LUMA[1] * p[1] as f32 + LUMA[2] * p[2] as f32;
        let pairs = px.as_chunks::<3>().0.iter().zip(out.as_chunks::<3>().0);
        let worst = pairs.map(|(a, b)| (luma(a) - luma(b)).abs()).fold(0f32, f32::max);
        assert!(worst < 1.5, "ความสว่างต่างมากสุด {worst}");
        // สีจริงของสองฝั่งยังอยู่ และไม่ไหลข้ามขอบ (คอลัมน์ที่ติดขอบยังเป็นสีของฝั่งตัวเอง)
        for (x, want) in
            [(40..41, color(0, 0)), (78..80, color(0, 0)), (80..82, color(159, 0)), (120..121, color(159, 0))]
        {
            for (c, value) in want.iter().enumerate() {
                let got = mean(&out, w, x.clone(), 20..100, c);
                assert!((got - value * 255.0).abs() < 4.0, "คอลัมน์ {x:?} ช่อง {c}: {got} ควรเป็น {}", value * 255.0);
            }
        }
    }

    #[test]
    fn a_smooth_gradient_stays_smooth() {
        let (w, h) = (256, 96);
        // ไล่ความสว่างช้า ๆ (ครึ่งระดับต่อพิกเซล) + นอยส์: ผลต้องเข้าใกล้เส้นไล่เดิม ไม่เป็นขั้นบันได
        let ramp = |x: usize| 0.25 + 0.5 * x as f32 / 255.0;
        let px = noisy(w, h, 0.02, 0.0, |x, _| [ramp(x); 3]);
        let out = cleaned(&px, w, h, Denoise { luminance: 100.0, detail: 50.0, color: 0.0 });
        let columns: Vec<f32> = (16..240).map(|x| mean(&out, w, x..x + 1, 16..80, 1)).collect();
        for (i, v) in columns.iter().enumerate() {
            assert!((v - ramp(i + 16) * 255.0).abs() < 1.5, "คอลัมน์ {}: {v} ควรใกล้ {}", i + 16, ramp(i + 16) * 255.0);
        }
        // ไม่มีช่วงแบนยาว (ขั้นบันได): ทุก 8 คอลัมน์สว่างขึ้นเสมอ
        assert!(columns.windows(9).all(|c| c[8] > c[0] + 1.5));
        // พิกเซลที่ติดกันในแถวเดียวต่างกันไม่เกิน 2 ระดับ (เดิมนอยส์ทำให้ต่างเป็นสิบ)
        let row = 48;
        let jump =
            (17..240).map(|x| (out[(row * w + x) * 3 + 1] as i32 - out[(row * w + x - 1) * 3 + 1] as i32).abs()).max();
        assert!(jump.unwrap() <= 2, "{jump:?}");
    }

    #[test]
    fn the_linear_path_matches_the_8_bit_path_and_keeps_light_above_white() {
        let (w, h) = (176, 96);
        // ฉากในแสงเชิงเส้น: เทากลางมีนอยส์ · แถบขวาสุดสว่างเกินขาว (1.6) เรียบ
        let mut rng = Noise(0x1234_5678_9ABC_DEF1);
        let scene = image::Rgb32FImage::from_fn(w as u32, h as u32, |x, _| {
            if x >= 112 {
                image::Rgb([1.6, 1.6, 1.6])
            } else {
                let n = rng.next() * 0.012;
                image::Rgb([0.18 + n + rng.next() * 0.01, 0.16 + n, 0.14 + n + rng.next() * 0.01])
            }
        });
        let d = Denoise { luminance: 50.0, detail: 50.0, color: 25.0 };
        let base = |img: &image::Rgb32FImage| crate::adjust::apply_linear(img, &crate::adjust::Adjust::default());
        let out = linear(&scene, REFERENCE_LONG, &d);
        // เทียบกับลดนอยส์ภาพ 8 บิตของโทนตั้งต้น (ทางของตัวอย่างสด): ต่างได้แค่การปัดเป็น 8 บิต
        let mut eight = base(&scene).into_raw();
        apply(&mut eight, w, h, 3, REFERENCE_LONG, &d);
        let from_linear = base(&out).into_raw();
        // นอยส์ที่อยู่ใกล้เกณฑ์พอดี การปัดของภาพต้นทางพาไปคนละฝั่งได้ — พิกเซลส่วนน้อยจึงต่างหลายระดับ แต่เฉลี่ยไม่ถึงครึ่งระดับ
        // (ติดแถบที่สว่างเกินขาวต่างได้มากกว่า: ทางนี้ไม่บีบส่วนสว่าง ขอบจึงใหญ่กว่าในภาพ 8 บิต — ดู TONE_KNEE)
        let mut differences: Vec<i32> = eight
            .iter()
            .zip(&from_linear)
            .enumerate()
            .filter(|(i, _)| (i / 3) % w < 104)
            .map(|(_, (a, b))| (*a as i32 - *b as i32).abs())
            .collect();
        differences.sort_unstable();
        let mean = differences.iter().sum::<i32>() as f32 / differences.len() as f32;
        let (most, worst) = (differences[differences.len() * 99 / 100], differences[differences.len() - 1]);
        assert!(mean < 0.5 && most <= 2 && worst <= 6, "ต่างเฉลี่ย {mean} · 99% {most} · มากสุด {worst} ระดับ");
        // ลดนอยส์จริง
        assert!(spread(&from_linear, w, 10..100, 10..86).0 < spread(&base(&scene), w, 10..100, 10..86).0 * 0.4);
        // แสงเกินขาว: ห่างขอบเกินระยะของชั้นใหญ่สุดได้ค่าเดิม · ใกล้ขอบก็ยังเป็นแสงเกินขาว (ไม่ถูกดึงลงมาที่ขาว)
        let p = out.get_pixel(164, 48).0;
        assert!(p.iter().all(|v| (v - 1.6).abs() < 1e-3), "{p:?}");
        let p = out.get_pixel(116, 48).0;
        assert!(p.iter().all(|v| (v - 1.6).abs() < 0.05), "{p:?}");
        // ไม่ได้ตั้ง = ภาพเดิมทุกค่า
        assert!(linear(&scene, REFERENCE_LONG, &Denoise::default()).into_raw() == scene.clone().into_raw());
    }
}
