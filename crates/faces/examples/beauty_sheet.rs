//! เทียบก่อน/หลังแต่งหน้าบนใบหน้าจริง (เครื่องมือของนักพัฒนา อ่านรูปอย่างเดียว เขียนเฉพาะในโฟลเดอร์ผล)
//!
//! ```text
//! cargo run --release -p puri-faces --example beauty_sheet -- <โฟลเดอร์ 2d106det> <โฟลเดอร์ผล> '<json ของแถบ>' < รายการ
//! ```
//! รายการ: บรรทัดละหน้า `รูป x y w h` (สัดส่วนของภาพ คั่นด้วยแท็บ) · ได้ภาพละหน้า: ก่อน | หลัง (รอบหน้า) ที่พิกเซลจริงหรือขยายให้กว้างเท่ากัน

#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
fn main() {
    use puri_core::{edit, face_shape, retouch};
    use std::path::Path;

    const SIDE: u32 = 560;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let look: retouch::Look = serde_json::from_str(&args[2]).expect("json ของแถบ");
    let provider = puri_faces::subject::provider().expect("build นี้มีโมเดล");
    let reader = (provider.eyes.expect("มีตัวหาจุด").factory)(Path::new(&args[0])).expect("โหลดโมเดล");
    let list = std::io::read_to_string(std::io::stdin()).expect("อ่านรายการ");
    let lines: Vec<&str> = list.lines().collect();
    let one = |n: usize, line: &str| {
        let mut it = line.split('\t');
        let img = image::open(it.next().expect("รูป")).expect("เปิดรูป").into_rgb8();
        let b: Vec<f64> = it.map(|v| v.trim().parse().expect("ตัวเลข")).collect();
        let face = [b[0], b[1], b[2], b[3]];
        let shape = face_shape::find(&img, face, reader.as_ref()).expect("หาจุด");
        let found = shape.is_some();
        let retouch = retouch::Retouch {
            faces: vec![face],
            look,
            shapes: face_shape::Attached(std::sync::Arc::new(vec![shape])),
            ..Default::default()
        };
        let settings = edit::EditSettings { retouch: Some(retouch), ..Default::default() };
        let started = std::time::Instant::now();
        let after = edit::render(image::DynamicImage::ImageRgb8(img.clone()), &settings).into_rgb8();
        let ms = started.elapsed().as_secs_f64() * 1e3;
        let (w, h) = (f64::from(img.width()), f64::from(img.height()));
        let side = (b[2] * w).max(b[3] * h) * 1.25;
        let (x0, y0) = ((b[0] + b[2] / 2.0) * w - side / 2.0, (b[1] + b[3] / 2.0) * h - side / 2.0);
        let crop = |img: &image::RgbImage| {
            let (x, y) = (x0.clamp(0.0, w - side) as u32, y0.clamp(0.0, h - side) as u32);
            let cut = image::imageops::crop_imm(img, x, y, side as u32, side as u32).to_image();
            image::imageops::resize(&cut, SIDE, SIDE, image::imageops::FilterType::CatmullRom)
        };
        let mut sheet = image::RgbImage::new(SIDE * 2 + 4, SIDE);
        image::imageops::replace(&mut sheet, &crop(&img), 0, 0);
        image::imageops::replace(&mut sheet, &crop(&after), i64::from(SIDE) + 4, 0);
        sheet.save(Path::new(&args[1]).join(format!("{n:02}.png"))).expect("เขียนผล");
        println!("{n:02}\tหน้ากว้าง {:.0}\tจุด {found}\t{ms:.0} ms", b[2] * w);
    };
    std::thread::scope(|scope| {
        for k in 0..6 {
            let (one, lines) = (&one, &lines);
            scope.spawn(move || lines.iter().enumerate().skip(k).step_by(6).for_each(|(n, line)| one(n, line)));
        }
    });
}

#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
fn main() {}
