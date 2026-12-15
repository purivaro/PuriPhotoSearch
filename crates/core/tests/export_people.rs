//! ส่งออกแยกโฟลเดอร์ตามบุคคล (DECISIONS ข้อ 65): โฟลเดอร์ละคน ตั้งชื่อตามชื่อบุคคล ใส่ทุกรูปของคนนั้น —
//! ทั้งคลัง หรือเฉพาะกิจกรรมเดียว (ครอบด้วยโฟลเดอร์ชื่อกิจกรรม) · จำนวนรูปตรงกับตัวเลขบนการ์ด · ไม่เขียนทับของที่มีอยู่ · ต้นฉบับไม่ถูกแตะ

mod common;

use common::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap_or_else(|| panic!("not an array: {v}"))
}

struct Fixture {
    root: PathBuf,
    morning: Value,
    kan: String,
    dao: String,
    kan2: String,
    nobody: String,
}

const DAO_NAME: &str = "ดร.ดาว/ทีม \"ก\"";
/// ชื่อโฟลเดอร์ของ `DAO_NAME`: ตัวคั่น path และเครื่องหมายคำพูดกลายเป็นช่องว่าง จุดกลางชื่อยังอยู่
const DAO_FOLDER: &str = "ดร.ดาว ทีม ก";

/// สองกิจกรรม มีไฟล์ชื่อซ้ำกันข้ามงาน (IMG_0001.jpg) · คุณกานต์ 4 รูป · ดร.ดาว 2 รูป (หนึ่งรูปร่วมกับคุณกานต์) ·
/// คนชื่อ "คุณกานต์" อีกคนหนึ่ง 1 รูป · คนที่ยังไม่มีรูป
fn fixture(lib: &Lib) -> Fixture {
    let root = lib.photos().join("งานรวม");
    for (i, name) in ["m_a.jpg", "m_both.jpg", "IMG_0001.jpg", "m_nobody.jpg"].iter().enumerate() {
        write_jpeg(&root.join("2026-11-18 งานเช้า").join(name), i as u8 + 1);
    }
    for (i, name) in ["IMG_0001.jpg", "n_dao.jpg", "n_kan2.jpg"].iter().enumerate() {
        write_jpeg(&root.join("2026-11-19 งานบ่าย").join(name), i as u8 + 11);
    }
    lib.import(&root, "child_events", |_| true);
    let events = lib.call("list_events", json!({}));
    let event = |part: &str| arr(&events).iter().find(|e| e["title"].as_str().unwrap().contains(part)).unwrap().clone();
    let (morning, afternoon) = (event("งานเช้า"), event("งานบ่าย"));
    let photo = |event: &Value, filename: &str| {
        let page = lib.query(json!({ "eventIds": [event["id"]] }));
        arr(&page["items"]).iter().find(|i| i["filename"] == filename).unwrap()["id"].as_str().unwrap().to_string()
    };
    let label = |photo_id: String, x: f64, person: (&str, &str)| {
        let mut args =
            json!({ "requestId": new_id(), "photoId": photo_id, "bbox": { "x": x, "y": 0.1, "w": 0.2, "h": 0.3 } });
        match person {
            ("id", id) => args["personId"] = json!(id),
            (_, name) => args["newPersonName"] = json!(name),
        }
        lib.call("create_manual_face", args)
    };
    let created = |v: Value| v["createdPerson"]["id"].as_str().unwrap().to_string();
    let save = |name: &str| {
        lib.call("save_person", json!({ "requestId": new_id(), "displayName": name, "groupIds": [] }))["id"]
            .as_str()
            .unwrap()
            .to_string()
    };

    let kan = created(label(photo(&morning, "m_a.jpg"), 0.05, ("name", "คุณกานต์")));
    label(photo(&morning, "m_a.jpg"), 0.6, ("id", &kan)); // คนเดียวกันสองหน้าในรูปเดียว: ยังนับเป็นรูปเดียว
    label(photo(&morning, "m_both.jpg"), 0.05, ("id", &kan));
    label(photo(&morning, "IMG_0001.jpg"), 0.05, ("id", &kan));
    label(photo(&afternoon, "IMG_0001.jpg"), 0.05, ("id", &kan));
    let dao = created(label(photo(&morning, "m_both.jpg"), 0.6, ("name", DAO_NAME)));
    label(photo(&afternoon, "n_dao.jpg"), 0.05, ("id", &dao));
    let kan2 = save("คุณกานต์");
    label(photo(&afternoon, "n_kan2.jpg"), 0.05, ("id", &kan2));
    let nobody = save("คนที่ยังไม่มีรูป");
    Fixture { root, morning, kan, dao, kan2, nobody }
}

