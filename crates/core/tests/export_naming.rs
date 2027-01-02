//! โฟลเดอร์ ชื่อไฟล์ และคุณภาพของสำเนาที่ส่งออก (DECISIONS ข้อ 93)

mod common;

use common::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap_or_else(|| panic!("not an array: {v}"))
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> =
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    out.sort();
    out
}

const MORNING: &str = "700101 ตักบาตร โยมแม่";
const EVENING: &str = "700102 งานเย็น";

/// งานเช้าสามรูปในโฟลเดอร์กล้อง (เวลาที่ถ่ายไม่ตรงลำดับชื่อไฟล์) · งานเย็นหนึ่งรูป
fn fixture(lib: &Lib) -> (PathBuf, Vec<String>) {
    let root = lib.photos().join("2570");
    let dir = root.join(MORNING).join("กล้อง A");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, time) in [("B.JPG", "06:00:00"), ("A.jpg", "07:30:00"), ("C.jpg", "06:30:00")] {
        std::fs::write(dir.join(name), jpeg_with_exif(1000, 750, 1, &format!("2027:01:01 {time}"))).unwrap();
    }
    write_jpeg(&root.join(EVENING).join("D.jpg"), 9);
    lib.import(&root, "child_events", |_| true);
    let items = lib.query(json!({ "sort": "filename" }));
    let ids = arr(&items["items"]).iter().map(|i| i["id"].as_str().unwrap().to_string()).collect();
    (root, ids)
}

fn plan(lib: &Lib, ids: &[String], dest: &Path, extra: Value) -> Result<Value, puri_core::error::AppError> {
    let mut args = json!({ "selection": { "kind": "explicit", "photoIds": ids }, "destination": dest });
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    lib.try_call("preview_export", args)
}

fn start(lib: &Lib, plan: &Value) -> Value {
    assert_eq!(plan["canStart"], true, "{plan}");
    let job = lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    lib.call("get_export_report", json!({ "jobId": job["id"] }))
}

#[test]
fn copies_go_into_a_folder_named_like_the_job_or_as_typed() {
    let lib = Lib::new();
    let (root, ids) = fixture(&lib);
    let dest = lib.tmp.path().join("ส่งออก");
    std::fs::create_dir_all(&dest).unwrap();
    let before = tree_state(&root);

    // ไม่เลือกโฟลเดอร์: เหมือนเดิม และบอกชื่อโฟลเดอร์งานให้เลือกต่อได้ (ไม่ใช่โฟลเดอร์กล้องข้างใน)
    let flat = plan(&lib, &ids, &dest, json!({})).unwrap();
    assert_eq!(flat["sourceFolders"], json!([MORNING, EVENING]));
    assert_eq!((&flat["jobFolders"], &flat["copiedCount"]), (&json!([]), &json!(4)));

    // ชื่อเดียวกับงาน: โฟลเดอร์ละงาน
    let by_job = plan(&lib, &ids, &dest, json!({ "folder": { "mode": "source" } })).unwrap();
    assert_eq!((&by_job["jobFolders"], &by_job["existingFolders"]), (&json!([MORNING, EVENING]), &json!(0)));
    assert_eq!(by_job["folders"], json!([]), "ไม่ใช่การแยกตามบุคคล");
    let report = start(&lib, &by_job);
    assert_eq!((report["copied"].as_i64(), report["folderCount"].as_i64()), (Some(4), Some(2)));
    assert_eq!(report["outputFolder"], report["destination"]);
    assert_eq!(names_in(&dest), [MORNING, EVENING]);
    assert_eq!(names_in(&dest.join(MORNING)), ["A.jpg", "B.JPG", "C.jpg"]);

    // ตั้งเอง: อักขระที่ใช้ไม่ได้เป็นช่องว่าง · โฟลเดอร์เดียว = เปิดไปที่โฟลเดอร์นั้น
    let typed =
        plan(&lib, &ids[..1], &dest, json!({ "folder": { "mode": "custom", "name": " ตักบาตร/เช้า " } })).unwrap();
    assert_eq!(typed["jobFolders"], json!(["ตักบาตร เช้า"]));
    let report = start(&lib, &typed);
    assert!(report["outputFolder"].as_str().unwrap().ends_with("ตักบาตร เช้า"));
    for blank in ["", " / ", ".."] {
        assert!(
            plan(&lib, &ids, &dest, json!({ "folder": { "mode": "custom", "name": blank } })).is_err(),
            "{blank:?}"
        );
    }

    // ปลายทางอยู่นอกคลัง แต่ชื่อโฟลเดอร์ที่ตั้งเป็นโฟลเดอร์ของกิจกรรมในคลัง: ไม่ให้เริ่ม
    let blocked =
        plan(&lib, &ids[..1], &lib.photos(), json!({ "folder": { "mode": "custom", "name": "2570" } })).unwrap();
    assert_eq!(blocked["canStart"], false);
    assert!(blocked["blockedReason"].as_str().unwrap().starts_with("โฟลเดอร์ “2570” อยู่ในคลังแล้ว"), "{blocked}");
    assert_eq!(tree_state(&root), before, "ต้นฉบับไม่ถูกแตะ");
}

