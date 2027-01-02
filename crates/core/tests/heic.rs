//! รูป HEIC ของ iPhone ตลอดเส้นทางของแอป (DECISIONS ข้อ 106)
//!
//! `fixtures/phone.heic` เป็นภาพที่วาดขึ้น เก็บแบบเดียวกับ iPhone ถ่ายแนวตั้ง: พิกเซลเป็นแนวนอน มีคำสั่งหมุนในไฟล์ และ EXIF บอก
//! Orientation 6 ด้วย · ตั้งตรงแล้วเป็น 360×480 มุมบนแดง–เขียว มุมล่างน้ำเงิน–เหลือง

mod common;

use common::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const PHONE: &[u8] = include_bytes!("fixtures/phone.heic");

fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap_or_else(|| panic!("not an array: {v}"))
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_else(|| panic!("not text: {v}"))
}

/// เป็น JPEG (WebView ของ Windows เปิด HEIC ไม่ได้) และตั้งตรง · คืนขนาดภาพ
#[track_caller]
fn upright_jpeg(bytes: &[u8]) -> (u32, u32) {
    assert!(bytes.starts_with(&[0xFF, 0xD8]), "ต้องเป็น JPEG");
    assert_eq!(puri_core::media::read_exif(bytes).orientation, 1);
    let img = image::load_from_memory(bytes).unwrap().to_rgb8();
    let (w, h) = img.dimensions();
    let at = |x: u32, y: u32| img.get_pixel(x, y).0;
    let (dx, dy) = (w / 20, h / 20);
    let want = [[208u8, 32, 32], [32, 160, 48], [32, 64, 192], [224, 192, 32]];
    let got = [at(dx, dy), at(w - 1 - dx, dy), at(dx, h - 1 - dy), at(w - 1 - dx, h - 1 - dy)];
    for (got, want) in got.iter().zip(want) {
        assert!(got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 20), "มุมไม่ตรง ได้ {got:?} ควรเป็น {want:?}");
    }
    (w, h)
}

fn event(lib: &Lib, files: &[(&str, &[u8])]) -> PathBuf {
    let root = lib.photos().join("700103 จากไอโฟน");
    std::fs::create_dir_all(&root).unwrap();
    for (name, bytes) in files {
        std::fs::write(root.join(name), bytes).unwrap();
    }
    root
}

fn asset(lib: &Lib, kind: &str, id: &str) -> Result<Vec<u8>, puri_core::error::AppError> {
    puri_core::api::asset(&lib.app, &format!("{kind}/{id}")).map(|a| {
        assert_eq!(a.mime, "image/jpeg");
        a.bytes
    })
}

fn export(lib: &Lib, ids: &[&str], dest: &Path, extra: Value) -> Value {
    std::fs::create_dir_all(dest).unwrap();
    let mut args = json!({ "selection": { "kind": "explicit", "photoIds": ids }, "destination": dest });
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    let plan = lib.call("preview_export", args);
    assert_eq!(plan["canStart"], true, "{plan}");
    let job = lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    lib.call("get_export_report", json!({ "jobId": job["id"] }))
}

#[test]
fn phone_photos_join_the_library_like_any_other() {
    let lib = Lib::with_ai();
    lib.install_model();
    let root = event(
        &lib,
        &[
            ("IMG_0001.HEIC", PHONE),
            ("IMG_0001.MOV", b"live photo"),
            ("DSC_1.HIF", PHONE),
            ("b.jpg", &jpeg_bytes(400, 300, 40)),
        ],
    );
    let preview = lib.preview(&root);
    assert_eq!(preview["single"]["photoCount"], 3, "วิดีโอของ Live Photo ไม่ใช่รูป");
    assert_eq!(preview["single"]["unsupportedCount"], 0);
    let sample = format!("draft/{}/{}", text(&preview["previewId"]), text(&preview["single"]["draftId"]));
    upright_jpeg(&puri_core::api::asset(&lib.app, &sample).unwrap().bytes);

    let before = tree_state(&root);
    lib.import(&root, "single_event", |_| true);
    let events = lib.call("list_events", json!({}));
    assert_eq!((&events[0]["thumbReadyCount"], &events[0]["failedCount"]), (&json!(3), &json!(0)));
    let id = lib.photo_id("IMG_0001.HEIC");
    let details = lib.call("get_photo_details", json!({ "photoId": id }));
    assert_eq!((&details["width"], &details["height"]), (&json!(360), &json!(480)), "ขนาดที่ตั้งตรงแล้ว");
    assert_eq!(details["takenAt"].as_str().map(|t| &t[..19]), Some("2026-12-31T10:20:30"), "{details}");
    assert_eq!(details["raw"], false);
    assert_eq!(arr(&details["faces"]).len(), 1, "หาใบหน้าจากรูป HEIC ได้");
    let face = details["faces"][0]["id"].as_str().unwrap();
    assert!(asset(&lib, "face", face).unwrap().starts_with(&[0xFF, 0xD8]));

    for kind in ["thumb", "photo", "original", "full"] {
        let size = upright_jpeg(&asset(&lib, kind, &id).unwrap());
        assert_eq!(size, if kind == "thumb" { (384, 512) } else { (360, 480) }, "{kind}");
    }
    assert_eq!(tree_state(&root), before, "ต้นฉบับไม่ถูกแตะ");

    // ไดรฟ์ไม่ได้ต่อ: ภาพที่เคยเปิดแล้วยังดูได้
    std::fs::rename(&root, lib.photos().join("ย้ายไปแล้ว")).unwrap();
    assert_eq!(upright_jpeg(&asset(&lib, "photo", &id).unwrap()), (360, 480));
}