/// ชื่อทุกอย่างใน `dir` เรียงตามตัวอักษร (โฟลเดอร์ไม่มี = ว่าง)
fn names_in(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = match std::fs::read_dir(dir) {
        Ok(entries) => entries.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect(),
        Err(_) => vec![],
    };
    out.sort();
    out
}

fn start(lib: &Lib, plan: &Value) -> Value {
    assert_eq!(plan["canStart"], true, "{plan}");
    let job = lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    lib.call("get_export_report", json!({ "jobId": job["id"] }))
}

fn folders(plan: &Value) -> Vec<(String, String, i64, i64)> {
    arr(&plan["folders"])
        .iter()
        .map(|f| {
            (
                f["personId"].as_str().unwrap().to_string(),
                f["path"].as_str().unwrap().to_string(),
                f["inputCount"].as_i64().unwrap(),
                f["plannedCount"].as_i64().unwrap(),
            )
        })
        .collect()
}

#[test]
fn people_export_makes_one_folder_per_person_with_every_photo_of_theirs() {
    let lib = Lib::new();
    let f = fixture(&lib);
    let dest = lib.tmp.path().join("ส่งออก");
    // ของที่มีอยู่แล้วในปลายทาง: โฟลเดอร์ของคุณกานต์ที่มีไฟล์ m_a.jpg และ "ไฟล์" ที่ชื่อเหมือนโฟลเดอร์ของ ดร.ดาว
    std::fs::create_dir_all(dest.join("คุณกานต์")).unwrap();
    std::fs::write(dest.join("คุณกานต์/m_a.jpg"), b"existing copy that must survive").unwrap();
    std::fs::write(dest.join(DAO_FOLDER), b"a file, not a folder").unwrap();
    let before = tree_state(&f.root);

    let plan = lib.call(
        "preview_person_export",
        // คุณกานต์ถูกส่งมาซ้ำ: ได้โฟลเดอร์เดียว
        json!({ "personIds": [f.kan, f.dao, f.kan2, f.nobody, f.kan], "destination": dest }),
    );
    assert_eq!(
        folders(&plan),
        [
            (f.kan.clone(), "คุณกานต์".to_string(), 4, 4),
            // ชื่อนี้มีไฟล์ใช้อยู่ จึงได้เลขท้าย — ไม่พยายามสร้างโฟลเดอร์ทับไฟล์
            (f.dao.clone(), format!("{DAO_FOLDER} (2)"), 2, 2),
            // คนชื่อเดียวกันอีกคน: โฟลเดอร์ของตัวเอง ไม่ถูกรวมกับคนแรก
            (f.kan2.clone(), "คุณกานต์ (2)".to_string(), 1, 1),
        ]
    );
    assert_eq!(plan["emptyPeople"], 1, "คนที่ไม่มีรูปไม่ได้โฟลเดอร์");
    assert_eq!((plan["inputCount"].as_i64(), plan["plannedOutputCount"].as_i64()), (Some(7), Some(7)));
    assert_eq!(plan["photoCount"], 6, "รูปที่มีทั้งคุณกานต์และ ดร.ดาว นับครั้งเดียว แต่มีสำเนาสองโฟลเดอร์");
    assert_eq!(plan["renamedCount"], 2, "IMG_0001 สองงานชนกัน + m_a.jpg ชนกับไฟล์ที่มีอยู่");
    assert!(arr(&plan["sampleNames"]).iter().all(|s| s["output"].as_str().unwrap().contains('/')), "{plan}");

    // จำนวนรูปของแต่ละโฟลเดอร์ = ตัวเลขบนการ์ดบุคคล
    let cards = lib.call("list_people", json!({}));
    for (person, _, input, _) in folders(&plan) {
        let card = arr(&cards).iter().find(|p| p["id"] == person.as_str()).unwrap();
        assert_eq!(
            card["confirmedPhotoCount"].as_i64().unwrap() + card["aiPhotoCount"].as_i64().unwrap(),
            input,
            "{card}"
        );
    }

    let report = start(&lib, &plan);
    assert_eq!(
        (report["copied"].as_i64(), report["failed"].as_i64(), report["unavailable"].as_i64()),
        (Some(7), Some(0), Some(0))
    );
    assert_eq!(report["folderCount"], 3);
    assert_eq!(arr(&report["items"]).iter().filter(|i| i["folder"] == "คุณกานต์").count(), 4);

    assert_eq!(
        names_in(&dest),
        ["คุณกานต์", "คุณกานต์ (2)", DAO_FOLDER, &format!("{DAO_FOLDER} (2)")],
        "ไม่มีโฟลเดอร์ของคนที่ไม่มีรูป และไม่เหลือไฟล์ชั่วคราว"
    );
    assert_eq!(std::fs::read(dest.join(DAO_FOLDER)).unwrap(), b"a file, not a folder");
    assert_eq!(
        names_in(&dest.join("คุณกานต์")),
        ["IMG_0001 (2).jpg", "IMG_0001.jpg", "m_a (2).jpg", "m_a.jpg", "m_both.jpg"]
    );
    assert_eq!(
        std::fs::read(dest.join("คุณกานต์/m_a.jpg")).unwrap(),
        b"existing copy that must survive",
        "ไม่เขียนทับไฟล์เดิม"
    );
    let source = |rel: &str| std::fs::read(f.root.join(rel)).unwrap();
    assert_eq!(
        std::fs::read(dest.join("คุณกานต์/m_a (2).jpg")).unwrap(),
        source("2026-11-18 งานเช้า/m_a.jpg"),
        "สำเนา byte ตรงต้นฉบับ"
    );
    let mut both_events = [
        std::fs::read(dest.join("คุณกานต์/IMG_0001.jpg")).unwrap(),
        std::fs::read(dest.join("คุณกานต์/IMG_0001 (2).jpg")).unwrap(),
    ];
    both_events.sort();
    let mut wanted = [source("2026-11-18 งานเช้า/IMG_0001.jpg"), source("2026-11-19 งานบ่าย/IMG_0001.jpg")];
    wanted.sort();
    assert_eq!(both_events, wanted, "ไฟล์ชื่อซ้ำจากสองงานอยู่ครบทั้งสองรูป");
    assert_eq!(names_in(&dest.join(format!("{DAO_FOLDER} (2)"))), ["m_both.jpg", "n_dao.jpg"]);
    assert_eq!(
        std::fs::read(dest.join(format!("{DAO_FOLDER} (2)/m_both.jpg"))).unwrap(),
        std::fs::read(dest.join("คุณกานต์/m_both.jpg")).unwrap(),
        "รูปที่มีสองคนมีสำเนาในโฟลเดอร์ของทั้งสองคน"
    );
    assert_eq!(names_in(&dest.join("คุณกานต์ (2)")), ["n_kan2.jpg"]);
    assert_eq!(tree_state(&f.root), before, "ต้นฉบับไม่ถูกแก้ ย้าย หรือเปลี่ยนเวลา");

    // ส่งออกแบบเดิม (ไม่แยกโฟลเดอร์) ยังเหมือนเดิม: ไม่มีโฟลเดอร์ย่อยในแผนและรายงาน
    let flat = lib.tmp.path().join("ส่งออกรวม");
    std::fs::create_dir_all(&flat).unwrap();
    let ids: Vec<Value> = arr(&lib.query(json!({ "text": "m_" }))["items"]).iter().map(|i| i["id"].clone()).collect();
    let plan = lib
        .call("preview_export", json!({ "selection": { "kind": "explicit", "photoIds": ids }, "destination": flat }));
    assert_eq!(
        (arr(&plan["folders"]).len(), plan["emptyPeople"].as_i64(), plan["photoCount"].as_i64()),
        (0, Some(0), Some(3))
    );
    let report = start(&lib, &plan);
    assert_eq!(report["folderCount"], 0);
    assert!(arr(&report["items"]).iter().all(|i| i["folder"].is_null()));
    assert_eq!(names_in(&flat), ["m_a.jpg", "m_both.jpg", "m_nobody.jpg"]);
}

