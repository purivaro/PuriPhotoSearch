//! ดู 106 จุดบนใบหน้าจริง (เครื่องมือของนักพัฒนา อ่านรูปอย่างเดียว เขียนเฉพาะในโฟลเดอร์ผล)
//!
//! ```text
//! cargo run --release -p puri-faces --example landmarks_probe -- <โฟลเดอร์ 2d106det> <โฟลเดอร์ผล> < รายการ
//! ```
//! รายการ: บรรทัดละหน้า `รูป x y w h` (สัดส่วนของภาพ คั่นด้วยแท็บ) · ได้ภาพตัดรอบหน้าและไฟล์ `.mvg` ของจุดพร้อมเลข (`magick -draw @ไฟล์`)

#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
fn main() {
    use std::io::BufRead;
    use std::path::Path;

    const SIDE: u32 = 720;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let provider = puri_faces::subject::provider().expect("build นี้มีโมเดล");
    let reader = (provider.eyes.expect("มีตัวหาจุด").factory)(Path::new(&args[0])).expect("โหลดโมเดล");
    for (n, line) in std::io::stdin().lock().lines().enumerate() {
        let line = line.expect("อ่านรายการ");
        let mut it = line.split('\t');
        let img = image::open(it.next().expect("รูป")).expect("เปิดรูป").into_rgb8();
        let b: Vec<f64> = it.map(|v| v.trim().parse().expect("ตัวเลข")).collect();
        let (w, h) = (f64::from(img.width()), f64::from(img.height()));
        let face = [b[0] * w, b[1] * h, b[2] * w, b[3] * h];
        let started = std::time::Instant::now();
        let (points, c) = puri_core::face_shape::measure(&img, face, reader.as_ref()).expect("หาจุด");
        let ms = started.elapsed().as_secs_f64() * 1e3;
        let side = face[2].max(face[3]) * 1.6;
        let (x0, y0) = (face[0] + face[2] / 2.0 - side / 2.0, face[1] + face[3] / 2.0 - side / 2.0);
        let crop = image::RgbImage::from_fn(SIDE, SIDE, |x, y| {
            let at = |v: u32, from: f64| (from + (f64::from(v) + 0.5) * side / f64::from(SIDE)) as i64;
            let (sx, sy) = (at(x, x0), at(y, y0));
            if sx < 0 || sy < 0 || sx >= w as i64 || sy >= h as i64 {
                return image::Rgb([0, 0, 0]);
            }
            *img.get_pixel(sx as u32, sy as u32)
        });
        let out = Path::new(&args[1]).join(format!("{n:03}"));
        crop.save(out.with_extension("jpg")).expect("เขียนผล");
        let scale = f64::from(SIDE) / side;
        let mut mvg = String::from("font-size 11 fill yellow stroke none\n");
        let at = |i: usize| ((points[i][0] - x0) * scale, (points[i][1] - y0) * scale);
        for i in 0..points.len() {
            let (x, y) = at(i);
            mvg += &format!("circle {x:.1},{y:.1} {:.1},{y:.1}\ntext {:.1},{:.1} '{i}'\n", x + 1.8, x + 3.0, y + 3.0);
        }
        // เส้นของแต่ละส่วนตามลำดับจุด: เรียงผิด = เส้นไขว้กัน
        use puri_core::face_shape::{BROWS, CONTOUR, EYES, LIPS, MOUTH};
        let line = |of: &[usize], closed: bool| {
            let p: Vec<String> = of.iter().map(|&i| at(i)).map(|(x, y)| format!("{x:.1},{y:.1}")).collect();
            format!("fill none stroke lime {} {}\n", if closed { "polygon" } else { "polyline" }, p.join(" "))
        };
        let shapes = [&EYES[0][..], &EYES[1], &BROWS[0], &BROWS[1], &LIPS, &MOUTH];
        mvg += &line(&CONTOUR, false);
        for s in shapes {
            mvg += &line(s, true);
        }
        std::fs::write(out.with_extension("mvg"), mvg).expect("เขียนผล");
        println!(
            "{n:02}\t{:.0}\t{:.2}\t{:.2}\t{:+.2}\t{:.2}\t{:.3}\t{ms:.1}",
            face[2], c.eyes, c.even, c.nose, c.mouth, c.shift
        );
    }
}

#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
fn main() {}
