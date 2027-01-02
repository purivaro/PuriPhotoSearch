//! ส่งออกเป็นกิจกรรม (DECISIONS ข้อ 104): งานแต่งภาพ → โฟลเดอร์ในโฟลเดอร์ปี → กิจกรรมในคลัง
//! โฟลเดอร์ต้นทางไม่ถูกแตะ ไฟล์ที่ส่งออกไปแล้วไม่ถูกทับ และส่งออกซ้ำได้เฉพาะรูปที่ยังไม่ได้ส่งหรือแต่งเพิ่ม

mod common;

use common::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap_or_else(|| panic!("not an array: {v}"))
}

struct Fx {
    lib: Lib,
    root: PathBuf,
    /// โฟลเดอร์ต้นทางของงานแต่งภาพ
    raw: PathBuf,
    job: String,
}

/// `Photos/2569/691118 งานบุญ` ผูกแล้ว · งานแต่งภาพ `Desktop/700101 ตักบาตร` ห้ารูป: เลือก r1 r2 · ไม่เอา r5
fn fixture(lib: Lib) -> Fx {
    let root = lib.photos().join("Photos");
    write_jpeg(&root.join("2569/691118 งานบุญ/a1.jpg"), 40);
    lib.call("set_event_root", json!({ "path": root, "skipped": [] }));
    lib.run_jobs();
    let raw = lib.photos().join("Desktop/700101 ตักบาตร");
    for (name, seed) in [("r1.jpg", 40), ("r2.jpg", 80), ("r3.jpg", 120), ("r4.jpg", 160), ("r5.jpg", 200)] {
        write_jpeg(&raw.join(name), seed);
    }
    let job = open_job(&lib, &raw);
    let fx = Fx { lib, root, raw, job };
    fx.flag(&["r1.jpg", "r2.jpg"], "pick");
    fx.flag(&["r5.jpg"], "reject");
    fx
}

fn open_job(lib: &Lib, folder: &Path) -> String {
    let preview = lib.preview(folder);
    let result = lib.call(
        "commit_import",
        json!({ "previewId": preview["previewId"], "requestId": new_id(), "mode": "single_event", "kind": "edit",
                "drafts": drafts_of(&preview, "single_event", |_| true), "includeRaw": true }),
    );
    lib.run_jobs();
    result["eventIds"][0].as_str().unwrap().to_string()
}

impl Fx {
    /// รูปของงานแต่งภาพ (สำเนาในกิจกรรมชื่อไฟล์เดียวกันได้)
    fn photo(&self, filename: &str) -> String {
        photo_in(&self.lib, &self.job, filename)
    }
    fn flag(&self, names: &[&str], flag: &str) {
        let ids: Vec<String> = names.iter().map(|n| self.photo(n)).collect();
        self.lib.call("set_photo_flags", json!({ "selection": { "kind": "explicit", "photoIds": ids }, "flag": flag }));
    }
    fn suggest(&self, job: &str) -> Value {
        self.lib.call("suggest_event_export", json!({ "jobId": job }))
    }
    fn args(&self, photos: &str, name: &str) -> Value {
        json!({ "jobId": self.job, "photos": photos, "yearFolder": self.root.join("2570"), "folderName": name })
    }
    fn plan(&self, photos: &str, name: &str) -> Value {
        self.lib.call("preview_event_export", self.args(photos, name))
    }
    fn export(&self, photos: &str, name: &str) -> Value {
        let plan = self.plan(photos, name);
        assert_eq!(plan["canStart"], true, "{plan}");
        let job = self.lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
        self.lib.run_jobs();
        self.lib.call("get_export_report", json!({ "jobId": job["id"] }))
    }
    fn events(&self) -> Vec<(String, String, i64)> {
        let listed = self.lib.call("list_events", json!({}));
        let text = |v: &Value| v.as_str().unwrap_or("-").to_string();
        arr(&listed)
            .iter()
            .map(|e| (text(&e["title"]), text(&e["eventDate"]), e["photoCount"].as_i64().unwrap()))
            .collect()
    }
    fn files(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.root.join(folder))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
    fn job(&self) -> Value {
        self.lib.call("get_event", json!({ "eventId": self.job }))
    }
}

