//! วัดตัวลดนอยส์ (DECISIONS ข้อ 48) กับไฟล์ RAW จริง — ไม่แตะไฟล์ต้นทาง เขียนผลลงโฟลเดอร์ที่ระบุเท่านั้น
//!
//! ใช้: `cargo run --release -p puri-core --example denoise_probe -- <ไฟล์ RAW> <โฟลเดอร์ผล> [JPEG จาก Lightroom]`
//! · `denoise_probe --render <ไฟล์ RAW> <ความสว่าง> <สี> [จำนวนรูปพร้อมกัน]` = เวลาของไฟล์ส่งออกเต็มขนาด
//!   (วัดหน่วยความจำด้วย `/usr/bin/time -l` · งานส่งออกทำพร้อมกันได้ถึง 4 รูป)
//! · `denoise_probe --preview <ไฟล์ RAW>` = เวลาต่อเฟรมของตัวอย่างสดในหน้าแต่งภาพ มี/ไม่มีลดนอยส์
//! · `denoise_probe --start <ไฟล์ RAW> <โฟลเดอร์ผล> [จำนวนรูปพร้อมกัน]` = ค่าตั้งต้นของ RAW (DECISIONS ข้อ 50): ผลต่างจากภาพที่ไม่ปรับ
//!   ที่ขนาดภาพย่อ/ตัวดูภาพ · เวลาของไฟล์เต็มขนาด · นอยส์/ลวดลายของสีก่อน-หลัง · ภาพตัด 100% (ไม่ปรับ | ค่าตั้งต้น)
//! · `denoise_probe --loupe <ไฟล์ RAW หรือ JPEG>` = เวลาของช่องขยาย 100% (DECISIONS ข้อ 49): เปิดภาพเต็มขนาด และวาดแต่ละครั้ง
//!
//! พิมพ์ต่อขนาดภาพ (เต็มขนาด และ 2400 ของตัวอย่างสด): นอยส์ของบริเวณเรียบในแต่ละชั้น (ไว้ตั้งเกณฑ์) ·
//! นอยส์ของบริเวณเรียบและลวดลายของบริเวณที่มีรายละเอียด ก่อน/หลัง ที่ค่าแถบเลื่อนต่าง ๆ · เวลา ·
//! และบันทึกภาพตัด 100% ก่อน/หลังไว้ดูด้วยตา

use image::{Rgb, RgbImage};
use puri_core::adjust::Denoise;
use puri_core::denoise;
use std::path::Path;
use std::time::Instant;

const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// ความสว่าง แดง−สว่าง น้ำเงิน−สว่าง (ค่า 0–1)
fn planes(img: &RgbImage) -> [Vec<f32>; 3] {
    let mut out = [Vec::new(), Vec::new(), Vec::new()];
    for p in img.pixels() {
        let [r, g, b] = p.0.map(|v| v as f32 / 255.0);
        let y = LUMA[0] * r + LUMA[1] * g + LUMA[2] * b;
        out[0].push(y);
        out[1].push(r - y);
        out[2].push(b - y);
    }
    out
}

/// (ค่าเฉลี่ย, ส่วนเบี่ยงเบน) ของบล็อก `bs`×`bs` ทุกบล็อก
fn blocks(plane: &[f32], w: usize, h: usize, bs: usize) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for by in 0..h / bs {
        for bx in 0..w / bs {
            let (mut sum, mut sq) = (0f64, 0f64);
            for y in 0..bs {
                for x in 0..bs {
                    let v = plane[(by * bs + y) * w + bx * bs + x] as f64;
                    sum += v;
                    sq += v * v;
                }
            }
            let n = (bs * bs) as f64;
            let mean = sum / n;
            out.push((mean as f32, (sq / n - mean * mean).max(0.0).sqrt() as f32));
        }
    }
    out
}

fn pct(values: &mut [f32], p: f64) -> f32 {
    values.sort_by(|a, b| a.total_cmp(b));
    values[((values.len() - 1) as f64 * p).round() as usize]
}

