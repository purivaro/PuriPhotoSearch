//! โฟลเดอร์กิจกรรม (DECISIONS ข้อ 103): ผูก `Photos` ครั้งเดียว โฟลเดอร์งานใต้โฟลเดอร์ปีเข้าคลังเอง
//! เปลี่ยนชื่อโฟลเดอร์แล้วกิจกรรมเดิมตามไป และสิ่งที่ผู้ใช้ตัดสินไว้ (นำออก ไม่เลือก ชื่อคน ชื่อกิจกรรม) ไม่ถูกทับ

mod common;

use common::*;
use serde_json::{json, Value};
use std::path::PathBuf;

fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap_or_else(|| panic!("not an array: {v}"))
}

struct Root {
    lib: Lib,
    root: PathBuf,
}

/// 2569: สองงาน · 2570: หนึ่งงาน (มี RAW ในโฟลเดอร์ย่อย) โฟลเดอร์ RAW ล้วน และไฟล์วางลอย · โฟลเดอร์ที่ไม่ใช่ปี
fn fixture() -> Root {
    let lib = Lib::with_ai();
    let root = lib.photos().join("Photos");
    for (at, seed) in [
        ("2569/691118 งานบุญ/a1.jpg", 40),
        ("2569/691118 งานบุญ/a2.jpg", 40),
        ("2569/691224 ปฏิบัติธรรม/b1.jpg", 80),
        ("2570/700101 ตักบาตร/c1.jpg", 120),
        ("2570/700101 ตักบาตร/c2.jpg", 120),
        ("2570/วางลอย.jpg", 0),
        ("รวมรูปเก่า/งานเก่า/d1.jpg", 200),
    ] {
        write_jpeg(&root.join(at), seed);
    }
    for at in ["2570/700101 ตักบาตร/raw/c1.ARW", "2570/700102 ไฟล์ดิบ/r1.ARW", "2570/700103 จากไอโฟน/IMG_1.HEIC"]
    {
        let path = root.join(at);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"not a real photo").unwrap();
    }
    Root { lib, root }
}

impl Root {
    fn bind(&self, skipped: &[&str]) -> Value {
        let result = self.lib.call("set_event_root", json!({ "path": self.root, "skipped": skipped }));
        self.lib.run_jobs();
        result
    }
    fn sync(&self) -> Value {
        let result = self.lib.call("sync_source_availability", json!({}));
        self.lib.run_jobs();
        result
    }
    fn added(result: &Value) -> Vec<String> {
        arr(&result["added"]).iter().map(|e| e["title"].as_str().unwrap().to_string()).collect()
    }
    /// (ชื่อ, วันที่, จำนวนรูป) เรียงตามชื่อ
    fn events(&self) -> Vec<(String, String, i64)> {
        let mut out: Vec<_> = arr(&self.lib.call("list_events", json!({})))
            .iter()
            .map(|e| {
                (
                    e["title"].as_str().unwrap().to_string(),
                    e["eventDate"].as_str().unwrap_or("-").to_string(),
                    e["photoCount"].as_i64().unwrap(),
                )
            })
            .collect();
        out.sort();
        out
    }
    fn event_id(&self, title: &str) -> String {
        let events = self.lib.call("list_events", json!({}));
        arr(&events).iter().find(|e| e["title"] == title).unwrap_or_else(|| panic!("no event {title}"))["id"]
            .as_str()
            .unwrap()
            .to_string()
    }
    fn jobs(&self) -> i64 {
        self.lib.count("SELECT COUNT(*) FROM jobs")
    }
}

fn event(title: &str, date: &str, photos: i64) -> (String, String, i64) {
    (title.into(), date.into(), photos)
}