fn photo_in(lib: &Lib, event: &str, filename: &str) -> String {
    let page = lib.query(json!({ "eventIds": [event] }));
    let hit = arr(&page["items"]).iter().find(|i| i["filename"] == filename);
    hit.unwrap_or_else(|| panic!("no photo {filename} in {event}"))["id"].as_str().unwrap().to_string()
}

const NAME: &str = "700101 ตักบาตร";

#[test]
fn a_finished_job_becomes_an_event_in_its_year() {
    let fx = fixture(Lib::new());
    let before = tree_state(&fx.raw);

    let offer = fx.suggest(&fx.job);
    assert!(offer["yearFolder"].as_str().unwrap().ends_with("2570"), "{offer}");
    assert_eq!(offer["folderName"], NAME);
    assert_eq!((&offer["picked"], &offer["notRejected"], &offer["total"]), (&json!(2), &json!(4), &json!(5)));
    assert_eq!(offer["previous"], Value::Null);

    let plan = fx.plan("picked", NAME);
    assert_eq!((&plan["plannedOutputCount"], &plan["canStart"]), (&json!(2), &json!(true)), "{plan}");
    assert_eq!(
        plan["event"],
        json!({ "title": "ตักบาตร", "date": "2027-01-01", "existing": null, "alreadyExported": 0, "changedSince": 0 })
    );
    assert!(!fx.root.join("2570").exists(), "ดูแผนยังไม่สร้างโฟลเดอร์ปี");

    let job = fx.lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    assert_eq!((&job["eventId"], &job["title"]), (&json!(fx.job), &json!("ส่งออกเป็นกิจกรรม “ตักบาตร” 2 รูป")));
    // โฟลเดอร์ที่กำลังทยอยเขียนไม่ถูกนำเข้ากลางคัน
    write_jpeg(&fx.root.join("2570/700101 ตักบาตร/r1.jpg"), 40);
    let synced = fx.lib.call("sync_source_availability", json!({}));
    assert!(arr(&synced["added"]).is_empty(), "{synced}");
    std::fs::remove_file(fx.root.join("2570/700101 ตักบาตร/r1.jpg")).unwrap();
    fx.lib.run_jobs();

    let report = fx.lib.call("get_export_report", json!({ "jobId": job["id"] }));
    assert_eq!((&report["copied"], &report["failed"]), (&json!(2), &json!(0)), "{report}");
    assert_eq!(report["event"]["title"], "ตักบาตร");
    assert_eq!(fx.files("2570/700101 ตักบาตร"), ["r1.jpg", "r2.jpg"]);
    assert!(fx.events().contains(&("ตักบาตร".into(), "2027-01-01".into(), 2)), "{:?}", fx.events());

    let done = fx.job();
    assert!(done["finishedAt"].is_string(), "{done}");
    assert_eq!(done["outputEventId"], report["event"]["id"]);
    assert_eq!(tree_state(&fx.raw), before, "โฟลเดอร์ต้นทางไม่ถูกแตะ");

    // รอบตรวจถัดไป: เป็นกิจกรรมเดิม ไม่เพิ่มซ้ำ ไม่สั่งงานใหม่
    let jobs = fx.lib.count("SELECT COUNT(*) FROM jobs");
    let synced = fx.lib.call("sync_source_availability", json!({}));
    assert!(arr(&synced["added"]).is_empty());
    assert_eq!((fx.events().len(), fx.lib.count("SELECT COUNT(*) FROM jobs")), (2, jobs));
}

