//! หาตารางสีพื้นฐานของ RAW ต่อรุ่นกล้อง ([`puri_core::base_look`] · DECISIONS ข้อ 77) จากรูปที่ส่งออกจาก Lightroom
//!
//! ```text
//! cargo run --release -p puri-core --example lightroom_fit -- <ตารางเริ่มต้น.txt> <รุ่นกล้อง> <ตารางผล.txt> \
//!     <โฟลเดอร์ RAW> <โฟลเดอร์ JPEG จาก Lightroom> [<โฟลเดอร์ RAW ของงานที่สอง> <โฟลเดอร์ JPEG> …]
//! ```
//!
//! ภาพของเราใช้ค่าแต่งเดียวกับที่ Lightroom เขียนใน JPEG แล้วหาว่าโทนตั้งต้นต้องเลื่อนสีเท่าไรจึงได้ภาพเดียวกัน (ทำซ้ำ: ล้างด้วยตาราง
//! ปัจจุบัน → วัดส่วนต่างรายพิกเซล → เฉลี่ยลงช่องของตาราง → เกลี่ยกับช่องข้างเคียง) เริ่มจากตารางที่ให้มา ช่องที่ไม่มีข้อมูลจึงคงค่าเดิม ·
//! ใช้เฉพาะรูปที่แสงขาวตามกล้องและไม่มี Mask ที่เปลี่ยนแสงหรือสี · ใช้ภาพที่ผู้ใช้ส่งออกเองอย่างเดียว ไม่อ่านไฟล์โปรไฟล์ของ Adobe
//!
//! ตรวจก่อนเขียนผล: หาจากครึ่งหนึ่งแล้ววัดกับอีกครึ่ง (แบ่งเป็นช่วงของวัน ไม่ใช่รูปสลับกัน — รูปที่ถ่ายรัวเหมือนกันเกินไป) และหาจากงานอื่น
//! แล้ววัดกับงานที่ไม่เคยเห็น · อ่านไฟล์ของผู้ใช้อย่างเดียว เขียนเฉพาะตารางผล

use std::path::{Path, PathBuf};

use image::{imageops, RgbImage};
use puri_core::adjust::{apply_linear, Adjust};
use puri_core::base_look::{shown, to_lab, Look, Table, CHROMAS, HUES, LIGHTS, NODES};
use puri_core::masks::Mask;
use puri_core::pair::{self, Lightroom, RawBase};
use puri_core::raw::Linear;
use rayon::prelude::*;

/// ด้านยาวของภาพที่ใช้หา (สีของพื้นที่ ไม่ใช่รายละเอียด)
const EDGE: u32 = 120;
const ROUNDS: usize = 12;
/// เกลี่ยส่วนที่เลื่อนจากตารางเริ่มต้นกับช่องข้างเคียงต่อรอบ (รอบท้าย ๆ เกลี่ยน้อยลง)
const SMOOTH: f64 = 0.3;
/// น้ำหนักที่ดึงแต่ละช่องให้อยู่กับที่ ต่อรูป — ช่องที่มีพิกเซลน้อยขยับช้า
const PRIOR: f64 = 30.0;
/// ส่วนต่างเกินนี้ (ΔE) นับน้ำหนักลดลง: ส่วนที่ Lightroom ลบของหรือขอบภาพที่ไม่ตรงกัน ไม่ใช่เรื่องสี
const OUTLIER: f64 = 12.0;

struct Photo {
    name: String,
    /// ช่วงของงาน (ใช้แบ่งครึ่ง)
    index: usize,
    linear: Linear,
    adjust: Adjust,
    target: Vec<[f64; 3]>,
}

fn labs(img: &RgbImage) -> Vec<[f64; 3]> {
    img.pixels().map(|p| to_lab(p.0.map(|v| f64::from(v) / 255.0))).collect()
}

