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

/// ความละเอียดกับขนาดไฟล์ไม่เกิน ตั้งพร้อมกันได้: คงความละเอียดไว้ ปรับคุณภาพให้พอดี ไม่พอจึงลดความละเอียด (DECISIONS ข้อ 105)
#[test]
fn resolution_and_file_size_work_together() {
    let lib = Lib::new();
    let root = lib.photos().join("งานรูปใหญ่");
    std::fs::create_dir_all(&root).unwrap();
    // ลายละเอียดแบบรูปถ่าย: ไล่สีกว้าง ๆ ผสมนอยส์ที่เปลี่ยนทุก 3 พิกเซล
    let noise =
        |x: u32, y: u32| ((x / 3).wrapping_mul(7919) ^ (y / 3).wrapping_mul(104_729)).wrapping_mul(2_654_435_761) >> 27;
    let picture = |w: u32, h: u32| {
        image::RgbImage::from_fn(w, h, |x, y| {
            let n = noise(x, y) as u8;
            image::Rgb([(x * 200 / w) as u8 + n, (y * 200 / h) as u8 + n, 90 + n])
        })
    };
    let save = |name: &str, w: u32, h: u32, quality: u8| {
        let mut out = std::fs::File::create(root.join(name)).unwrap();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&picture(w, h)).unwrap();
    };
    save("big.jpg", 2100, 1400, 97);
    save("small.jpg", 1100, 740, 30);
    lib.import(&root, "single_event", |_| true);
    let dest = lib.tmp.path().join("export");
    std::fs::create_dir_all(&dest).unwrap();
    let ids = [lib.photo_id("big.jpg"), lib.photo_id("small.jpg")];

    let export = |name: &str, resize: Value| {
        let options = json!({ "resize": resize, "folder": { "mode": "custom", "name": name } });
        let p = plan(&lib, &ids, &dest, options).unwrap();
        let report = start(&lib, &p);
        let path = dest.join(name).join("big.jpg");
        let (w, h) = image::image_dimensions(&path).unwrap();
        (p, report, w.max(h), std::fs::metadata(&path).unwrap().len())
    };
    let (_, _, edge, plain) = export("1400 อย่างเดียว", json!({ "mode": "long_edge", "px": 1400 }));
    assert_eq!(edge, 1400);

    // งบเล็กกว่าที่คุณภาพปกติใช้: ความละเอียดเท่าเดิม ไฟล์ไม่เกิน และใช้งบคุ้ม
    let limit = plain * 7 / 10;
    let (p, report, edge, size) = export("คู่กัน", json!({ "mode": "long_edge", "px": 1400, "maxBytes": limit }));
    assert_eq!(edge, 1400, "ปรับคุณภาพ ไม่ลดความละเอียด");
    assert!(size <= limit && size * 10 > limit * 8, "{size} จากงบ {limit}");
    assert_eq!(report["resize"], json!({ "mode": "long_edge", "px": 1400, "maxBytes": limit }));
    assert!(p["estimatedBytes"].as_u64().unwrap() <= limit + p["sourceBytes"].as_u64().unwrap());
    let small = std::fs::read(dest.join("คู่กัน/small.jpg")).unwrap();
    assert_eq!(small, std::fs::read(root.join("small.jpg")).unwrap(), "เล็กพอทั้งสองอย่าง: คัดลอกไฟล์เดิม");

    // งบเหลือเฟือ: ได้ความละเอียดที่ขอ คุณภาพสูงกว่าปกติ
    let (_, _, edge, size) = export("งบเยอะ", json!({ "mode": "long_edge", "px": 1400, "maxBytes": 50_000_000 }));
    assert!(edge == 1400 && size > plain, "{edge} {size} {plain}");
    // งบน้อยมาก: ยอมลดความละเอียด แต่ไม่เกินขนาดไฟล์
    let limit = plain / 5;
    let (_, _, edge, size) = export("งบน้อย", json!({ "mode": "long_edge", "px": 1400, "maxBytes": limit }));
    assert!(edge < 1400 && size <= limit && size * 10 > limit * 7, "{edge} {size} จากงบ {limit}");

    // รูปที่แต่งแล้วถูกบันทึกใหม่เสมอ: ขนาดที่จำกัดใช้กับไฟล์ที่ได้ แม้ต้นฉบับจะเล็กกว่านั้นอยู่แล้ว
    let source = std::fs::metadata(root.join("small.jpg")).unwrap().len();
    lib.call("save_photo_edit", json!({ "photoId": ids[1], "settings": { "adjust": { "exposure": 0.1 } } }));
    let limit = source + 1_000;
    export("แต่งแล้ว", json!({ "mode": "original", "maxBytes": limit }));
    let edited = std::fs::metadata(dest.join("แต่งแล้ว/small.jpg")).unwrap().len();
    assert!(edited <= limit && edited > limit / 2, "{edited} (ต้นฉบับ {source})");
    export("แต่งแล้วไม่จำกัด", json!({ "mode": "original" }));
    let free = std::fs::metadata(dest.join("แต่งแล้วไม่จำกัด/small.jpg")).unwrap().len();
    assert!(free > limit, "ไม่จำกัดแล้วใหญ่กว่า: {free}");

    let bad = |resize: Value| plan(&lib, &ids, &dest, json!({ "resize": resize })).is_err();
    assert!(bad(json!({ "mode": "long_edge", "px": 1400, "maxBytes": 1000 })));
    assert!(bad(json!({ "mode": "long_edge", "px": 20, "maxBytes": 500_000 })));
}