#[test]
fn exporting_again_sends_only_what_is_new_or_edited_since() {
    let fx = fixture(Lib::new());
    let first = fx.export("picked", NAME);
    let event = first["event"]["id"].clone();
    let original = std::fs::read(fx.root.join("2570/700101 ตักบาตร/r1.jpg")).unwrap();

    let offer = fx.suggest(&fx.job);
    assert_eq!((&offer["previous"]["id"], &offer["folderName"]), (&event, &json!(NAME)));
    let plan = fx.plan("picked", NAME);
    assert_eq!((&plan["canStart"], &plan["blockedReason"]), (&json!(false), &json!("ส่งออกไปที่โฟลเดอร์นี้ครบแล้ว")));
    assert_eq!(plan["event"]["alreadyExported"], 2);

    // แต่งเพิ่มหนึ่ง เลือกเพิ่มหนึ่ง · ตั้งค่าเดิมกลับมา = ไม่ได้แต่งเพิ่ม
    let edit = |name: &str, exposure: f64| {
        fx.lib.call(
            "save_photo_edit",
            json!({ "photoId": fx.photo(name), "settings": { "adjust": { "exposure": exposure } } }),
        )
    };
    edit("r1.jpg", 0.4);
    edit("r2.jpg", 0.4);
    fx.lib.call("reset_photo_edit", json!({ "photoId": fx.photo("r2.jpg") }));
    fx.flag(&["r3.jpg"], "pick");
    let plan = fx.plan("picked", NAME);
    assert_eq!(plan["event"]["existing"]["id"], event);
    assert_eq!(
        (&plan["event"]["alreadyExported"], &plan["event"]["changedSince"], &plan["plannedOutputCount"]),
        (&json!(1), &json!(1), &json!(2)),
        "{plan}"
    );
    let second = fx.export("picked", NAME);
    assert_eq!(second["event"]["id"], event);
    assert_eq!(fx.files("2570/700101 ตักบาตร"), ["r1 (2).jpg", "r1.jpg", "r2.jpg", "r3.jpg"]);
    assert_eq!(std::fs::read(fx.root.join("2570/700101 ตักบาตร/r1.jpg")).unwrap(), original, "ไฟล์เดิมไม่ถูกทับ");
    assert!(fx.events().contains(&("ตักบาตร".into(), "2027-01-01".into(), 4)));
    assert_eq!(fx.plan("picked", NAME)["event"]["alreadyExported"], 3, "รูปที่แต่งเพิ่มส่งออกรอบสองแล้ว");

    // ลบสำเนาใน Finder แล้วส่งออกใหม่ได้ · กิจกรรมที่นำออกไว้กลับมาเมื่อส่งออกลงไปอีก
    std::fs::remove_file(fx.root.join("2570/700101 ตักบาตร/r2.jpg")).unwrap();
    fx.lib.call("set_event_archived", json!({ "eventId": event, "archived": true }));
    assert_eq!(fx.job()["outputEventId"], Value::Null, "กิจกรรมที่นำออกแล้วไม่ใช่ที่ให้เปิด");
    let third = fx.export("picked", NAME);
    assert_eq!((&third["event"]["id"], &third["copied"]), (&event, &json!(1)));
    assert_eq!(fx.events().iter().filter(|e| e.0 == "ตักบาตร").count(), 1);
}