/// โทรศัพท์และโปรแกรมส่งรูปบางตัวตั้งชื่อไฟล์ HEIC เป็น .jpg (และกลับกัน): ดูที่เนื้อหา ไม่ใช่นามสกุล
#[test]
fn the_content_decides_not_the_extension() {
    let lib = Lib::new();
    let root = event(&lib, &[("จริงเป็น heic.jpg", PHONE), ("จริงเป็น jpeg.heic", &jpeg_bytes(400, 300, 40))]);
    lib.import(&root, "single_event", |_| true);
    let id = lib.photo_id("จริงเป็น heic.jpg");
    for kind in ["thumb", "photo", "original", "full"] {
        let size = upright_jpeg(&asset(&lib, kind, &id).unwrap());
        assert_eq!(size, if kind == "thumb" { (384, 512) } else { (360, 480) }, "{kind}");
    }
    let id = lib.photo_id("จริงเป็น jpeg.heic");
    for kind in ["photo", "original", "full"] {
        let img = image::load_from_memory(&asset(&lib, kind, &id).unwrap()).unwrap();
        assert_eq!((img.width(), img.height()), (400, 300), "{kind}");
    }
}

/// ผู้รับหลายเครื่องเปิด HEIC ไม่ได้: สำเนาเป็น JPEG เสมอ แม้ไม่ได้แต่งและไม่ได้ย่อ
#[test]
fn copies_are_always_jpeg_with_the_date_kept() {
    let lib = Lib::new();
    let root = event(&lib, &[("IMG_0001.HEIC", PHONE), ("b.jpg", &jpeg_bytes(400, 300, 40))]);
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let id = lib.photo_id("IMG_0001.HEIC");
    let plain = lib.photo_id("b.jpg");

    let taken = |bytes: &[u8]| puri_core::media::read_exif(bytes).taken_at_local;
    let dest = lib.tmp.path().join("เดิม");
    let report = export(&lib, &[&id, &plain], &dest, json!({}));
    assert_eq!((&report["copied"], &report["failed"]), (&json!(2), &json!(0)), "{report}");
    assert!(!dest.join("IMG_0001.HEIC").exists());
    let copy = std::fs::read(dest.join("IMG_0001.jpg")).unwrap();
    assert_eq!(upright_jpeg(&copy), (360, 480));
    assert_eq!(taken(&copy).as_deref(), Some("2026-12-31T10:20:30"));
    assert_eq!(
        std::fs::read(dest.join("b.jpg")).unwrap(),
        std::fs::read(root.join("b.jpg")).unwrap(),
        "JPEG ยังคัดลอกไฟล์เดิม"
    );

    // ย่อ + จำกัดขนาดไฟล์
    let dest = lib.tmp.path().join("ย่อ");
    export(&lib, &[&id], &dest, json!({ "resize": { "mode": "long_edge", "px": 320, "maxBytes": 300_000 } }));
    let copy = std::fs::read(dest.join("IMG_0001.jpg")).unwrap();
    assert_eq!(upright_jpeg(&copy), (240, 320));
    assert!(copy.len() <= 300_000 && taken(&copy).is_some());

    // แต่งแล้ว: หมุนตามเข็ม 90° จากภาพที่ตั้งตรง มุมซ้ายบนจึงเป็นสีน้ำเงิน (เดิมอยู่ซ้ายล่าง)
    lib.call("save_photo_edit", json!({ "photoId": id, "settings": { "rotate": 90 } }));
    for kind in ["thumb", "photo", "full"] {
        let img = image::load_from_memory(&asset(&lib, kind, &id).unwrap()).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (480, 360), "{kind}");
        let [r, g, b] = img.get_pixel(20, 20).0;
        assert!(b > 150 && r < 70 && g < 100, "{kind}: {r},{g},{b}");
    }
    let dest = lib.tmp.path().join("แต่ง");
    export(&lib, &[&id], &dest, json!({}));
    let copy = std::fs::read(dest.join("IMG_0001.jpg")).unwrap();
    let img = image::load_from_memory(&copy).unwrap();
    assert_eq!((img.width(), img.height()), (480, 360));
    assert!(taken(&copy).is_some());
    assert_eq!(tree_state(&root), before, "ต้นฉบับไม่ถูกแตะ");
}

