//! งานแต่งภาพ (DECISIONS ข้อ 102): โฟลเดอร์ที่เปิดมาคัดและแต่ง ไม่ถูกนับเป็นกิจกรรม รูปของบุคคล คิวตรวจสอบ หรือผลค้นหา
//! แต่ทุกอย่างที่ทำกับรูปในนั้น (ชื่อคน การคัด การแต่ง ส่งออก) ใช้ได้เหมือนกิจกรรม

mod common;

use common::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().expect("array")
}

/// กิจกรรม: A ×3 (seed 40), B ×2 (seed 80), C ×1 (seed 120), ไม่มีใบหน้า ×1 — A และ B มีชื่อแล้วจากใบเดียว
fn party(lib: &Lib) -> String {
    let root = lib.photos().join("2026-11-18 งานเลี้ยง");
    for (name, seed) in [
        ("a1.jpg", 40),
        ("a2.jpg", 40),
        ("a3.jpg", 40),
        ("b1.jpg", 80),
        ("b2.jpg", 80),
        ("c1.jpg", 120),
        ("empty.jpg", 0),
    ] {
        write_jpeg(&root.join(name), seed);
    }
    let id = lib.import(&root, "single_event", |_| true)["eventIds"][0].as_str().unwrap().to_string();
    lib.install_model();
    for (photo, name) in [("a1.jpg", "คุณเอ"), ("b1.jpg", "คุณบี")] {
        name_face(lib, &lib.photo_id(photo), json!({ "newPersonName": name }));
    }
    id
}

/// โฟลเดอร์ที่จะแต่ง: A ×2, B ×1, คนที่ยังไม่มีในกิจกรรม ×2
fn job_folder(lib: &Lib) -> PathBuf {
    let root = lib.photos().join("700101 ตักบาตร");
    for (name, seed) in [("r1.jpg", 40), ("r2.jpg", 40), ("r3.jpg", 80), ("r4.jpg", 200), ("r5.jpg", 200)] {
        write_jpeg(&root.join(name), seed);
    }
    root
}

fn open_as(lib: &Lib, root: &Path, kind: &str) -> String {
    let preview = lib.preview(root);
    let result = lib.call(
        "commit_import",
        json!({ "previewId": preview["previewId"], "requestId": new_id(), "mode": "single_event", "kind": kind,
                "drafts": drafts_of(&preview, "single_event", |_| true), "includeRaw": true }),
    );
    lib.run_jobs();
    result["eventIds"][0].as_str().unwrap().to_string()
}

fn photo_in(lib: &Lib, event: &str, filename: &str) -> String {
    let page = lib.query(json!({ "eventIds": [event] }));
    let hit = arr(&page["items"]).iter().find(|i| i["filename"] == filename);
    hit.unwrap_or_else(|| panic!("no photo {filename} in {event}"))["id"].as_str().unwrap().to_string()
}

fn face(lib: &Lib, photo: &str) -> Value {
    lib.call("get_photo_details", json!({ "photoId": photo }))["faces"][0].clone()
}

fn name_face(lib: &Lib, photo: &str, who: Value) -> Value {
    let mut args = json!({ "requestId": new_id(), "faceIds": [face(lib, photo)["id"]] });
    args.as_object_mut().unwrap().extend(who.as_object().unwrap().clone());
    lib.call("assign_faces", args)
}