#[test]
fn the_folder_is_suggested_from_the_job_or_from_the_day_it_was_shot() {
    let fx = fixture(Lib::new());
    let offer = |job: &str| {
        let o = fx.suggest(job);
        let year = o["yearFolder"].as_str().map(|y| y.rsplit(['/', '\\']).next().unwrap().to_string());
        (year, o["folderName"].as_str().unwrap().to_string())
    };
    let job = |folder: &str, seed: u8| {
        let path = fx.lib.photos().join(folder);
        write_jpeg(&path.join("x.jpg"), seed);
        open_job(&fx.lib, &path)
    };
    let rename = |id: &str, title: &str, date: Option<&str>| {
        let version = fx.lib.call("get_event", json!({ "eventId": id }))["recordVersion"].clone();
        let args = json!({ "eventId": id, "title": title, "eventDate": date, "expectedVersion": version });
        fx.lib.call("update_event", args);
    };

    // ผู้ใช้เปลี่ยนชื่องาน: ใช้ชื่อใหม่ วันที่เดิม
    rename(&fx.job, "ตักบาตรปีใหม่", None);
    assert_eq!(offer(&fx.job), (Some("2570".into()), "700101 ตักบาตรปีใหม่".into()));
    // ชื่อที่ตั้งมีวันที่อยู่แล้ว: ไม่เติมซ้ำ และปีตามวันที่ในชื่อ
    rename(&fx.job, "691231 สวดมนต์ข้ามปี", None);
    assert_eq!(offer(&fx.job), (Some("2569".into()), "691231 สวดมนต์ข้ามปี".into()));

    // ชื่อโฟลเดอร์ไม่มีวันที่: ใช้วันที่ของงาน
    let named = job("Desktop/งานอบรม", 60);
    rename(&named, "งานอบรม", Some("2026-11-18"));
    assert_eq!(offer(&named), (Some("2569".into()), "691118 งานอบรม".into()));

    // เปิดจากโฟลเดอร์กล้องในโฟลเดอร์งานของ Photos: ส่งออกไปที่โฟลเดอร์งานนั้น
    let camera = job("Photos/2569/691224 ปฏิบัติธรรม/sony_raw", 90);
    assert_eq!(offer(&camera), (Some("2569".into()), "691224 ปฏิบัติธรรม".into()));

    // เปิดโฟลเดอร์งานใน Photos ทั้งโฟลเดอร์: ส่งออกทับตัวเองไม่ได้ จึงเสนอชื่ออื่น
    let whole = job("Photos/2569/691230 ส่งท้ายปี", 100);
    assert_eq!(offer(&whole), (Some("2569".into()), "691230 ส่งท้ายปี (แต่งแล้ว)".into()));
    let blocked = fx.lib.try_call(
        "preview_event_export",
        json!({ "jobId": whole, "photos": "not_rejected", "yearFolder": fx.root.join("2569"), "folderName": "691230 ส่งท้ายปี" }),
    );
    assert_eq!(blocked.unwrap_err().code, "DESTINATION_INSIDE_SOURCE");

    // ยังไม่ผูกโฟลเดอร์กิจกรรม: เสนอแต่ชื่อ ผู้ใช้เลือกที่เอง แล้วก็ยังได้กิจกรรม
    fx.lib.call("clear_event_root", json!({}));
    assert_eq!(offer(&named), (None, "691118 งานอบรม".into()));
    let missing = fx.lib.try_call("preview_event_export", fx.args("picked", NAME));
    assert_eq!(missing.unwrap_err().code, "SOURCE_UNAVAILABLE", "ไม่สร้างโฟลเดอร์ปีนอกโฟลเดอร์ที่ผูกไว้");
    let elsewhere = fx.lib.photos().join("ที่อื่น");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let plan = fx.lib.call(
        "preview_event_export",
        json!({ "jobId": named, "photos": "not_rejected", "yearFolder": elsewhere, "folderName": "งานอบรม/AI" }),
    );
    assert_eq!(plan["event"]["title"], "งานอบรม AI", "ตัวคั่น path ในชื่อไม่กลายเป็นโฟลเดอร์ย่อย");
    assert_eq!(plan["event"]["date"], "2026-11-18", "ชื่อไม่มีวันที่: ใช้วันที่ของงาน");
    fx.lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    fx.lib.run_jobs();
    assert!(fx.events().contains(&("งานอบรม AI".into(), "2026-11-18".into(), 1)));
}