/// "ย่อไฟล์ต้นฉบับ" เขียนทับที่เดิมด้วย JPEG จึงไม่ทำกับ HEIC (ไฟล์ .HEIC ที่ข้างในเป็น JPEG เปิดไม่ได้ในหลายแอป)
#[test]
fn originals_in_heic_are_never_shrunk_in_place() {
    let lib = Lib::new();
    let root =
        event(&lib, &[("IMG_0001.HEIC", PHONE), ("จริงเป็น heic.jpg", PHONE), ("b.jpg", &jpeg_bytes(2400, 1600, 40))]);
    lib.import(&root, "single_event", |_| true);
    let phones = || ["IMG_0001.HEIC", "จริงเป็น heic.jpg"].map(|n| std::fs::read(root.join(n)).unwrap());
    let ids: Vec<String> =
        arr(&lib.query(json!({}))["items"]).iter().map(|i| i["id"].as_str().unwrap().into()).collect();
    let plan = lib.call(
        "preview_shrink",
        json!({ "selection": { "kind": "explicit", "photoIds": ids }, "resize": { "mode": "long_edge", "px": 1600 } }),
    );
    assert_eq!((&plan["plannedCount"], &plan["notJpeg"]), (&json!(1), &json!(1)), "{plan}");
    lib.call("start_shrink", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    assert!(phones().iter().all(|b| b == PHONE));
}

/// โฟลเดอร์ที่มีแต่รูปจาก iPhone เป็นกิจกรรมได้ และไม่ติดป้าย RAW · กล้องที่บันทึก HEIF + RAW ยังไม่จับคู่
#[test]
fn bound_folders_take_phone_photos_in() {
    let lib = Lib::new();
    let root = lib.photos().join("Photos");
    for dir in ["2570/700103 จากไอโฟน", "2570/700104 กล้อง"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    std::fs::write(root.join("2570/700103 จากไอโฟน/IMG_0001.HEIC"), PHONE).unwrap();
    std::fs::write(root.join("2570/700104 กล้อง/DSC_1.HIF"), PHONE).unwrap();
    std::fs::write(root.join("2570/700104 กล้อง/DSC_1.ARW"), b"not a real photo").unwrap();
    lib.call("set_event_root", json!({ "path": root, "skipped": [] }));
    lib.run_jobs();
    let events = lib.call("list_events", json!({}));
    let of = |title: &str| arr(&events).iter().find(|e| e["title"] == title).unwrap_or_else(|| panic!("{events}"));
    for title in ["จากไอโฟน", "กล้อง"] {
        assert_eq!((&of(title)["photoCount"], &of(title)["rawOnly"]), (&json!(1), &json!(false)), "{title}");
    }
    let pairs = puri_core::pair::match_files(&[PathBuf::from("a/DSC_1.HIF")], &[PathBuf::from("a/DSC_1.ARW")]);
    assert!(pairs[0].is_none());

    // รูปที่มาทีหลังเข้าเอง
    std::fs::write(root.join("2570/700103 จากไอโฟน/IMG_0002.HEIC"), PHONE).unwrap();
    lib.call("sync_source_availability", json!({}));
    lib.run_jobs();
    assert_eq!(lib.query(json!({}))["total"], 3);
}
