//! ลองฟิลเตอร์กับรูปจริงตอนปรับสูตร: `cargo run --release -p puri-core --example filter_sheet -- <โฟลเดอร์ปลายทาง> <ด้านยาว> <รูป>...`
//! พิมพ์ด้วยว่าแต่ละแบบต่างจากภาพเดิม และต่างจากแบบที่ใกล้ที่สุดแค่ไหน (ΔE เฉลี่ยทุกรูป) — กันแบบที่บางจนไม่เห็น และสองแบบที่เหมือนกัน
//! ได้ `<ลำดับรูป>-<ลำดับฟิลเตอร์>-<id>.png` ที่ความแรง 80 (ค่าที่ได้เมื่อกดเลือก) และ `-00-none.png` ของภาพเดิม · `ONLY=id,id` = เฉพาะบางแบบ

use puri_core::filters::{self, Filter};

fn main() {
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().expect("โฟลเดอร์ปลายทาง"));
    let edge: u32 = args.next().and_then(|v| v.parse().ok()).expect("ด้านยาว");
    let only = std::env::var("ONLY").unwrap_or_default();
    let amount: f64 = std::env::var("AMOUNT").ok().and_then(|v| v.parse().ok()).unwrap_or(80.0);
    let ids: Vec<&str> = filters::ids().filter(|id| only.is_empty() || only.split(',').any(|o| o == *id)).collect();
    // ช่องแรก = ภาพเดิม
    let mut looks: Vec<Vec<[f64; 3]>> = vec![Vec::new(); ids.len() + 1];
    let lab = |img: &image::RgbImage| -> Vec<[f64; 3]> {
        img.pixels().step_by(13).map(|p| puri_core::base_look::to_lab(p.0.map(|v| f64::from(v) / 255.0))).collect()
    };
    for (i, path) in args.enumerate() {
        let img = image::open(&path).expect("เปิดรูป").thumbnail(edge, edge).into_rgb8();
        img.save(out.join(format!("{i:02}-00-none.png"))).unwrap();
        looks[0].extend(lab(&img));
        for (k, id) in ids.iter().enumerate() {
            let mut px = img.clone();
            let (w, h) = (img.width() as usize, img.height() as usize);
            let at = puri_core::adjust::Placement { long: w.max(h) as f64, x: 0, y: 0, width: w, height: h };
            filters::apply(&mut px, w, h, 3, Some(&Filter { id: id.to_string(), amount }), Some(at));
            looks[k + 1].extend(lab(&px));
            px.save(out.join(format!("{i:02}-{:02}-{id}.png", k + 1))).unwrap();
        }
    }
    let far = |a: usize, b: usize| -> f64 {
        let sum: f64 = looks[a]
            .iter()
            .zip(&looks[b])
            .map(|(p, q)| (0..3).map(|c| (p[c] - q[c]).powi(2)).sum::<f64>().sqrt())
            .sum();
        sum / looks[a].len() as f64
    };
    for k in 1..looks.len() {
        let near =
            (1..looks.len()).filter(|&o| o != k).map(|o| (far(k, o), ids[o - 1])).min_by(|a, b| a.0.total_cmp(&b.0));
        println!("{:<12} ต่างจากเดิม {:>5.1} · ใกล้สุด {near:.1?}", ids[k - 1], far(0, k));
    }
}