#[test]
fn plain_copies_stay_out_of_the_event_folder() {
    let fx = fixture(Lib::new());
    write_jpeg(&fx.root.join("2570/700105 อื่น/z.jpg"), 10);
    std::fs::create_dir_all(fx.root.join("2568")).unwrap();
    let plan = |dest: PathBuf| {
        fx.lib.call(
            "preview_export",
            json!({ "selection": { "kind": "explicit", "photoIds": [fx.photo("r1.jpg")] }, "destination": dest }),
        )
    };
    // โฟลเดอร์ปีที่ยังไม่มีกิจกรรมใดก็เป็นของคลังแล้ว: สำเนาที่วางในนั้นจะกลายเป็นกิจกรรมเอง
    let blocked = plan(fx.root.join("2568"));
    assert_eq!(blocked["canStart"], false);
    assert!(blocked["blockedReason"].as_str().unwrap().contains("ส่งออกเป็นกิจกรรม"), "{blocked}");
    assert_eq!(plan(fx.root.join("2570/700105 อื่น"))["canStart"], false);
    std::fs::create_dir_all(fx.root.join("ส่งให้เพื่อน")).unwrap();
    assert_eq!(plan(fx.root.join("ส่งให้เพื่อน"))["canStart"], true);
}

// ───────────────────────── ชื่อคนตามไปกับรูป ─────────────────────────

impl Fx {
    fn faces(&self, photo: &str) -> Vec<Value> {
        arr(&self.lib.call("get_photo_details", json!({ "photoId": photo }))["faces"]).clone()
    }
    fn name(&self, photo: &str, who: &str) -> String {
        let face = self.faces(photo)[0]["id"].clone();
        let args = json!({ "requestId": new_id(), "faceIds": [face], "newPersonName": who });
        self.lib.call("assign_faces", args);
        self.lib.person_id(who)
    }
    /// ชื่อที่ยืนยันแล้วของทุกใบหน้าที่เห็นบนรูป (ไม่มีชื่อ = "-")
    fn names(&self, photo: &str) -> Vec<String> {
        let name = |f: &Value| f["person"]["displayName"].as_str().unwrap_or("-").to_string();
        self.faces(photo).iter().map(name).collect()
    }
    fn photos_of(&self, person: &str) -> i64 {
        self.lib.count(&format!("SELECT COUNT(*) FROM v_confirmed WHERE person_id = '{person}'"))
    }
}

#[test]
fn confirmed_names_follow_the_exported_copies_once() {
    let fx = fixture(Lib::with_ai());
    fx.lib.install_model();
    fx.flag(&["r3.jpg", "r4.jpg"], "pick");
    let a = fx.name(&fx.photo("r1.jpg"), "คุณเอ");
    let b = fx.name(&fx.photo("r2.jpg"), "คุณบี");
    // ภาพตัวแทนที่เลือกไว้ตอนงานนี้ยังเป็นกิจกรรม
    let kind = |kind: &str| fx.lib.call("set_event_kind", json!({ "eventIds": [fx.job], "kind": kind }));
    kind("event");
    fx.lib.call("set_person_cover", json!({ "personId": b, "faceId": fx.faces(&fx.photo("r2.jpg"))[0]["id"] }));
    kind("edit");
    let noise = fx.faces(&fx.photo("r3.jpg"))[0]["id"].clone();
    fx.lib.call("ignore_faces", json!({ "requestId": new_id(), "faceIds": [noise] }));
    assert_eq!((fx.photos_of(&a), fx.photos_of(&b)), (0, 0), "ชื่อในงานแต่งภาพยังไม่นับเป็นรูปของคนนั้น");

    let event = fx.export("picked", NAME)["event"]["id"].as_str().unwrap().to_string();
    let copy = |name: &str| photo_in(&fx.lib, &event, name);
    assert_eq!((fx.names(&copy("r1.jpg")), fx.names(&copy("r2.jpg"))), (vec!["คุณเอ".into()], vec!["คุณบี".into()]));
    assert!(fx.names(&copy("r3.jpg")).is_empty(), "กรอบที่เอาออกไว้ไม่กลับมา");
    assert_eq!(fx.names(&copy("r4.jpg")), ["-"], "ที่ยังไม่มีชื่อ ไม่ได้ชื่อ");
    assert_eq!((fx.photos_of(&a), fx.photos_of(&b)), (1, 1));
    let cover = fx.lib.call("get_person", json!({ "personId": b }))["coverFaceId"].clone();
    assert_eq!(cover, fx.faces(&copy("r2.jpg"))[0]["id"], "ภาพตัวแทนย้ายมาใช้รูปของกิจกรรม");
    let history = fx.lib.call("list_operations", json!({}));
    let entry = arr(&history["items"]).iter().find(|o| o["kind"] == "carry_names").unwrap().clone();
    assert_eq!((&entry["count"], &entry["eventTitle"], &entry["undo"]), (&json!(2), &json!("ตักบาตร"), &json!("none")));

    // ผู้ใช้เอาชื่อออกจากสำเนา แล้วตรวจรูปใหม่: ไม่ถูกใส่กลับ
    let face = fx.faces(&copy("r1.jpg"))[0]["id"].clone();
    fx.lib.call("unassign_faces", json!({ "requestId": new_id(), "faceIds": [face] }));
    fx.lib.call("rescan_event", json!({ "eventId": event }));
    fx.lib.run_jobs();
    assert_eq!(fx.photos_of(&a), 0);
    assert_eq!(fx.faces(&copy("r1.jpg")).len(), 1);
}