#[test]
fn people_export_of_one_event_takes_only_that_events_photos_and_skips_missing_files() {
    let lib = Lib::new();
    let f = fixture(&lib);
    let dest = lib.tmp.path().join("ส่งออกงานเช้า");
    std::fs::create_dir_all(&dest).unwrap();
    let title = f.morning["title"].as_str().unwrap().to_string();

    // ต้นฉบับของรูปที่มีสองคนหายไปก่อนส่งออก: ดร.ดาว ไม่เหลือรูปที่ส่งออกได้ในงานนี้
    let gone = f.root.join("2026-11-18 งานเช้า/m_both.jpg");
    let parked = lib.tmp.path().join("parked.jpg");
    std::fs::rename(&gone, &parked).unwrap();

    let plan = lib.call(
        "preview_person_export",
        json!({ "personIds": [f.kan, f.dao, f.kan2], "eventId": f.morning["id"], "destination": dest }),
    );
    assert_eq!(
        folders(&plan),
        [(f.kan.clone(), format!("{title}/คุณกานต์"), 3, 2), (f.dao.clone(), format!("{title}/{DAO_FOLDER}"), 1, 0)],
        "เฉพาะรูปในงานนี้ ครอบด้วยโฟลเดอร์ชื่อกิจกรรม"
    );
    assert_eq!(plan["emptyPeople"], 1, "คุณกานต์อีกคนไม่มีรูปในงานนี้");
    assert_eq!((plan["plannedOutputCount"].as_i64(), plan["unavailableInputs"].as_i64()), (Some(2), Some(2)));

    // จำนวนรูปของแต่ละคน = ตัวเลขในแท็บ "บุคคลที่พบ" ของงาน
    let event = lib.call("get_event", json!({ "eventId": f.morning["id"] }));
    for (person, _, input, _) in folders(&plan) {
        let row = arr(&event["people"]).iter().find(|p| p["person"]["id"] == person.as_str()).unwrap();
        assert_eq!(row["photoCount"].as_i64().unwrap(), input);
    }

    let report = start(&lib, &plan);
    assert_eq!((report["copied"].as_i64(), report["unavailable"].as_i64()), (Some(2), Some(2)));
    let missing: Vec<&str> = arr(&report["items"])
        .iter()
        .filter(|i| i["status"] == "unavailable")
        .map(|i| i["folder"].as_str().unwrap())
        .collect();
    assert_eq!(
        missing,
        [format!("{title}/คุณกานต์"), format!("{title}/{DAO_FOLDER}")],
        "รายงานบอกว่ารูปที่ขาดเป็นของโฟลเดอร์ไหน"
    );
    assert_eq!(names_in(&dest), std::slice::from_ref(&title));
    assert_eq!(names_in(&dest.join(&title)), ["คุณกานต์"], "คนที่ไม่มีรูปส่งออกได้ไม่ได้โฟลเดอร์ว่าง");
    assert_eq!(names_in(&dest.join(&title).join("คุณกานต์")), ["IMG_0001.jpg", "m_a.jpg"]);
    std::fs::rename(&parked, &gone).unwrap();

    // ส่งออกคนเดียวซ้ำที่เดิม: ใช้โฟลเดอร์เดิม ไฟล์ที่มีอยู่ไม่ถูกทับ
    let plan = lib.call(
        "preview_person_export",
        json!({ "personIds": [f.kan], "eventId": f.morning["id"], "destination": dest }),
    );
    assert_eq!(folders(&plan), [(f.kan.clone(), format!("{title}/คุณกานต์"), 3, 3)]);
    assert_eq!(plan["renamedCount"], 2);
    start(&lib, &plan);
    assert_eq!(
        names_in(&dest.join(&title).join("คุณกานต์")),
        ["IMG_0001 (2).jpg", "IMG_0001.jpg", "m_a (2).jpg", "m_a.jpg", "m_both.jpg"]
    );
}

