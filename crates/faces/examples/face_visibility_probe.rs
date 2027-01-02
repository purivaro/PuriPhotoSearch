//! ค่าที่คลังเก็บของแต่ละใบหน้า (คะแนนตัวตรวจ · ความยาวเวกเตอร์ · สัดส่วนกรอบ) เทียบกับหน้าจริงในรูป — ใช้เลือกเกณฑ์ว่าใบไหนดูออกว่าเป็นใคร
//!   cargo run --release -p puri-faces --example face_visibility_probe -- <โฟลเดอร์โมเดล> <โฟลเดอร์รูป> <โฟลเดอร์ผล>
//! อ่านรูปอย่างเดียว · ผล = faces.csv และครอปของแต่ละใบ (เป็นหน้าคนจริง ห้ามนำขึ้น git)
fn main() -> puri_faces::Result<()> {
    use std::io::Write;
    let args: Vec<String> = std::env::args().collect();
    let (models, photos, out) =
        (std::path::PathBuf::from(&args[1]), std::path::PathBuf::from(&args[2]), std::path::PathBuf::from(&args[3]));
    std::fs::create_dir_all(&out)?;
    let mut files: Vec<_> = std::fs::read_dir(&photos)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
                && (ext == "jpg" || ext == "jpeg" || puri_core::raw::is_raw_ext(&ext))
        })
        .collect();
    files.sort();
    let mut engine = puri_faces::FaceEngine::load(&models, "det_10g.onnx", "w600k_r50.onnx", 8)?;
    let mut csv = std::io::BufWriter::new(std::fs::File::create(out.join("faces.csv"))?);
    writeln!(csv, "id,photo,score,norm,w,h,eye,yaw,nose,vec")?;
    let mut n = 0;
    for f in &files {
        let img = puri_faces::prepare(&std::fs::read(f)?)?.image;
        for d in engine.detect(&img)? {
            let v = engine.embed(&img, &d.landmarks)?;
            let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            let [x1, y1, x2, y2] = d.bbox;
            let (w, h) = (x2 - x1, y2 - y1);
            let l = d.landmarks;
            let (ex, ey) = (l[1][0] - l[0][0], l[1][1] - l[0][1]);
            let eye = (ex * ex + ey * ey).sqrt();
            // จมูกห่างจากกึ่งกลางตา ตามแนวแกนตา (เทียบความสูงกรอบ) — หน้าตรง ≈ 0
            let (mx, my) = ((l[0][0] + l[1][0]) / 2.0, (l[0][1] + l[1][1]) / 2.0);
            let yaw = ((l[2][0] - mx) * ex + (l[2][1] - my) * ey) / eye.max(1e-3) / h;
            let vec: Vec<String> = v.iter().map(|x| format!("{:.4}", x / norm)).collect();
            writeln!(
                csv,
                "{n},{},{:.4},{norm:.3},{w:.1},{h:.1},{:.3},{yaw:.3},{:.3},{}",
                f.file_stem().unwrap_or_default().to_string_lossy(),
                d.score,
                eye / h,
                (l[2][0] - x1) / w,
                vec.join(" ")
            )?;
            let pad = 0.45;
            let (cx, cy, half) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0, w.max(h) * (0.5 + pad));
            let (iw, ih) = (img.width() as f32, img.height() as f32);
            let (ax, ay) = ((cx - half).clamp(0.0, iw - 2.0), (cy - half).clamp(0.0, ih - 2.0));
            let (bw, bh) = ((cx + half).min(iw) - ax, (cy + half).min(ih) - ay);
            image::imageops::crop_imm(&img, ax as u32, ay as u32, bw.max(1.0) as u32, bh.max(1.0) as u32)
                .to_image()
                .save(out.join(format!("{n}.png")))?;
            n += 1;
        }
    }
    println!("{} รูป {n} ใบหน้า", files.len());
    Ok(())
}