#[test]
fn names_land_where_the_face_is_after_cropping_and_turning() {
    let fx = fixture(Lib::with_ai());
    fx.lib.install_model();
    let (r1, r2) = (fx.photo("r1.jpg"), fx.photo("r2.jpg"));
    fx.name(&r1, "คุณเอ");
    fx.name(&r2, "คุณบี");
    // ตัวตรวจจำลองเจอที่เดิมเสมอ (0.3, 0.2, 0.25 × 0.4): หลังตัด ใบหน้าจริงอยู่ที่อื่น จึงได้กรอบของต้นทางตามไป
    let crop = |photo: &str, settings: Value| {
        fx.lib.call("save_photo_edit", json!({ "photoId": photo, "settings": settings }));
    };
    crop(&r1, json!({ "crop": { "x": 0.0, "y": 0.0, "w": 0.6, "h": 0.7 } }));
    // ตัดจนไม่เหลือใบหน้า: ไม่มีที่ให้ชื่อไป
    crop(&r2, json!({ "rotate": 90, "crop": { "x": 0.0, "y": 0.7, "w": 1.0, "h": 0.3 } }));
    let event = fx.export("picked", NAME)["event"]["id"].as_str().unwrap().to_string();

    let faces = fx.faces(&photo_in(&fx.lib, &event, "r1.jpg"));
    let named: Vec<&Value> = faces.iter().filter(|f| f["person"]["displayName"] == "คุณเอ").collect();
    assert_eq!(named.len(), 1, "{faces:?}");
    for (side, want) in [("x", 0.3 / 0.6), ("y", 0.2 / 0.7), ("w", 0.25 / 0.6), ("h", 0.4 / 0.7)] {
        let got = named[0]["bbox"][side].as_f64().unwrap();
        assert!((got - want).abs() < 0.01, "{side}: {got} ควรเป็น {want}");
    }
    assert!(!fx.names(&photo_in(&fx.lib, &event, "r2.jpg")).contains(&"คุณบี".to_string()));

    // แต่งต่อหลังส่งออก: สำเนาเดิมไม่เปลี่ยน สำเนาใหม่ได้ตำแหน่งใหม่
    crop(&r1, json!({}));
    fx.export("picked", NAME);
    let again = fx.faces(&photo_in(&fx.lib, &event, "r1 (2).jpg"));
    assert_eq!(again.len(), 1, "ตัวตรวจเจอที่เดียวกับต้นทาง: กรอบเดียว ไม่ซ้ำ");
    assert_eq!(again[0]["person"]["displayName"], "คุณเอ");
}