/// ส่วนเบี่ยงเบนของบล็อกที่ตำแหน่ง `p` — เฉพาะบล็อกที่ความสว่างอยู่กลาง ๆ (`keep` จากระนาบความสว่าง)
fn block_pct(plane: &[f32], keep: &[bool], w: usize, h: usize, bs: usize, p: f64) -> f32 {
    let mut v: Vec<f32> =
        blocks(plane, w, h, bs).into_iter().zip(keep).filter(|(_, k)| **k).map(|((_, s), _)| s).collect();
    pct(&mut v, p)
}

fn report(label: &str, img: &RgbImage, bs: usize) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let [y, cr, cb] = planes(img);
    let keep: Vec<bool> = blocks(&y, w, h, bs).iter().map(|(m, _)| (0.08..0.85).contains(m)).collect();
    let at = |plane: &[f32], p: f64| block_pct(plane, &keep, w, h, bs, p);
    println!(
        "  {label:<28} เรียบ(p10) Y {:.4} Cr {:.4} Cb {:.4}   ลวดลาย(p95) Y {:.4} Cr {:.4} Cb {:.4}",
        at(&y, 0.10),
        at(&cr, 0.10),
        at(&cb, 0.10),
        at(&y, 0.95),
        at(&cr, 0.95),
        at(&cb, 0.95),
    );
}

/// นอยส์ของบริเวณเรียบในแต่ละชั้น: ส่วนเบี่ยงเบนของชั้นรายละเอียดในบล็อก ที่ p10 / p25 / p50
fn bands(name: &str, plane: &[f32], keep: &[bool], w: usize, h: usize, bs: usize, levels: &[(usize, f32)]) {
    let mut current = plane.to_vec();
    for &(step, threshold) in levels {
        let smoothed = denoise::smooth(&current, w, h, step, f32::INFINITY);
        let detail: Vec<f32> = current.iter().zip(&smoothed).map(|(c, s)| c - s).collect();
        println!(
            "  {name} ก้าว {step:>2}: p10 {:.4}  p25 {:.4}  p50 {:.4}   (เกณฑ์ที่ 100 = {threshold:.4})",
            block_pct(&detail, keep, w, h, bs, 0.10),
            block_pct(&detail, keep, w, h, bs, 0.25),
            block_pct(&detail, keep, w, h, bs, 0.50),
        );
        current = smoothed;
    }
}

fn denoised(img: &RgbImage, d: &Denoise) -> (RgbImage, f64) {
    let mut out = img.clone();
    let (w, h) = (out.width() as usize, out.height() as usize);
    let started = Instant::now();
    denoise::apply(&mut out, w, h, 3, w.max(h) as f64, d);
    (out, started.elapsed().as_secs_f64() * 1000.0)
}

/// มุมบนซ้ายของบล็อกที่เรียบที่สุด / มีลวดลายที่สุด ในบล็อกที่ความสว่างกลาง ๆ — `plane`: 0 = ความสว่าง, 1 = แดง−สว่าง (ลวดลายของสี)
fn pick(img: &RgbImage, bs: usize, flat: bool, plane: usize) -> (u32, u32) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let all = planes(img);
    let means = blocks(&all[0], w, h, bs);
    let stats: Vec<(f32, f32)> = blocks(&all[plane], w, h, bs).iter().zip(&means).map(|(s, m)| (m.0, s.1)).collect();
    let cols = w / bs;
    let mut order: Vec<usize> = (0..stats.len()).filter(|i| (0.15..0.7).contains(&stats[*i].0)).collect();
    order.sort_by(|a, b| stats[*a].1.total_cmp(&stats[*b].1));
    let i = if flat { order[order.len() / 20] } else { order[order.len() * 19 / 20] };
    (((i % cols) * bs) as u32, ((i / cols) * bs) as u32)
}

/// แปะภาพตัดเรียงกันซ้ายไปขวา
fn strip(panels: &[RgbImage]) -> RgbImage {
    let (w, h) = (panels[0].width(), panels[0].height());
    let mut out = RgbImage::from_pixel((w + 4) * panels.len() as u32 - 4, h, Rgb([255, 0, 255]));
    for (i, p) in panels.iter().enumerate() {
        image::imageops::replace(&mut out, p, (i as u32 * (w + 4)) as i64, 0);
    }
    out
}