/// ทุกจำนวนและทุกรายการที่พูดถึง "ทั้งคลัง" — เปิดงานแต่งภาพแล้วต้องเหมือนเดิมทุกตัวอักษร
fn whole_library(lib: &Lib) -> Vec<(String, Value)> {
    let people: Vec<String> = ["คุณเอ", "คุณบี"].iter().map(|name| lib.person_id(name)).collect();
    let all = json!({ "personIds": [], "personMode": "all", "eventIds": [], "faceFilter": "any", "sort": "filename", "limit": 200 });
    let with = |extra: Value| {
        let mut p = all.clone();
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        p
    };
    let out = lib.tmp.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let mut calls = vec![
        ("get_library_summary", json!({})),
        ("list_events", json!({})),
        ("list_events", json!({ "text": "ตักบาตร" })),
        ("list_events", json!({ "archived": true })),
        ("list_event_tags", json!({})),
        ("list_people", json!({})),
        ("list_people", json!({ "includeArchived": true })),
        ("list_home_people", json!({})),
        ("list_groups", json!({})),
        ("query_photos", all.clone()),
        ("query_photos", with(json!({ "sort": "taken_desc" }))),
        ("query_photos", with(json!({ "text": "r1" }))),
        ("query_photos", with(json!({ "text": "ตักบาตร" }))),
        ("query_photos", with(json!({ "faceFilter": "has_faces" }))),
        ("query_photos", with(json!({ "faceFilter": "no_person" }))),
        ("query_photos", with(json!({ "personIds": people, "personMode": "any" }))),
        ("search_suggestions", json!({ "text": "ตักบาตร" })),
        ("search_suggestions", json!({ "text": "r" })),
        ("search_suggestions", json!({ "text": "คุณ" })),
        ("get_review_overview", json!({})),
        ("create_selection", all.clone()),
        ("preview_person_export", json!({ "personIds": people, "destination": out })),
    ];
    for id in &people {
        for cmd in ["get_person", "get_person_quick_view", "list_person_faces"] {
            calls.push((cmd, json!({ "personId": id })));
        }
        calls.push(("query_photos", with(json!({ "personIds": [id] }))));
    }
    let mut out = vec![];
    for (cmd, args) in calls {
        // ชื่อค่าที่ไม่มีในคำสั่ง = เทสต์เขียนผิด ไม่ใช่ผลที่เทียบได้
        let mut value = lib.call(cmd, args.clone());
        forget_versions(&mut value);
        out.push((format!("{cmd} {args}"), value));
    }
    out
}

/// รหัสรอบ เวลา และคะแนนความเหมือนที่เปลี่ยนเมื่อรู้จักคนมากขึ้น ไม่ใช่จำนวนหรือรายการ
fn forget_versions(v: &mut Value) {
    match v {
        Value::Object(map) => {
            map.retain(|k, _| {
                !matches!(
                    k.as_str(),
                    "dataRevision"
                        | "libraryRevision"
                        | "reviewRevision"
                        | "revision"
                        | "selectionToken"
                        | "planId"
                        | "expiresAt"
                        | "cursor"
                        | "nextCursor"
                        // จำนวนงานแต่งภาพเอง (หน้าหลัก) — ตัวเดียวที่ต้องเปลี่ยน
                        | "editJobCount"
                )
            });
            map.values_mut().for_each(forget_versions);
        }
        Value::Array(items) => items.iter_mut().for_each(forget_versions),
        _ => {}
    }
}

fn assert_same(before: &[(String, Value)], after: &[(String, Value)], when: &str) {
    for ((call, a), (_, b)) in before.iter().zip(after) {
        assert_eq!(a, b, "{when}: {call}");
    }
}