fn load(index: usize, raw_dir: &Path, jpeg: &Path, model: &str) -> Option<Photo> {
    let bytes = std::fs::read(jpeg).ok()?;
    let xmp = pair::jpeg_xmp(&bytes)?;
    let lr = Lightroom::from_xmp(&xmp)?;
    // Mask ที่ปรับแค่พื้นผิว (Texture/Clarity) ไม่เปลี่ยนสีของพื้นที่
    let recolors = |m: &Mask| Adjust { texture: 0.0, clarity: 0.0, ..m.adjust.clone() } != Adjust::default();
    let masked = lr.masks.iter().any(recolors) || lr.unsupported.iter().any(|u| u.starts_with("Mask"));
    if lr.white_balance.is_some() || masked {
        return None;
    }
    let raw = std::fs::read(raw_dir.join(pair::raw_file_name(&xmp)?)).ok()?;
    if puri_core::raw::info(&raw).ok()?.model != model {
        return None;
    }
    let reference = image::load_from_memory(&bytes).ok()?.to_rgb8();
    let same = pair::start_settings(&raw, Some(&lr), reference.dimensions(), None).ok()?;
    let base = RawBase {
        raw_path: PathBuf::new(),
        frame: lr.frame,
        jpeg: reference.dimensions(),
        start: same.clone(),
        lens: lr.lens,
        unsupported: vec![],
    };
    let linear = pair::framed_linear(&raw, &base, &Default::default(), EDGE).ok()?;
    let target = imageops::resize(&reference, linear.width(), linear.height(), imageops::FilterType::Triangle);
    // แสงสีอย่างเดียว: ความคมและลดนอยส์ไม่เปลี่ยนสีของพื้นที่
    let adjust = Adjust { sharpen: Default::default(), denoise: Default::default(), ..same.adjust };
    let name = jpeg.file_stem()?.to_string_lossy().into_owned();
    Some(Photo { name, index, linear, adjust, target: labs(&target) })
}

fn render(photo: &Photo, look: &Look) -> Vec<[f64; 3]> {
    let mut img = photo.linear.clone();
    look.apply(&mut img);
    labs(&apply_linear(&img, &photo.adjust))
}