/// เวลาของไฟล์ส่งออกเต็มขนาดจาก RAW ที่ค่าลดนอยส์นี้
fn render(path: &str, luminance: f64, color: f64, together: usize) {
    let bytes = std::fs::read(path).expect("อ่านไฟล์ RAW ไม่ได้");
    let mut s = puri_core::edit::EditSettings { from_raw: true, ..Default::default() };
    s.adjust.exposure = 0.2;
    s.adjust.denoise = Denoise { luminance, detail: 50.0, color };
    let started = Instant::now();
    // พร้อมกันหลายรูปแบบงานส่งออก (แต่ละรูปหนึ่ง thread)
    let sizes: Vec<(u32, u32)> = std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..together)
            .map(|_| {
                scope.spawn(|| puri_core::raw::render(&bytes, &s, u32::MAX).expect("ล้างไฟล์ RAW ไม่ได้").dimensions())
            })
            .collect();
        jobs.into_iter().map(|j| j.join().expect("thread")).collect()
    });
    println!(
        "ไฟล์เต็มขนาด {}×{} ลดนอยส์ {luminance}/{color} พร้อมกัน {together} รูป: {:.0} ms",
        sizes[0].0,
        sizes[0].1,
        started.elapsed().as_secs_f64() * 1000.0
    );
}