#[test]
fn an_edit_job_changes_nothing_that_counts_or_lists_the_library() {
    let lib = Lib::with_ai();
    let event = party(&lib);
    let a = lib.person_id("คุณเอ");
    let tag = lib.call("create_event_tag", json!({ "name": "งานบุญ", "color": "orange" }));
    lib.call("set_events_tag", json!({ "eventIds": [event], "tagId": tag["id"], "tagged": true }));
    lib.call("set_person_pinned", json!({ "personId": a, "pinned": true }));
    let before = whole_library(&lib);

    let root = job_folder(&lib);
    let files = tree_state(&root);
    let job = open_as(&lib, &root, "edit");
    assert_same(&before, &whole_library(&lib), "เปิดงานแต่งภาพแล้ว");

    // ในงานเอง: รูปครบ วิเคราะห์ใบหน้าแล้ว และ AI บอกชื่อคนที่รู้จักบนรูปได้
    let detail = lib.call("get_event", json!({ "eventId": job }));
    assert_eq!((detail["kind"].as_str(), detail["photoCount"].as_i64()), (Some("edit"), Some(5)));
    assert!(detail["finishedAt"].is_null() && detail["outputEventId"].is_null());
    assert_eq!(face(&lib, &photo_in(&lib, &job, "r1.jpg"))["suggestion"]["person"]["id"], json!(a));
    let listed = lib.call("list_events", json!({ "kind": "edit" }));
    assert_eq!(arr(&listed).iter().map(|e| e["id"].clone()).collect::<Vec<_>>(), [json!(job)]);
    assert_eq!(lib.call("get_library_summary", json!({}))["editJobCount"], 1);
    let r1 = photo_in(&lib, &job, "r1.jpg");
    assert_eq!(lib.call("get_photo_details", json!({ "photoId": r1 }))["eventKind"], "edit");
    assert_eq!(listed[0]["editedPhotoCount"], 0);
    lib.call("save_photo_edit", json!({ "photoId": r1, "settings": { "adjust": { "exposure": 0.3 } } }));
    assert_eq!(lib.call("get_event", json!({ "eventId": job }))["editedPhotoCount"], 1);

    // ยืนยันชื่อ ปฏิเสธข้อเสนอ เอากรอบออก ติดป้าย และตรวจทั้งงาน: ตัวเลขของคลังยังเท่าเดิม
    name_face(&lib, &photo_in(&lib, &job, "r1.jpg"), json!({ "personId": a }));
    let b_face = face(&lib, &photo_in(&lib, &job, "r3.jpg"));
    lib.call(
        "reject_suggestions",
        json!({ "faceIds": [b_face["id"]], "personId": b_face["suggestion"]["person"]["id"] }),
    );
    lib.call("ignore_faces", json!({ "faceIds": [face(&lib, &photo_in(&lib, &job, "r5.jpg"))["id"]] }));
    lib.call("set_events_tag", json!({ "eventIds": [job], "tagId": tag["id"], "tagged": true }));
    assert_same(&before, &whole_library(&lib), "ตั้งชื่อคนในงานแต่งภาพแล้ว");
    let review = lib.call("get_review_overview", json!({ "eventId": job }));
    // r2 (AI เสนอ A) · r3 (ปฏิเสธ B แล้ว) · r4 — r5 เอากรอบออกแล้ว
    assert_eq!(review["unnamedFaceCount"], 3, "ตรวจใบหน้าเฉพาะในงานนี้ได้: {review}");

    // คนที่มีชื่อเฉพาะในงาน: อยู่ในรายชื่อ (ตั้งชื่อใบอื่นเป็นคนนี้ได้) แต่ยังไม่มีรูปในกิจกรรม
    name_face(&lib, &photo_in(&lib, &job, "r4.jpg"), json!({ "newPersonName": "คนใหม่" }));
    let fresh = lib.call("get_person", json!({ "personId": lib.person_id("คนใหม่") }));
    assert_eq!((fresh["confirmedPhotoCount"].as_i64(), fresh["aiPhotoCount"].as_i64()), (Some(0), Some(0)));
    assert!(fresh["coverAsset"].is_string() || fresh["cover"].is_string(), "มีภาพตัวแทนจากรูปในงาน: {fresh}");

    // เปิดคลังใหม่แล้วยังเหมือนเดิม และไม่มีไฟล์ใดถูกแตะ
    let named = whole_library(&lib);
    let lib = lib.reopen();
    lib.run_jobs();
    assert_same(&named, &whole_library(&lib), "เปิดใหม่");
    assert_eq!(tree_state(&root), files);
}