fn delta(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// ΔE เฉลี่ยรายรูป
fn errors(photos: &[&Photo], table: &Table) -> Vec<f64> {
    let look = Look::new(table);
    photos
        .par_iter()
        .map(|p| {
            let sum: f64 = render(p, &look).iter().zip(&p.target).map(|(a, b)| delta(*a, *b)).sum();
            sum / p.target.len() as f64
        })
        .collect()
}

fn fit(start: &Table, events: &[Vec<&Photo>]) -> Table {
    let events: Vec<&Vec<&Photo>> = events.iter().filter(|e| !e.is_empty()).collect();
    let total = events.iter().map(|e| e.len()).sum::<usize>() as f64;
    let mut table = start.clone();
    for round in 0..ROUNDS {
        let look = Look::new(&table);
        let mut sum = vec![([0.0f64; 3], 0.0f64); NODES];
        for event in &events {
            // งานที่มีรูปน้อยไม่ถูกงานใหญ่กลบ
            let share = (total / events.len() as f64 / event.len() as f64).sqrt();
            let parts: Vec<Vec<([f64; 3], f64)>> = event
                .par_iter()
                .map(|p| {
                    let mut acc = vec![([0.0f64; 3], 0.0f64); NODES];
                    for ((ours, theirs), px) in render(p, &look).iter().zip(&p.target).zip(p.linear.pixels()) {
                        let trust = OUTLIER / delta(*ours, *theirs).max(OUTLIER);
                        for (i, w) in Table::weights(to_lab(shown(px.0))) {
                            for c in 0..3 {
                                acc[i].0[c] += w * trust * (theirs[c] - ours[c]);
                            }
                            acc[i].1 += w * trust;
                        }
                    }
                    acc
                })
                .collect();
            for (s, (e, w)) in parts.iter().flat_map(|p| p.iter().enumerate()) {
                for c in 0..3 {
                    sum[s].0[c] += share * e[c];
                }
                sum[s].1 += share * w;
            }
        }
        for (d, (e, w)) in table.0.iter_mut().zip(&sum) {
            for c in 0..3 {
                d[c] += 0.7 * e[c] / (w + PRIOR * total);
            }
        }
        smooth(&mut table, start, if round + 4 < ROUNDS { SMOOTH } else { SMOOTH / 3.0 });
    }
    table
}

/// เกลี่ยเฉพาะส่วนที่เลื่อนจากตารางเริ่มต้น · สีเทา (ความอิ่ม 0) ทุกเฉดค่าเดียวกันและไม่ติดสี · ดำสนิทคงเดิม
fn smooth(table: &mut Table, start: &Table, k: f64) {
    let moved: Vec<[f64; 3]> =
        table.0.iter().zip(&start.0).map(|(a, b)| std::array::from_fn(|c| a[c] - b[c])).collect();
    let at = |l: usize, h: usize, c: usize| (l * HUES + h % HUES) * CHROMAS + c;
    for l in 0..LIGHTS {
        for h in 0..HUES {
            for c in 0..CHROMAS {
                let mut near = vec![at(l, h + 1, c), at(l, h + HUES - 1, c)];
                near.extend(l.checked_sub(1).map(|l| at(l, h, c)));
                near.extend((l + 1 < LIGHTS).then(|| at(l + 1, h, c)));
                near.extend(c.checked_sub(1).map(|c| at(l, h, c)));
                near.extend((c + 1 < CHROMAS).then(|| at(l, h, c + 1)));
                for x in 0..3 {
                    let mean = near.iter().map(|n| moved[*n][x]).sum::<f64>() / near.len() as f64;
                    table.0[at(l, h, c)][x] = start.0[at(l, h, c)][x] + moved[at(l, h, c)][x] * (1.0 - k) + mean * k;
                }
            }
        }
        let gray = (0..HUES).map(|h| table.0[at(l, h, 0)][0]).sum::<f64>() / HUES as f64;
        for h in 0..HUES {
            table.0[at(l, h, 0)] = [gray, 0.0, 0.0];
        }
    }
    table.0[..HUES * CHROMAS].fill([0.0; 3]);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 5 || args.len().is_multiple_of(2) {
        eprintln!("ใช้: lightroom_fit <ตารางเริ่มต้น.txt> <รุ่นกล้อง> <ตารางผล.txt> <โฟลเดอร์ RAW> <โฟลเดอร์ JPEG> …");
        std::process::exit(2);
    }
    let start =
        Table::parse(&std::fs::read_to_string(&args[0]).expect("อ่านตารางเริ่มต้นไม่ได้")).expect("ตารางเริ่มต้นผิดรูปแบบ");
    puri_core::raw::BASE_LOOK.store(false, std::sync::atomic::Ordering::Relaxed);
    let events: Vec<Vec<Photo>> = args[3..]
        .chunks(2)
        .map(|dirs| {
            let mut jpegs: Vec<PathBuf> = std::fs::read_dir(&dirs[1])
                .expect("อ่านโฟลเดอร์ JPEG ไม่ได้")
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("jpg")))
                .collect();
            jpegs.sort();
            jpegs.par_iter().enumerate().filter_map(|(i, j)| load(i, Path::new(&dirs[0]), j, &args[1])).collect()
        })
        .collect();
    let report = |name: &str, photos: &[&Photo], table: &Table| {
        let (a, b) = (errors(photos, &start), errors(photos, table));
        let mean = |e: &[f64]| e.iter().sum::<f64>() / e.len().max(1) as f64;
        let mut worst: Vec<usize> = (0..photos.len()).collect();
        worst.sort_by(|x, y| b[*y].total_cmp(&b[*x]));
        let worst: Vec<String> =
            worst.iter().take(4).map(|i| format!("{} {:.1} → {:.1}", photos[*i].name, a[*i], b[*i])).collect();
        println!("{name}: {} รูป · ΔE {:.2} → {:.2} · แย่สุด {}", photos.len(), mean(&a), mean(&b), worst.join(", "));
    };
    // แบ่งเป็น 12 ช่วงของงาน สลับช่วงหา/ช่วงตรวจ
    let half = |event: &'_ [Photo], side: usize| -> Vec<usize> {
        let block = (event.last().map_or(0, |p| p.index) / 12).max(1);
        (0..event.len()).filter(|i| event[*i].index / block % 2 == side).collect()
    };
    let pick = |side: usize| -> Vec<Vec<&Photo>> {
        events.iter().map(|e| half(e, side).into_iter().map(|i| &e[i]).collect()).collect()
    };
    let (train, test) = (pick(0), pick(1));
    let table = fit(&start, &train);
    for (n, photos) in test.iter().enumerate() {
        report(&format!("หาจากครึ่งหนึ่ง วัดอีกครึ่งของงาน {}", n + 1), photos, &table);
    }
    if events.len() > 1 {
        for (n, event) in events.iter().enumerate() {
            let others =
                events.iter().enumerate().filter(|(m, _)| *m != n).map(|(_, e)| e.iter().collect()).collect::<Vec<_>>();
            report(&format!("หาจากงานอื่น วัดงาน {}", n + 1), &event.iter().collect::<Vec<_>>(), &fit(&start, &others));
        }
    }
    let all: Vec<Vec<&Photo>> = events.iter().map(|e| e.iter().collect()).collect();
    let table = fit(&start, &all);
    let count: usize = all.iter().map(|e| e.len()).sum();
    let header = format!(
        "# สีพื้นฐานของ RAW: {} — หาด้วย examples/lightroom_fit.rs จากรูป RAW + ภาพส่งออกจาก Lightroom {count} รูป {} งาน (DECISIONS ข้อ 77)\n\
         # บรรทัดละช่อง: ส่วนต่าง L* a* b* x100 · ลำดับ ความสว่าง {LIGHTS} x เฉด {HUES} x ความอิ่ม {CHROMAS}\n",
        args[1],
        events.len()
    );
    std::fs::write(&args[2], header + &table.format()).expect("เขียนตารางผลไม่ได้");
    println!("เขียน {} จากทั้งหมด {count} รูป", args[2]);
}