/// ค่าตั้งต้นของ RAW (DECISIONS ข้อ 50) กับไฟล์จริง
fn start(path: &str, out: &str, together: usize) {
    let out = Path::new(out);
    std::fs::create_dir_all(out).expect("สร้างโฟลเดอร์ผลไม่ได้");
    let bytes = std::fs::read(path).expect("อ่านไฟล์ RAW ไม่ได้");
    let name = Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let plain = puri_core::edit::EditSettings::default();
    let start = puri_core::raw::start_settings();
    let render = |s: &puri_core::edit::EditSettings, edge: u32| {
        puri_core::raw::render(&bytes, s, edge).expect("ล้างไฟล์ RAW ไม่ได้")
    };
    // ภาพย่อ (512) และภาพของตัวดูภาพ (2560) ที่คลังเก็บไว้ไม่มีค่าตั้งต้น — ต่างจากภาพที่มีค่าตั้งต้นแค่ไหน
    for edge in [512, 2560] {
        let (a, b) = (render(&plain, edge), render(&start, edge));
        let diffs: Vec<u8> = a.as_raw().iter().zip(b.as_raw()).map(|(x, y)| x.abs_diff(*y)).collect();
        let mean = diffs.iter().map(|d| *d as f64).sum::<f64>() / diffs.len() as f64;
        let over = |n: u8| diffs.iter().filter(|d| **d > n).count() as f64 * 100.0 / diffs.len() as f64;
        println!(
            "ด้านยาว {edge}: ต่างเฉลี่ย {mean:.3} ระดับ · ต่างเกิน 2 ระดับ {:.2}% · เกิน 8 ระดับ {:.3}% · มากสุด {}",
            over(2),
            over(8),
            diffs.iter().max().unwrap()
        );
    }
    // เปิดรูปครั้งแรกในตัวดูภาพ: ภาพตั้งต้นอย่างเดียว (เดิม) เทียบกับภาพตั้งต้น + ภาพที่ค่าตั้งต้น จากการล้างครั้งเดียว
    let started = Instant::now();
    puri_core::raw::base_image(&bytes, 2560).expect("ล้างไฟล์ RAW ไม่ได้");
    let base_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    puri_core::raw::start_views(&bytes, 2560).expect("ล้างไฟล์ RAW ไม่ได้");
    println!(
        "ภาพของตัวดูภาพ (2560): ภาพตั้งต้น {base_ms:.0} ms · สองภาพ {:.0} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    // เวลาของไฟล์เต็มขนาด (งานส่งออกทำพร้อมกันได้ถึง 4 รูป)
    let sharpen_only = {
        let mut s = start.clone();
        s.adjust.denoise = Denoise::default();
        s
    };
    for (label, s) in [("ไม่ปรับ", &plain), ("ความคมอย่างเดียว", &sharpen_only), ("ค่าตั้งต้น", &start)]
    {
        let started = Instant::now();
        std::thread::scope(|scope| {
            for _ in 0..together {
                scope.spawn(|| render(s, u32::MAX));
            }
        });
        println!("ไฟล์เต็มขนาด {label} พร้อมกัน {together} รูป: {:.0} ms", started.elapsed().as_secs_f64() * 1000.0);
    }
    let (a, b) = (render(&plain, u32::MAX), render(&start, u32::MAX));
    let bs = ((32.0 * a.width().max(a.height()) as f64 / 6000.0).round() as usize).max(8);
    println!("{}×{} · บล็อก {bs} พิกเซล", a.width(), a.height());
    report("ไม่ปรับ", &a, bs);
    report("ค่าตั้งต้น", &b, bs);
    let (cw, ch) = (480.min(a.width()), 360.min(a.height()));
    for (label, flat, plane) in [("เรียบ", true, 0), ("ลวดลาย", false, 0), ("ลวดลายสี", false, 1)]
    {
        let (x, y) = pick(&a, bs, flat, plane);
        let (x, y) = (x.min(a.width() - cw), y.min(a.height() - ch));
        let cut = |img: &RgbImage| image::imageops::crop_imm(img, x, y, cw, ch).to_image();
        let file = out.join(format!("{name}-start-{label}.png"));
        strip(&[cut(&a), cut(&b)]).save(&file).expect("บันทึกภาพตัดไม่ได้");
        println!("ภาพตัด {label} ที่ ({x}, {y}): {}", file.display());
    }
}

/// เวลาต่อเฟรมของตัวอย่างสด (ภาพต้นทาง 2400 วาดที่ canvas ด้านยาว 1500) มี/ไม่มีลดนอยส์
fn preview(path: &str) {
    use puri_core::edit::{EditSettings, Rect};
    use puri_core::preview::{render_image, Request, SourceKind};
    let bytes = std::fs::read(path).expect("อ่านไฟล์ RAW ไม่ได้");
    let (src, _) = puri_core::raw::base_image(&bytes, puri_core::preview::SOURCE_EDGE).expect("ล้างไฟล์ RAW ไม่ได้");
    let scale = 1500.0 / src.width().max(src.height()) as f64;
    let (w, h) = ((src.width() as f64 * scale).round() as u32, (src.height() as f64 * scale).round() as u32);
    for (label, denoise) in [
        ("ไม่ลดนอยส์", Denoise::default()),
        ("สี 25", Denoise { luminance: 0.0, detail: 50.0, color: 25.0 }),
        ("สว่าง 50 สี 25", Denoise { luminance: 50.0, detail: 50.0, color: 25.0 }),
    ] {
        let mut settings = EditSettings::default();
        settings.adjust.exposure = 0.2;
        settings.adjust.vibrance = 10.0;
        settings.adjust.denoise = denoise;
        let req = Request {
            photo_id: String::new(),
            source: SourceKind::Original,
            settings,
            width: w,
            height: h,
            view: Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 },
            whole: true,
            adjust: true,
            show: None,
            looks: vec![],
        };
        let frames = 20;
        let _ = render_image(&src, puri_core::adjust::Profile::Raw, &req);
        let started = Instant::now();
        for _ in 0..frames {
            let _ = render_image(&src, puri_core::adjust::Profile::Raw, &req);
        }
        println!("ตัวอย่างสด {w}×{h} {label}: {:.1} ms ต่อเฟรม", started.elapsed().as_secs_f64() * 1000.0 / frames as f64);
    }
}

