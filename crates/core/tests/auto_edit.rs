//! แต่งให้เลย (DECISIONS ข้อ 79): แต่งทุกรูปที่ยังไม่ได้แต่งของกิจกรรมด้วยคลิกเดียว และเลิกทำทั้งชุด

mod common;

use common::*;
use serde_json::{json, Value};
use std::path::Path;

fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap_or_else(|| panic!("not an array: {v}"))
}

fn jpeg(img: &image::RgbImage) -> Vec<u8> {
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode_image(img).unwrap();
    out
}

/// พื้นหลังสว่าง `back` และใบหน้าสว่าง `face` ในกรอบที่ `FakeAnalyzer` ตอบ (x 0.3–0.55 · y 0.2–0.6)
fn portrait(back: u8, face: u8) -> Vec<u8> {
    jpeg(&image::RgbImage::from_fn(300, 200, |x, y| {
        let v = if (90..165).contains(&x) && (40..120).contains(&y) { face } else { back };
        image::Rgb([v, v, v])
    }))
}

/// ใส่ XMP ของ Lightroom (มีค่าที่แต่ง) ให้ JPEG
fn from_lightroom(jpeg: &[u8]) -> Vec<u8> {
    let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:ProcessVersion="15.4" crs:HasSettings="True" crs:Exposure2012="+0.50" crs:Contrast2012="+10"/></rdf:RDF></x:xmpmeta>"#;
    let payload = [b"http://ns.adobe.com/xap/1.0/\0".as_slice(), xmp.as_bytes()].concat();
    let mut out = jpeg[..2].to_vec();
    out.extend([0xFF, 0xE1]);
    out.extend(((payload.len() + 2) as u16).to_be_bytes());
    out.extend(payload);
    out.extend(&jpeg[2..]);
    out
}

fn import(lib: &Lib, root: &Path, analyze_faces: bool) -> String {
    let preview = lib.preview(root);
    lib.call(
        "commit_import",
        json!({ "previewId": preview["previewId"], "requestId": new_id(), "mode": "single_event",
                "drafts": drafts_of(&preview, "single_event", |_| true),
                "analyzeFaces": analyze_faces, "watch": false, "includeRaw": true }),
    );
    lib.run_jobs();
    lib.query(json!({}))["items"][0]["eventId"].as_str().unwrap().to_string()
}

/// preset ที่ตั้งเป็นตัวโปรดแล้ว (คอนทราสต์ 12 · ความสด 8) — คืนรหัส
fn favorite(lib: &Lib) -> String {
    let preset =
        lib.call("save_edit_preset", json!({ "name": "งานบุญ", "adjust": { "contrast": 12.0, "vibrance": 8.0 } }));
    assert_eq!(preset["favorite"], false);
    let list = lib.call("set_favorite_preset", json!({ "id": preset["id"] }));
    assert!(arr(&list).iter().any(|p| p["id"] == preset["id"] && p["favorite"] == true));
    preset["id"].as_str().unwrap().to_string()
}

fn edit_of(lib: &Lib, name: &str) -> Value {
    lib.call("get_photo_details", json!({ "photoId": lib.photo_id(name) }))["edit"]["settings"].clone()
}