#[test]
fn files_are_named_from_parts_and_numbered_in_the_order_they_were_taken() {
    let lib = Lib::new();
    let (_, ids) = fixture(&lib);
    let morning = &ids[..3];
    let dest = lib.tmp.path().join("ส่งออก");
    std::fs::create_dir_all(&dest).unwrap();
    let numbered = |order: &str| {
        json!({ "naming": { "separator": "_", "order": order, "parts": [
            { "kind": "date", "format": "be_short" }, { "kind": "text", "text": "ตักบาตร" }, { "kind": "number", "digits": 3, "start": 1 } ] } })
    };
    let sources = |p: &Value| -> Vec<String> {
        arr(&p["sampleNames"]).iter().map(|s| s["source"].as_str().unwrap().to_string()).collect()
    };
    let by_time = plan(&lib, morning, &dest, numbered("taken")).unwrap();
    assert_eq!(sources(&by_time), ["B.JPG", "C.jpg", "A.jpg"], "เลขไล่ตามเวลาที่ถ่าย");
    assert_eq!(by_time["sampleNames"][0]["output"], "700101_ตักบาตร_001.jpg");
    assert_eq!((&by_time["renamedCount"], &by_time["numberFrom"]), (&json!(0), &Value::Null));
    assert_eq!(sources(&plan(&lib, morning, &dest, numbered("name")).unwrap()), ["A.jpg", "B.JPG", "C.jpg"]);

    start(&lib, &by_time);
    assert_eq!(names_in(&dest), ["700101_ตักบาตร_001.jpg", "700101_ตักบาตร_002.jpg", "700101_ตักบาตร_003.jpg"]);

    // ส่งออกซ้ำลงที่เดิม: เลขต่อจากที่มี ไม่ทับและไม่เติม (2)
    let again = plan(&lib, &morning[..1], &dest, numbered("taken")).unwrap();
    assert_eq!(
        (&again["sampleNames"][0]["output"], &again["numberFrom"]),
        (&json!("700101_ตักบาตร_004.jpg"), &json!(4))
    );

    // หลายรูปต้องมีเลขหรือชื่อเดิมในชื่อ
    let same = json!({ "naming": { "parts": [{ "kind": "folder" }] } });
    assert!(plan(&lib, morning, &dest, same.clone()).is_err());
    let single = plan(&lib, &morning[..1], &dest, same).unwrap();
    assert_eq!(single["sampleNames"][0]["output"], format!("{MORNING}.jpg"));
}

#[test]
fn lower_quality_makes_smaller_files_and_never_bigger_ones() {
    let lib = Lib::new();
    let (root, ids) = fixture(&lib);
    let dest = lib.tmp.path().join("ส่งออก");
    std::fs::create_dir_all(&dest).unwrap();
    let morning = &ids[..3];
    let size = |p: &Path| std::fs::metadata(p).unwrap().len();

    // คุณภาพปกติขึ้นไป ขนาดเดิม: คัดลอกไฟล์เดิมทุกไบต์
    for q in [90, 100] {
        let p = plan(&lib, morning, &dest, json!({ "resize": { "mode": "original", "quality": q } })).unwrap();
        assert_eq!((&p["copiedCount"], &p["resizedCount"]), (&json!(3), &json!(0)), "คุณภาพ {q}");
    }
    let low = json!({ "resize": { "mode": "original", "quality": 50 } });
    let p = plan(&lib, morning, &dest, low).unwrap();
    assert_eq!((&p["copiedCount"], &p["resizedCount"]), (&json!(0), &json!(0)));
    assert!(p["estimatedBytes"].as_u64() < p["sourceBytes"].as_u64());
    let report = start(&lib, &p);
    assert_eq!(report["resize"], json!({ "mode": "original", "quality": 50 }), "รายงานจำคุณภาพที่เลือก");
    for name in ["A.jpg", "B.JPG", "C.jpg"] {
        let original = root.join(MORNING).join("กล้อง A").join(name);
        assert!(size(&dest.join(name)) <= size(&original), "{name} ไม่ใหญ่กว่าต้นฉบับ");
    }
    for q in [39, 101] {
        assert!(plan(&lib, morning, &dest, json!({ "resize": { "mode": "original", "quality": q } })).is_err());
    }

    // ย่อขนาดเท่ากัน คุณภาพต่างกัน = ขนาดไฟล์ต่างกัน
    let out = |q: u32| {
        let dir = json!({ "mode": "custom", "name": format!("q{q}") });
        let p = plan(
            &lib,
            &morning[..1],
            &dest,
            json!({ "resize": { "mode": "long_edge", "px": 320, "quality": q }, "folder": dir }),
        );
        start(&lib, &p.unwrap());
        size(&dest.join(format!("q{q}")).join("A.jpg"))
    };
    let (small, normal, best) = (out(60), out(90), out(100));
    assert!(small < normal && normal < best, "{small} {normal} {best}");
}