#[test]
fn binding_once_brings_every_year_in_and_keeps_out_what_was_unticked() {
    let r = fixture();
    let before = tree_state(&r.root);
    assert_eq!(r.lib.call("get_event_root", json!({})), Value::Null);

    // เลือกโฟลเดอร์ปีมา = ผูกโฟลเดอร์ที่เก็บปีทั้งหมด
    let preview = r.lib.call("preview_event_root", json!({ "path": r.root.join("2570") }));
    assert!(preview["path"].as_str().unwrap().ends_with("Photos"), "{preview}");
    let rows: Vec<(String, String, [i64; 3])> = arr(&preview["years"])
        .iter()
        .flat_map(|y| arr(&y["folders"]))
        .map(|f| {
            (
                f["key"].as_str().unwrap().into(),
                f["state"].as_str().unwrap().into(),
                ["photos", "raws", "unsupported"].map(|k| f[k].as_i64().unwrap()),
            )
        })
        .collect();
    let row = |key: &str, state: &str, counts| (key.to_string(), state.to_string(), counts);
    assert_eq!(
        rows,
        vec![
            row("2569/691118 งานบุญ", "new", [2, 0, 0]),
            row("2569/691224 ปฏิบัติธรรม", "new", [1, 0, 0]),
            row("2570/700101 ตักบาตร", "new", [2, 1, 0]),
            row("2570/700102 ไฟล์ดิบ", "no_photos", [0, 1, 0]),
            row("2570/700103 จากไอโฟน", "no_photos", [0, 0, 1]),
        ]
    );
    assert!(r.events().is_empty(), "ดูก่อนผูกไม่เพิ่มอะไร");

    let added = r.bind(&["2569/691224 ปฏิบัติธรรม"]);
    assert_eq!(Root::added(&added), ["งานบุญ", "ตักบาตร"]);
    assert_eq!(r.events(), vec![event("งานบุญ", "2026-11-18", 2), event("ตักบาตร", "2027-01-01", 2)]);
    let now = r.lib.call("preview_event_root", json!({ "path": r.root }));
    let states: Vec<(&str, bool)> = arr(&now["years"])
        .iter()
        .flat_map(|y| arr(&y["folders"]))
        .map(|f| (f["state"].as_str().unwrap(), f["skipped"].as_bool().unwrap()))
        .collect();
    assert_eq!(
        states,
        [("in_library", false), ("new", true), ("in_library", false), ("no_photos", false), ("no_photos", false)]
    );

    let bound = r.lib.call("get_event_root", json!({}));
    assert_eq!(bound, json!({ "path": preview["path"], "available": true }));

    // รอบถัดไปที่ไม่มีอะไรเปลี่ยน: ไม่เพิ่ม ไม่สั่งงาน
    let jobs = r.jobs();
    assert!(Root::added(&r.sync()).is_empty());
    assert_eq!(r.jobs(), jobs);

    // ปีใหม่ และงานใหม่ในปีเดิม เข้าเอง
    write_jpeg(&r.root.join("2571/710101 ปีใหม่/e1.jpg"), 160);
    write_jpeg(&r.root.join("2570/700115 งานใหม่/e2.jpg"), 160);
    assert_eq!(Root::added(&r.sync()), ["งานใหม่", "ปีใหม่"]);
    assert!(r.events().contains(&event("ปีใหม่", "2028-01-01", 1)));

    // เลือกเพิ่มทีหลัง
    assert_eq!(Root::added(&r.bind(&[])), ["ปฏิบัติธรรม"]);

    // เลิกผูก: กิจกรรมอยู่ครบ โฟลเดอร์ใหม่ไม่เข้าเองแล้ว
    r.lib.call("clear_event_root", json!({}));
    write_jpeg(&r.root.join("2571/710202 หลังเลิกผูก/f1.jpg"), 160);
    assert!(Root::added(&r.sync()).is_empty());
    assert_eq!(r.events().len(), 5);

    let after = tree_state(&r.root);
    for (path, state) in &before {
        assert_eq!(after.get(path), Some(state), "ไฟล์ของผู้ใช้เปลี่ยน: {path:?}");
    }
}

#[test]
fn new_changed_and_renamed_files_are_picked_up() {
    let r = fixture();
    r.bind(&[]);
    let folder = r.root.join("2570/700101 ตักบาตร");

    write_jpeg(&folder.join("c3.jpg"), 120);
    r.sync();
    assert!(r.events().contains(&event("ตักบาตร", "2027-01-01", 3)));

    std::fs::rename(folder.join("c3.jpg"), folder.join("c9.jpg")).unwrap();
    r.sync();
    let id = r.event_id("ตักบาตร");
    assert!(r.lib.filenames(json!({ "eventIds": [id] })).contains(&"c9.jpg".to_string()));

    let jobs = r.jobs();
    r.sync();
    assert_eq!(r.jobs(), jobs, "ไม่มีอะไรเปลี่ยนแล้ว");

    // ยกเลิกงานตรวจที่แอปสั่งเอง: ไม่สั่งซ้ำจนกว่าไฟล์จะเปลี่ยนอีก
    write_jpeg(&folder.join("c4.jpg"), 120);
    r.lib.call("sync_source_availability", json!({}));
    let list = r.lib.call("list_jobs", json!({ "activeOnly": true }));
    let job = arr(&list)[0]["id"].clone();
    r.lib.call("cancel_job", json!({ "jobId": job }));
    let jobs = r.jobs();
    r.sync();
    assert_eq!(r.jobs(), jobs);
}