#[test]
fn one_click_edits_every_unedited_photo_and_undo_keeps_what_was_edited_later() {
    let lib = Lib::with_ai();
    lib.install_model();
    let root = lib.photos().join("2026-12-26 งานบุญ");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("dark_face.jpg"), portrait(150, 40)).unwrap();
    std::fs::write(root.join("bright_face.jpg"), portrait(150, 140)).unwrap();
    std::fs::write(root.join("mine.jpg"), portrait(120, 80)).unwrap();
    std::fs::write(root.join("lightroom.jpg"), from_lightroom(&portrait(120, 100))).unwrap();
    let scene = puri_core::raw::Linear::from_fn(300, 200, |x, _| {
        let v = 0.04 + 0.1 * x as f32 / 300.0;
        image::Rgb([v, v, v])
    });
    std::fs::write(root.join("only.dng"), puri_core::raw::test_dng(&scene, 1, "2026:12:26 09:00:00")).unwrap();
    let event = import(&lib, &root, true);
    let files = tree_state(&root);
    let mine = json!({ "rotate": 90, "adjust": { "exposure": -0.3 } });
    lib.call("save_photo_edit", json!({ "photoId": lib.photo_id("mine.jpg"), "settings": mine }));
    let mine = edit_of(&lib, "mine.jpg");
    let status = || lib.call("get_auto_edit_status", json!({ "eventId": event }));

    // ยังไม่ได้เลือก preset ตัวโปรด: ไม่เริ่ม
    assert_eq!((status()["preset"].clone(), status()["unedited"].clone()), (Value::Null, json!(4)));
    assert_eq!(lib.try_call("start_auto_edit", json!({ "eventId": event })).unwrap_err().code, "INVALID_INPUT");
    favorite(&lib);
    assert_eq!(status()["preset"]["name"], "งานบุญ");

    let job = lib.call("start_auto_edit", json!({ "eventId": event }));
    assert_eq!((job["kind"].as_str(), job["counts"]["total"].as_i64()), (Some("auto_edit"), Some(4)));
    assert_eq!(lib.call("start_auto_edit", json!({ "eventId": event }))["id"], job["id"], "ดับเบิลคลิกไม่สร้างงานซ้ำ");
    assert_eq!(lib.call("get_cull_status", json!({ "eventId": event }))["job"], Value::Null, "ไม่ปนกับ AI ช่วยคัด");
    lib.run_jobs();
    let s = status();
    assert_eq!((s["job"]["id"].clone(), s["job"]["state"].as_str()), (job["id"].clone(), Some("completed")), "{s}");
    let counts = &s["job"]["counts"];
    assert_eq!(
        (counts["done"].as_i64(), counts["skipped"].as_i64(), counts["failed"].as_i64()),
        (Some(3), Some(1), Some(0))
    );

    // preset ครบทุกรูป · แสงของแต่ละรูปต่างกันตามใบหน้า · งานของผู้ใช้และของ Lightroom ไม่ถูกแตะ
    let (dark, bright, raw) =
        (edit_of(&lib, "dark_face.jpg"), edit_of(&lib, "bright_face.jpg"), edit_of(&lib, "only.dng"));
    for e in [&dark, &bright, &raw] {
        assert_eq!(
            (e["adjust"]["contrast"].as_f64(), e["adjust"]["vibrance"].as_f64()),
            (Some(12.0), Some(8.0)),
            "{e}"
        );
    }
    let lift = |e: &Value| e["adjust"]["exposure"].as_f64().unwrap() * 40.0 + e["adjust"]["shadows"].as_f64().unwrap();
    assert!(lift(&dark) > lift(&bright) + 5.0, "หน้ามืดต้องสว่างขึ้นมากกว่า: {dark} {bright}");
    assert_eq!(raw["adjust"]["sharpen"]["amount"], 40.0, "ค่าตั้งต้นของ RAW ยังอยู่");
    assert_eq!(edit_of(&lib, "mine.jpg"), mine);
    assert_eq!(edit_of(&lib, "lightroom.jpg"), Value::Null);

    // กดซ้ำ: เหลือเฉพาะรูปจาก Lightroom → ข้ามอีก ไม่มีอะไรเปลี่ยน ไม่มีรายการใหม่
    let operations = || lib.call("list_operations", json!({ "limit": 50, "undoableOnly": false }))["items"].clone();
    let before = arr(&operations()).len();
    lib.call("start_auto_edit", json!({ "eventId": event }));
    lib.run_jobs();
    assert_eq!(arr(&operations()).len(), before);

    // ประวัติ: รายการเดียวของทั้งชุด ย้อนได้
    let entry = operations()[0].clone();
    assert_eq!(
        (entry["kind"].as_str(), entry["count"].as_i64(), entry["undo"].as_str()),
        (Some("auto_edit"), Some(3), Some("available")),
        "{entry}"
    );
    assert_eq!(
        (entry["presetName"].as_str(), entry["eventTitle"].as_str().map(|t| t.contains("งานบุญ"))),
        (Some("งานบุญ"), Some(true))
    );
    let undoable = lib.call("list_operations", json!({ "limit": 50, "undoableOnly": true }));
    assert!(arr(&undoable["items"]).iter().any(|o| o["id"] == entry["id"]));
    assert_eq!(
        (status()["last"]["operationId"].clone(), status()["last"]["edited"].clone()),
        (entry["id"].clone(), json!(3))
    );

    // ผู้ใช้แต่งต่อหนึ่งรูป → เลิกทำทั้งชุดคงรูปนั้นไว้
    lib.call(
        "save_photo_edit",
        json!({ "photoId": lib.photo_id("dark_face.jpg"), "settings": { "adjust": { "exposure": 0.9 } } }),
    );
    let after = edit_of(&lib, "dark_face.jpg");
    assert_eq!(status()["last"]["edited"], 2);
    let undone = lib.call("undo_operation", json!({ "operationId": entry["id"] }));
    assert_eq!((undone["restored"].as_i64(), undone["kept"].as_i64()), (Some(2), Some(1)));
    assert_eq!(edit_of(&lib, "bright_face.jpg"), Value::Null);
    assert_eq!(edit_of(&lib, "only.dng"), Value::Null);
    assert_eq!(edit_of(&lib, "dark_face.jpg"), after);
    assert_eq!(edit_of(&lib, "mine.jpg"), mine);
    assert_eq!(status()["last"], Value::Null, "เลิกทำแล้วไม่เสนออีก");
    assert_eq!(tree_state(&root), files, "ไฟล์ต้นฉบับไม่ถูกแตะ");

    // แต่งใหม่หลังเลิกทำได้ผลเดิม
    lib.call("start_auto_edit", json!({ "eventId": event }));
    lib.run_jobs();
    assert_eq!(edit_of(&lib, "bright_face.jpg"), bright);
    // สั่งเลิกทำรายการเดิมซ้ำ (ดับเบิลคลิก) ไม่แตะการแต่งรอบใหม่
    let _ = lib.try_call("undo_operation", json!({ "operationId": entry["id"] }));
    assert_eq!(edit_of(&lib, "bright_face.jpg"), bright);
    assert_eq!(lib.try_call("start_auto_edit", json!({ "eventId": "nope" })).unwrap_err().code, "NOT_FOUND");
}