#[test]
fn hand_drawn_names_follow_and_a_later_scan_does_not_double_them() {
    let fx = fixture(Lib::with_ai());
    // ยังไม่มีตัวสแกนใบหน้า: กรอบที่วาดเองกว้างกว่าใบหน้าจริง
    fx.lib.call(
        "create_manual_face",
        json!({ "requestId": new_id(), "photoId": fx.photo("r1.jpg"), "newPersonName": "คุณเอ",
                "bbox": { "x": 0.22, "y": 0.1, "w": 0.4, "h": 0.6 } }),
    );
    let event = fx.export("picked", NAME)["event"]["id"].as_str().unwrap().to_string();
    let copy = photo_in(&fx.lib, &event, "r1.jpg");
    assert_eq!(fx.names(&copy), ["คุณเอ"]);

    fx.lib.install_model();
    fx.lib.run_jobs();
    assert_eq!(fx.names(&copy), ["คุณเอ"], "สแกนทีหลังได้กรอบเดิม ไม่เพิ่มกรอบซ้อน");
    let vectors = "SELECT COUNT(*) FROM v_confirmed v JOIN face_embeddings e ON e.face_id = v.face_id";
    assert_eq!(fx.lib.count(vectors), 1, "กรอบที่ตามมาได้เวกเตอร์จากการสแกน");
}

/// macOS และ Windows ถือว่าตัวเล็กใหญ่เป็นชื่อเดียวกัน: ตำแหน่งที่บันทึกต้องเป็นชื่อจริงของโฟลเดอร์ ไม่ใช่ที่พิมพ์
/// ส่งออกแบบธรรมดาไว้ก่อน แล้วย้ายไฟล์เข้าโฟลเดอร์กิจกรรมเองใน Finder — ประวัติส่งออกยังชี้ที่เก่า
#[test]
fn copies_moved_by_hand_are_still_known() {
    let fx = fixture(Lib::with_ai());
    fx.lib.install_model();
    let a = fx.name(&fx.photo("r1.jpg"), "คุณเอ");
    let outside = fx.root.join("วางไว้ก่อน");
    std::fs::create_dir_all(&outside).unwrap();
    let ids = [fx.photo("r1.jpg"), fx.photo("r2.jpg")];
    let args = json!({ "selection": { "kind": "explicit", "photoIds": ids }, "destination": outside });
    let plan = fx.lib.call("preview_export", args);
    fx.lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    fx.lib.run_jobs();

    let folder = fx.root.join("2570").join(NAME);
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["r1.jpg", "r2.jpg"] {
        std::fs::rename(outside.join(name), folder.join(name)).unwrap();
    }
    write_jpeg(&folder.join("r3.jpg"), 33); // ชื่อเดียวกับรูปของงาน แต่ไม่ใช่ไฟล์ที่แอปส่งออก
    let synced = fx.lib.call("sync_source_availability", json!({}));
    fx.lib.run_jobs();
    let event = synced["added"][0]["eventId"].as_str().unwrap().to_string();
    assert_eq!(fx.names(&photo_in(&fx.lib, &event, "r1.jpg")), ["คุณเอ"]);
    assert_eq!(fx.photos_of(&a), 1);

    let plan = fx.plan("not_rejected", NAME);
    assert_eq!((&plan["event"]["alreadyExported"], &plan["event"]["existing"]["id"]), (&json!(2), &json!(event)));
}

#[test]
fn a_folder_typed_in_another_case_is_still_the_same_folder() {
    let fx = fixture(Lib::new());
    fx.export("picked", "700101 Party");
    if !fx.root.join("2570/700101 PARTY").is_dir() {
        return; // ระบบไฟล์แยกตัวเล็กใหญ่ (Linux): เป็นคนละโฟลเดอร์จริง
    }
    let plan = fx.plan("not_rejected", "700101 PARTY");
    assert_eq!(plan["jobFolders"], json!(["700101 Party"]), "{plan}");
    assert_eq!((&plan["event"]["existing"]["title"], &plan["event"]["alreadyExported"]), (&json!("Party"), &json!(2)));
}