#[test]
fn a_renamed_folder_keeps_its_event_names_and_edits() {
    let r = fixture();
    r.bind(&[]);
    r.lib.install_model();
    let id = r.event_id("ตักบาตร");
    let photo = r.lib.photo_id("c1.jpg");
    let face = arr(&r.lib.call("get_photo_details", json!({ "photoId": photo }))["faces"])[0]["id"].clone();
    r.lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [face], "newPersonName": "คุณกานต์" }));
    let confirmed = || r.lib.count("SELECT COUNT(*) FROM v_confirmed");
    assert_eq!(confirmed(), 1);

    std::fs::rename(r.root.join("2570/700101 ตักบาตร"), r.root.join("2570/700103 ตักบาตรปีใหม่")).unwrap();
    let result = r.sync();
    assert!(Root::added(&result).is_empty() && arr(&result["removed"]).is_empty(), "{result}");
    assert_eq!(r.event_id("ตักบาตรปีใหม่"), id);
    assert!(r.events().contains(&event("ตักบาตรปีใหม่", "2027-01-03", 2)));
    assert_eq!((r.lib.photo_id("c1.jpg"), confirmed()), (photo, 1));
    let jobs = r.jobs();
    r.sync();
    assert_eq!(r.jobs(), jobs, "ไม่มีอะไรเปลี่ยนแล้ว");

    // ชื่อที่ผู้ใช้ตั้งเองคงไว้ · ย้ายข้ามปีก็ตามไป
    let version = r.lib.call("get_event", json!({ "eventId": id }))["recordVersion"].clone();
    r.lib.call(
        "update_event",
        json!({ "eventId": id, "title": "ตักบาตรรับอรุณ", "eventDate": "2027-01-01", "expectedVersion": version }),
    );
    std::fs::create_dir_all(r.root.join("2571")).unwrap();
    std::fs::rename(r.root.join("2570/700103 ตักบาตรปีใหม่"), r.root.join("2571/710101 ย้ายมา")).unwrap();
    r.sync();
    assert_eq!(r.event_id("ตักบาตรรับอรุณ"), id);
    assert!(r.events().contains(&event("ตักบาตรรับอรุณ", "2027-01-01", 2)));
}

#[test]
fn what_the_user_removed_stays_removed() {
    let r = fixture();
    r.bind(&[]);
    let id = r.event_id("งานบุญ");
    r.lib.call("set_event_archived", json!({ "eventId": id, "archived": true }));
    assert!(Root::added(&r.sync()).is_empty());
    let now = r.lib.call("preview_event_root", json!({ "path": r.root }));
    assert_eq!(now["years"][0]["folders"][0]["state"], "removed");

    // เปลี่ยนชื่อโฟลเดอร์ก็ยังเป็นงานเดิมที่นำออกไว้
    std::fs::rename(r.root.join("2569/691118 งานบุญ"), r.root.join("2569/691119 งานบุญใหญ่")).unwrap();
    assert!(Root::added(&r.sync()).is_empty());
    assert_eq!(r.events().len(), 2);
    r.lib.call("set_event_archived", json!({ "eventId": id, "archived": false }));
    r.sync();
    assert_eq!(r.event_id("งานบุญใหญ่"), id);
}

#[test]
fn events_added_before_binding_are_recognised() {
    let r = fixture();
    // เพิ่มเองไว้ก่อน: งานหนึ่งทั้งโฟลเดอร์ อีกงานผูกกับโฟลเดอร์ย่อยข้างใน · จากรุ่นก่อนจึงยังไม่มีลายนิ้วมือ
    r.lib.import(&r.root.join("2569/691118 งานบุญ"), "single_event", |_| true);
    write_jpeg(&r.root.join("2569/691224 ปฏิบัติธรรม/วันแรก/b2.jpg"), 80);
    r.lib.import(&r.root.join("2569/691224 ปฏิบัติธรรม/วันแรก"), "single_event", |_| true);
    let conn = rusqlite::Connection::open(&r.lib.app.db_path).unwrap();
    conn.execute("UPDATE event_source_bindings SET listing = NULL", []).unwrap();
    drop(conn);
    let jobs = r.jobs();

    assert_eq!(Root::added(&r.bind(&[])), ["ตักบาตร"]);
    assert_eq!(r.jobs(), jobs + 1, "งานที่ตรงกับไฟล์อยู่แล้วไม่ถูกสแกนใหม่");
    assert_eq!(r.events().len(), 3);

    // โฟลเดอร์ที่เคยอยู่นอก Photos แล้วย้ายเข้ามา = กิจกรรมเดิม
    let outside = r.lib.photos().join("Desktop/700105 จากเดสก์ท็อป");
    write_jpeg(&outside.join("g1.jpg"), 90);
    let imported = r.lib.import(&outside, "single_event", |_| true);
    std::fs::rename(&outside, r.root.join("2570/700105 จากเดสก์ท็อป")).unwrap();
    assert!(Root::added(&r.sync()).is_empty());
    assert_eq!(json!(r.event_id("จากเดสก์ท็อป")), imported["eventIds"][0]);
}