#[test]
fn a_cancelled_run_changes_nothing_and_a_deleted_preset_is_asked_for_again() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-12-27 ยกเลิก");
    std::fs::create_dir_all(&root).unwrap();
    for i in 0..3 {
        std::fs::write(root.join(format!("{i}.jpg")), portrait(100 + i * 10, 60)).unwrap();
    }
    let event = import(&lib, &root, true);
    let preset = favorite(&lib);
    let job = lib.call("start_auto_edit", json!({ "eventId": event }));
    lib.call("cancel_job", json!({ "jobId": job["id"] }));
    lib.run_jobs();
    let status = lib.call("get_auto_edit_status", json!({ "eventId": event }));
    assert_eq!(
        (status["job"]["state"].as_str(), status["unedited"].as_i64()),
        (Some("cancelled"), Some(3)),
        "{status}"
    );
    assert_eq!((status["last"].clone(), lib.count("SELECT COUNT(*) FROM photo_edits")), (Value::Null, 0));

    // ไฟล์หายหนึ่งรูประหว่างรอคิว: รูปอื่นแต่งครบ รูปนั้นบอกเหตุ
    lib.call("start_auto_edit", json!({ "eventId": event }));
    std::fs::remove_file(root.join("1.jpg")).unwrap();
    lib.run_jobs();
    let status = lib.call("get_auto_edit_status", json!({ "eventId": event }));
    assert_eq!(status["job"]["state"], "completed_with_errors");
    assert_eq!((status["job"]["counts"]["done"].as_i64(), status["last"]["edited"].as_i64()), (Some(2), Some(2)));
    lib.call("undo_operation", json!({ "operationId": status["last"]["operationId"] }));

    lib.call("delete_edit_preset", json!({ "id": preset }));
    assert_eq!(lib.call("get_auto_edit_status", json!({ "eventId": event }))["preset"], Value::Null);
    assert_eq!(lib.try_call("start_auto_edit", json!({ "eventId": event })).unwrap_err().code, "INVALID_INPUT");
}

#[test]
fn photos_waiting_for_their_face_scan_are_still_lit_by_face_without_saving_faces() {
    let edit = |scan: bool| {
        let lib = Lib::with_ai();
        lib.install_model();
        let root = lib.photos().join("2026-12-28 แต่งก่อน");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.jpg"), portrait(150, 40)).unwrap();
        let event = import(&lib, &root, scan);
        favorite(&lib);
        lib.call("start_auto_edit", json!({ "eventId": event }));
        lib.run_jobs();
        (edit_of(&lib, "a.jpg"), lib.count("SELECT COUNT(*) FROM faces"))
    };
    let (scanned, found) = edit(true);
    let (later, saved) = edit(false);
    assert_eq!((found, saved), (1, 0), "หาใบหน้าเฉพาะตอนคิดแสง ไม่บันทึกลงคลัง");
    let exposure = |e: &Value| e["adjust"]["exposure"].as_f64().unwrap();
    assert!((exposure(&scanned) - exposure(&later)).abs() < 0.06, "{scanned} {later}");
}