#[test]
fn a_folder_moves_between_events_and_edit_jobs_with_everything_it_has() {
    let lib = Lib::with_ai();
    party(&lib);
    let root = job_folder(&lib);
    let id = open_as(&lib, &root, "event");
    let a = lib.person_id("คุณเอ");
    let photos_of_a = |lib: &Lib| lib.call("get_person", json!({ "personId": a }))["confirmedPhotoCount"].as_i64();
    let r1 = photo_in(&lib, &id, "r1.jpg");
    name_face(&lib, &r1, json!({ "personId": a }));
    lib.call("set_photo_flags", json!({ "selection": { "kind": "explicit", "photoIds": [r1] }, "flag": "pick" }));
    assert_eq!((photos_of_a(&lib), lib.query(json!({}))["total"].as_i64()), (Some(2), Some(12)));

    let moved = lib.call("set_event_kind", json!({ "eventIds": [id], "kind": "edit" }));
    assert_eq!(moved["eventIds"], json!([id]));
    assert_eq!((photos_of_a(&lib), lib.query(json!({}))["total"].as_i64()), (Some(1), Some(7)));
    assert_eq!(arr(&lib.call("list_events", json!({}))).len(), 1);
    assert_eq!(face(&lib, &r1)["person"]["id"], json!(a), "ชื่อที่ยืนยันแล้วยังอยู่บนรูป");
    assert_eq!(
        lib.call("set_event_kind", json!({ "eventIds": [id], "kind": "edit" }))["eventIds"],
        json!([]),
        "สั่งซ้ำไม่เปลี่ยนอะไร"
    );

    // เปิดโฟลเดอร์เดิมอีกครั้งในฐานะกิจกรรม: เป็นงานเดิม ไม่เปลี่ยนชนิดเอง และหน้าจอรู้ว่าเป็นงานแต่งภาพ
    assert_eq!(lib.preview(&root)["single"]["existingEventKind"], "edit");
    assert_eq!(open_as(&lib, &root, "event"), id);
    assert_eq!(lib.call("get_event", json!({ "eventId": id }))["kind"], "edit");

    // เสร็จแล้ว / ทำต่อ
    let finished = |lib: &Lib| !lib.call("get_event", json!({ "eventId": id }))["finishedAt"].is_null();
    lib.call("set_edit_job_finished", json!({ "eventId": id, "finished": true }));
    lib.call("set_edit_job_finished", json!({ "eventId": id, "finished": true }));
    assert!(finished(&lib));
    lib.call("set_edit_job_finished", json!({ "eventId": id, "finished": false }));
    assert!(!finished(&lib));
    lib.call("set_edit_job_finished", json!({ "eventId": id, "finished": true }));

    // กลับเป็นกิจกรรม: จำนวนกลับมาเท่าเดิม และสถานะของงานไม่ค้าง
    lib.call("set_event_kind", json!({ "eventIds": [id], "kind": "event" }));
    assert_eq!((photos_of_a(&lib), lib.query(json!({}))["total"].as_i64()), (Some(2), Some(12)));
    assert!(!finished(&lib));
    assert_eq!(
        lib.try_call("set_edit_job_finished", json!({ "eventId": id, "finished": true })).unwrap_err().code,
        "NOT_FOUND"
    );
    let missing = json!({ "eventIds": [id, "ไม่มี"], "kind": "edit" });
    assert_eq!(lib.try_call("set_event_kind", missing).unwrap_err().code, "NOT_FOUND");
    assert_eq!(lib.call("get_event", json!({ "eventId": id }))["kind"], "event", "มีรหัสที่ไม่พบ = ไม่เปลี่ยนเลย");
}

/// โฟลเดอร์ที่มีแต่ไฟล์ RAW ติดป้ายทั้งตอนเป็นกิจกรรมและงานแต่งภาพ — มี JPEG ปนอยู่ไม่ติด
#[test]
fn an_event_with_only_raw_files_is_marked() {
    let lib = Lib::new();
    let raw = lib.photos().join("700101 ตักบาตร");
    std::fs::create_dir_all(&raw).unwrap();
    std::fs::write(raw.join("DSC0001.ARW"), b"II*\0 not a real raw file").unwrap();
    let id = open_as(&lib, &raw, "event");
    let raw_only = || lib.call("get_event", json!({ "eventId": id }))["rawOnly"].as_bool().unwrap();
    assert!(raw_only());
    lib.call("set_event_kind", json!({ "eventIds": [id], "kind": "edit" }));
    assert!(raw_only(), "เป็นงานแต่งภาพแล้วยังติดป้าย");
    lib.call("set_event_kind", json!({ "eventIds": [id], "kind": "event" }));
    write_jpeg(&raw.join("IMG_0001.jpg"), 40);
    lib.call("rescan_event", json!({ "eventId": id, "requestId": new_id() }));
    lib.run_jobs();
    assert!(!raw_only());
}