#[test]
fn people_export_refuses_what_it_cannot_do() {
    let lib = Lib::new();
    let f = fixture(&lib);
    let dest = lib.tmp.path().join("ส่งออก");
    std::fs::create_dir_all(&dest).unwrap();
    let preview = |args: Value| lib.try_call("preview_person_export", args);

    let none = preview(json!({ "personIds": [f.nobody], "destination": dest })).unwrap_err();
    assert_eq!(none.code, "INVALID_INPUT");
    assert!(none.message.contains("ยังไม่มีรูป"), "{}", none.message);
    let not_here =
        preview(json!({ "personIds": [f.kan2], "eventId": f.morning["id"], "destination": dest })).unwrap_err();
    assert!(not_here.message.contains("กิจกรรมนี้"), "{}", not_here.message);
    assert_eq!(preview(json!({ "personIds": [new_id()], "destination": dest })).unwrap_err().code, "NOT_FOUND");
    assert_eq!(
        preview(json!({ "personIds": [f.kan], "eventId": new_id(), "destination": dest })).unwrap_err().code,
        "NOT_FOUND"
    );
    assert!(names_in(&dest).is_empty(), "ตรวจแผนไม่สร้างอะไรในปลายทาง");

    // ปลายทางอยู่ในโฟลเดอร์ที่คลังติดตาม: ไม่ให้เริ่ม
    let inside = preview(json!({ "personIds": [f.kan], "destination": f.root.join("2026-11-18 งานเช้า") })).unwrap();
    assert_eq!(inside["canStart"], false);
}