/// ช่องขยาย 100% ขนาดที่จอ Retina ขอ (504×368): เวลาเปิดภาพเต็มขนาด · เวลาวาดเมื่อเลื่อนแถบ · การแต่งที่ต้องวาดทั้งภาพ
fn loupe(path: &str) {
    use puri_core::adjust::{Adjust, Profile, Sharpen};
    use puri_core::edit::EditSettings;
    use puri_core::preview::{LoupeRequest, LoupeSource, SourceKind};
    let bytes = std::fs::read(path).expect("อ่านไฟล์ไม่ได้");
    let started = Instant::now();
    let img = puri_core::media::decode_upright(&bytes, u32::MAX).expect("เปิดภาพไม่ได้").into_rgb8();
    let profile = if puri_core::raw::is_raw_bytes(&bytes) { Profile::Raw } else { Profile::Display };
    println!("เปิดภาพเต็มขนาด {}×{}: {:.0} ms", img.width(), img.height(), started.elapsed().as_secs_f64() * 1000.0);
    let src = LoupeSource::new(img, profile);
    let denoise = Denoise { luminance: 50.0, detail: 50.0, color: 50.0 };
    let sharpen = Sharpen { amount: 60.0, radius: 1.0, detail: 25.0, masking: 0.0 };
    let base = Adjust { exposure: 0.2, vibrance: 10.0, ..Default::default() };
    for (label, adjust) in [
        ("แสงสีอย่างเดียว", base.clone()),
        ("ลดนอยส์ 50/50", Adjust { denoise, ..base.clone() }),
        ("ลดนอยส์ + ความคม", Adjust { denoise, sharpen, ..base.clone() }),
        ("ลดนอยส์ + ความคม + Clarity", Adjust { denoise, sharpen, clarity: 20.0, ..base.clone() }),
        ("ลดนอยส์ + Dehaze (วาดทั้งภาพ)", Adjust { denoise, dehaze: 20.0, ..base.clone() }),
    ] {
        let request = |x: f64| LoupeRequest {
            photo_id: String::new(),
            source: SourceKind::Original,
            settings: EditSettings { adjust: adjust.clone(), ..Default::default() },
            x,
            y: 0.5,
            width: 504,
            height: 368,
            adjust: true,
        };
        let started = Instant::now();
        let _ = src.loupe(&request(0.5));
        let first = started.elapsed().as_secs_f64() * 1000.0;
        let started = Instant::now();
        for k in 0..10 {
            let _ = src.loupe(&request(0.3 + 0.04 * k as f64));
        }
        println!(
            "ช่องขยาย {label}: ครั้งแรก {first:.0} ms · เลื่อนช่อง {:.1} ms ต่อครั้ง",
            started.elapsed().as_secs_f64() * 100.0
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--render") if args.len() == 4 || args.len() == 5 => {
            let together = args.get(4).map_or(1, |n| n.parse().expect("จำนวนรูปพร้อมกัน"));
            return render(&args[1], args[2].parse().expect("ความสว่าง"), args[3].parse().expect("สี"), together);
        }
        Some("--preview") if args.len() == 2 => return preview(&args[1]),
        Some("--loupe") if args.len() == 2 => return loupe(&args[1]),
        Some("--start") if args.len() == 3 || args.len() == 4 => {
            return start(&args[1], &args[2], args.get(3).map_or(1, |n| n.parse().expect("จำนวนรูปพร้อมกัน")));
        }
        _ => {}
    }
    if args.len() < 2 {
        eprintln!("ใช้: denoise_probe <ไฟล์ RAW> <โฟลเดอร์ผล> [JPEG จาก Lightroom]");
        std::process::exit(2);
    }
    let out = Path::new(&args[1]);
    std::fs::create_dir_all(out).expect("สร้างโฟลเดอร์ผลไม่ได้");
    let bytes = std::fs::read(&args[0]).expect("อ่านไฟล์ RAW ไม่ได้");
    let settings = [
        ("สี 25", Denoise { luminance: 0.0, detail: 50.0, color: 25.0 }),
        ("สี 50", Denoise { luminance: 0.0, detail: 50.0, color: 50.0 }),
        ("สี 100", Denoise { luminance: 0.0, detail: 50.0, color: 100.0 }),
        ("สว่าง 25 สี 25", Denoise { luminance: 25.0, detail: 50.0, color: 25.0 }),
        ("สว่าง 50 สี 50", Denoise { luminance: 50.0, detail: 50.0, color: 50.0 }),
        // ค่าที่ใช้แทน Denoise แบบ AI ของ Lightroom ในรูปคู่ (DECISIONS ข้อ 51)
        ("สว่าง 50 สี 75", Denoise { luminance: 50.0, detail: 50.0, color: 75.0 }),
        ("สว่าง 100 สี 100", Denoise { luminance: 100.0, detail: 50.0, color: 100.0 }),
    ];

    // ตำแหน่งของภาพตัดในภาพเต็ม (สัดส่วนของกรอบ) — ไว้ตัดส่วนเดียวกันจาก JPEG ของ Lightroom
    let mut marks: Vec<(&str, f64, f64)> = Vec::new();
    for edge in [u32::MAX, 2400] {
        let (img, info) = puri_core::raw::base_image(&bytes, edge).expect("ล้างไฟล์ RAW ไม่ได้");
        let (w, h) = (img.width() as usize, img.height() as usize);
        let long = w.max(h) as f64;
        // บล็อกครอบพื้นที่เท่ากันทุกขนาดภาพ (32 พิกเซลของภาพเต็ม 6000)
        let bs = ((32.0 * long / 6000.0).round() as usize).max(8);
        println!("\n== {w}×{h} (ไฟล์ {}×{}) · บล็อก {bs} พิกเซล ==", info.width, info.height);
        let [y, cr, cb] = planes(&img);
        let keep: Vec<bool> = blocks(&y, w, h, bs).iter().map(|(m, _)| (0.08..0.85).contains(m)).collect();
        let chroma = denoise::levels(&denoise::CHROMA_LEVELS, long);
        bands("สว่าง", &y, &keep, w, h, bs, &denoise::levels(&denoise::LUMA_LEVELS, long));
        bands("แดง−สว่าง", &cr, &keep, w, h, bs, &chroma);
        bands("น้ำเงิน−สว่าง", &cb, &keep, w, h, bs, &chroma);

        report("ก่อน", &img, bs);
        let (cw, ch) = (480.min(img.width()), 360.min(img.height()));
        let spots = [
            ("flat", pick(&img, bs, true, 0)),
            ("detail", pick(&img, bs, false, 0)),
            ("color", pick(&img, bs, false, 1)),
        ];
        let crop = |i: &RgbImage, (x, y): (u32, u32)| {
            let (x, y) = (x.min(i.width() - cw), y.min(i.height() - ch));
            image::imageops::crop_imm(i, x, y, cw, ch).to_image()
        };
        if edge == u32::MAX {
            marks = spots.iter().map(|(n, (x, y))| (*n, *x as f64 / w as f64, *y as f64 / h as f64)).collect();
        }
        let mut panels: Vec<Vec<RgbImage>> = spots.iter().map(|(_, at)| vec![crop(&img, *at)]).collect();
        for (label, d) in &settings {
            let (after, ms) = denoised(&img, d);
            report(&format!("{label} ({ms:.0} ms)"), &after, bs);
            for (panel, (_, at)) in panels.iter_mut().zip(&spots) {
                panel.push(crop(&after, *at));
            }
        }
        for (panel, (name, _)) in panels.iter().zip(&spots) {
            let file = out
                .join(format!("{}-{name}.png", if edge == u32::MAX { "full".to_string() } else { edge.to_string() }));
            strip(panel).save(&file).expect("บันทึกภาพตัดไม่ได้");
            println!("  ภาพตัด: {} (ซ้าย = ก่อน แล้วตามลำดับค่าข้างบน)", file.display());
        }
    }

    if let Some(jpeg) = args.get(2) {
        let lr = image::open(jpeg).expect("เปิด JPEG ไม่ได้").into_rgb8();
        let long = lr.width().max(lr.height());
        let bs = ((32.0 * long as f64 / 6000.0).round() as usize).max(8);
        println!("\n== JPEG จาก Lightroom {}×{} · บล็อก {bs} ==", lr.width(), lr.height());
        report("Lightroom", &lr, bs);
        // ส่วนเดียวกันโดยประมาณ (JPEG อาจถูกตัดกรอบ — ตำแหน่งคลาดได้)
        for (name, fx, fy) in &marks {
            let (cw, ch) = (480.min(lr.width()), 360.min(lr.height()));
            let x = ((fx * lr.width() as f64) as u32).min(lr.width() - cw);
            let y = ((fy * lr.height() as f64) as u32).min(lr.height() - ch);
            let file = out.join(format!("lightroom-{name}.png"));
            image::imageops::crop_imm(&lr, x, y, cw, ch).to_image().save(&file).expect("บันทึกภาพตัดไม่ได้");
        }
        let (same, _) = puri_core::raw::base_image(&bytes, long).expect("ล้างไฟล์ RAW ไม่ได้");
        report("ของเราขนาดเดียวกัน (ก่อน)", &same, bs);
        for (label, d) in &settings {
            report(label, &denoised(&same, d).0, bs);
        }
    }
}
