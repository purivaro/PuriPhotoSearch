//! ทดสอบพฤติกรรมตาม acceptance matrix ของ Blueprint หมวด 17.2
//! ทุกเทสต์ใช้คลัง SQLite จริง โฟลเดอร์และไฟล์รูปจริงบนดิสก์ และเรียกผ่าน `api::dispatch` แบบเดียวกับ UI

mod common;

use common::*;
use serde_json::{json, Value};
use std::path::Path;

fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().expect("array")
}

/// โฟลเดอร์ปี 2569 ที่มีสองงานลงวันที่ + รูปวางตรงโฟลเดอร์แม่
fn year_folder(lib: &Lib) -> std::path::PathBuf {
    let root = lib.photos().join("2569");
    write_jpeg(&root.join("691118 งานอบรม AI/กล้อง A/IMG_0001.jpg"), 1);
    write_jpeg(&root.join("691118 งานอบรม AI/กล้อง A/IMG_0002.jpg"), 2);
    write_jpeg(&root.join("691118 งานอบรม AI/กล้อง B/DSC_0001.jpg"), 3);
    write_jpeg(&root.join("691116 ต้อนรับคณะญาติโยม/IMG_0101.jpg"), 4);
    write_jpeg(&root.join("691116 ต้อนรับคณะญาติโยม/IMG_0102.jpg"), 5);
    write_jpeg(&root.join("LOOSE_1.jpg"), 6);
    root
}

#[test]
fn t01_cancel_at_preview_leaves_nothing_permanent() {
    let lib = Lib::new();
    let root = year_folder(&lib);
    let preview = lib.preview(&root);
    assert_eq!(preview["single"]["photoCount"], 6);
    lib.call("cancel_import_preview", json!({ "previewId": preview["previewId"] }));

    for table in ["sources", "events", "photos", "jobs", "event_source_bindings"] {
        assert_eq!(lib.count(&format!("SELECT COUNT(*) FROM {table}")), 0, "{table} ต้องว่างหลังยกเลิก");
    }
    // commit ด้วย preview ที่ยกเลิกแล้วต้องถูกปฏิเสธ ไม่ใช่สร้างกิจกรรมครึ่งหนึ่ง
    let err = lib
        .try_call(
            "commit_import",
            json!({ "previewId": preview["previewId"], "requestId": new_id(), "mode": "single_event",
                    "drafts": [{ "draftId": preview["single"]["draftId"], "title": "x", "eventDate": null }] }),
        )
        .unwrap_err();
    assert_eq!(err.code, "PREVIEW_STALE");
    assert_eq!(lib.count("SELECT COUNT(*) FROM events"), 0);
}

#[test]
fn t02_single_event_merges_camera_subfolders() {
    let lib = Lib::new();
    let root = lib.photos().join("2569").join("691118 งานอบรม AI");
    write_jpeg(&root.join("กล้อง A/IMG_0001.jpg"), 1);
    write_jpeg(&root.join("กล้อง B/IMG_0001.jpg"), 2); // ชื่อซ้ำคนละโฟลเดอร์ เป็นคนละรูป
    write_jpeg(&root.join("วันที่สอง/เช้า/IMG_0009.jpg"), 3);

    let preview = lib.preview(&root);
    assert_eq!(preview["suggestedMode"], "single_event", "งานที่ชื่อบอกวันที่ + โฟลเดอร์กล้อง = งานเดียว");
    assert_eq!(preview["single"]["suggestedTitle"], "งานอบรม AI");
    assert_eq!(preview["single"]["suggestedDate"], "2026-11-18");
    assert_eq!(preview["single"]["dateSource"], "folder_name");

    let result = lib.import(&root, "single_event", |_| true);
    assert_eq!(result["createdEvents"], 1);
    let events = lib.call("list_events", json!({}));
    assert_eq!(arr(&events).len(), 1);
    assert_eq!(events[0]["photoCount"], 3);
    assert_eq!(events[0]["thumbReadyCount"], 3);
    assert_eq!(events[0]["eventDate"], "2026-11-18");
    assert!(events[0]["coverPhotoId"].is_string());
    assert_eq!(lib.filenames(json!({})), ["IMG_0001.jpg", "IMG_0001.jpg", "IMG_0009.jpg"]);
}

#[test]
fn t03_parent_with_events_and_loose_photos_shows_every_group() {
    let lib = Lib::new();
    let root = year_folder(&lib);
    std::fs::create_dir_all(root.join("โฟลเดอร์ว่าง")).unwrap();
    std::fs::write(root.join("691116 ต้อนรับคณะญาติโยม/clip.webp"), b"not decodable here").unwrap();
    std::fs::write(root.join("691116 ต้อนรับคณะญาติโยม/notes.txt"), b"x").unwrap();
    std::fs::write(root.join("691116 ต้อนรับคณะญาติโยม/._IMG_0101.jpg"), b"appledouble").unwrap();

    let preview = lib.preview(&root);
    assert_eq!(preview["suggestedMode"], "child_events");
    let children = arr(&preview["children"]);
    assert_eq!(children.len(), 3);
    let by_name = |n: &str| children.iter().find(|c| c["folderName"] == n).unwrap();
    assert_eq!(by_name("691118 งานอบรม AI")["photoCount"], 3);
    assert_eq!(by_name("691118 งานอบรม AI")["suggestedDate"], "2026-11-18");
    let welcome = by_name("691116 ต้อนรับคณะญาติโยม");
    assert_eq!(welcome["photoCount"], 2, "ไฟล์ซ่อน/ไฟล์ที่ไม่ใช่รูปไม่ถูกนับเป็นรูป");
    assert_eq!(welcome["unsupportedCount"], 1);
    assert_eq!(preview["unsupportedByExt"]["webp"], 1);
    let empty = by_name("โฟลเดอร์ว่าง");
    assert_eq!(empty["photoCount"], 0);
    assert_eq!(empty["defaultSelected"], false);
    // รูปที่วางตรงโฟลเดอร์แม่มีแถวของตัวเอง ไม่ตกหล่นเงียบ ๆ
    assert_eq!(preview["rootLoose"]["kind"], "root_loose");
    assert_eq!(preview["rootLoose"]["photoCount"], 1);
    assert_eq!(preview["rootLoose"]["defaultSelected"], true);
    // ผลรวมทุกกลุ่ม = จำนวนในโหมดงานเดียว
    let sum: i64 = children.iter().map(|c| c["photoCount"].as_i64().unwrap()).sum::<i64>() + 1;
    assert_eq!(preview["single"]["photoCount"], sum);

    let result = lib.import(&root, "child_events", |d| d["defaultSelected"] == true);
    assert_eq!(result["createdEvents"], 3);
    let events = lib.call("list_events", json!({}));
    let titles: Vec<&str> = arr(&events).iter().map(|e| e["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["งานอบรม AI", "ต้อนรับคณะญาติโยม", "รูปใน 2569"], "เรียงวันล่าสุดก่อน ไม่ทราบวันที่อยู่ท้าย");
    assert_eq!(lib.query(json!({}))["total"], 6);
    // กิจกรรม "รูปในโฟลเดอร์แม่" ได้เฉพาะรูปที่วางตรง ๆ
    let loose_id = arr(&events)[2]["id"].clone();
    assert_eq!(lib.filenames(json!({ "eventIds": [loose_id] })), ["LOOSE_1.jpg"]);
}

#[test]
fn t04_overlapping_parent_and_child_never_duplicate_photos() {
    // child → parent
    let lib = Lib::new();
    let root = year_folder(&lib);
    let child = root.join("691118 งานอบรม AI");
    lib.import(&child, "single_event", |_| true);
    assert_eq!(lib.query(json!({}))["total"], 3);

    let preview = lib.preview(&root);
    let known = arr(&preview["children"]).iter().find(|c| c["folderName"] == "691118 งานอบรม AI").unwrap();
    assert!(known["existingEventId"].is_string(), "preview ต้องบอกว่างานนี้อยู่ในคลังแล้ว");
    assert_eq!(known["newCount"], 0);
    assert_eq!(known["existingCount"], 3);
    assert_eq!(known["defaultSelected"], false);

    // เลือกทุกแถว รวมงานเดิม: ต้องไม่เกิดกิจกรรมหรือรูปซ้ำ
    let result = lib.import(&root, "child_events", |d| d["photoCount"].as_i64().unwrap() > 0);
    assert_eq!(result["reusedEvents"], 1);
    assert_eq!(result["createdEvents"], 2);
    assert_eq!(arr(&lib.call("list_events", json!({}))).len(), 3);
    assert_eq!(lib.query(json!({}))["total"], 6);
    assert_eq!(lib.count("SELECT COUNT(*) FROM photo_locations"), 6);

    // parent (งานเดียว) → child: โฟลเดอร์ย่อยถูกครอบคลุมแล้ว จึงชี้กิจกรรมเดิม
    let lib = Lib::new();
    let root = year_folder(&lib);
    lib.import(&root, "single_event", |_| true);
    assert_eq!(lib.query(json!({}))["total"], 6);
    let preview = lib.preview(&root.join("691118 งานอบรม AI"));
    assert!(preview["single"]["existingEventId"].is_string());
    assert_eq!(preview["single"]["newCount"], 0);
    let result = lib.import(&root.join("691118 งานอบรม AI"), "single_event", |_| true);
    assert_eq!(result["createdEvents"], 0);
    assert_eq!(arr(&lib.call("list_events", json!({}))).len(), 1, "ไม่มีการ์ดกิจกรรมซ้ำ");
    assert_eq!(lib.query(json!({}))["total"], 6);
}

#[test]
fn t04b_new_file_in_child_folder_goes_to_child_event_even_when_parent_scans() {
    let lib = Lib::new();
    let root = year_folder(&lib);
    let child = root.join("691118 งานอบรม AI");
    lib.import(&child, "single_event", |_| true);
    lib.import(&root, "single_event", |_| true); // งาน "ทั้งปี" ได้เฉพาะรูปที่ยังไม่มีเจ้าของ
    let events = lib.call("list_events", json!({}));
    let id_of = |title: &str| arr(&events).iter().find(|e| e["title"] == title).unwrap()["id"].clone();
    let (child_event, parent_event) = (id_of("งานอบรม AI"), id_of("2569"));
    assert_eq!(lib.query(json!({ "eventIds": [parent_event.clone()] }))["total"], 3);

    // เพิ่มรูปใหม่ในโฟลเดอร์งานย่อย แล้วสั่งตรวจรูปใหม่ที่งานแม่ก่อน
    write_jpeg(&child.join("กล้อง A/IMG_NEW.jpg"), 99);
    lib.call("rescan_event", json!({ "eventId": parent_event.clone() }));
    lib.run_jobs();
    assert_eq!(lib.query(json!({ "eventIds": [parent_event] }))["total"], 3, "งานแม่ไม่แย่งรูปของงานย่อย");
    lib.call("rescan_event", json!({ "eventId": child_event.clone() }));
    lib.run_jobs();
    assert_eq!(lib.query(json!({ "eventIds": [child_event] }))["total"], 4);
}

#[test]
fn t05_exact_copies_in_two_events_stay_separate() {
    let lib = Lib::new();
    let root = lib.photos().join("งานรวม");
    write_jpeg(&root.join("2026-11-18 งานเช้า/IMG_0001.jpg"), 9);
    std::fs::create_dir_all(root.join("2026-11-19 งานบ่าย")).unwrap();
    std::fs::copy(root.join("2026-11-18 งานเช้า/IMG_0001.jpg"), root.join("2026-11-19 งานบ่าย/IMG_0001.jpg")).unwrap();
    lib.import(&root, "child_events", |_| true);

    assert_eq!(lib.query(json!({}))["total"], 2, "สำเนาเหมือนกันทุก byte ยังเป็นสองตำแหน่ง");
    assert_eq!(lib.count("SELECT COUNT(DISTINCT sha256) FROM photo_revisions"), 1, "เนื้อหาเดียวกันมี hash เดียวกัน");
    for e in arr(&lib.call("list_events", json!({}))) {
        assert_eq!(e["photoCount"], 1);
    }
    assert!(
        root.join("2026-11-18 งานเช้า/IMG_0001.jpg").is_file() && root.join("2026-11-19 งานบ่าย/IMG_0001.jpg").is_file()
    );
}

#[test]
fn t06_commit_retry_and_double_click_are_idempotent() {
    let lib = Lib::new();
    let root = year_folder(&lib);
    let preview = lib.preview(&root);
    let args = json!({ "previewId": preview["previewId"], "requestId": new_id(), "mode": "child_events",
                       "drafts": drafts_of(&preview, "child_events", |_| true), "analyzeFaces": true, "watch": true });
    let first = lib.call("commit_import", args.clone());
    let second = lib.call("commit_import", args); // กดซ้ำ/ส่งคำขอเดิมซ้ำ
    assert_eq!(first, second);
    assert_eq!(lib.count("SELECT COUNT(*) FROM events"), 3);
    assert_eq!(lib.count("SELECT COUNT(*) FROM jobs"), 3);
    lib.run_jobs();
    assert_eq!(lib.query(json!({}))["total"], 6);

    // สั่งตรวจรูปใหม่ซ้ำขณะงานเดิมยังรอคิว: ได้งานเดิม ไม่สร้างงานสำเนา
    let event_id = first["eventIds"][0].clone();
    let a = lib.call("rescan_event", json!({ "eventId": event_id.clone() }));
    let b = lib.call("rescan_event", json!({ "eventId": event_id }));
    assert_eq!(a["id"], b["id"]);
    lib.run_jobs();
    assert_eq!(lib.query(json!({}))["total"], 6, "สแกนซ้ำไม่เพิ่มรูปซ้ำ");
    assert_eq!(lib.count("SELECT COUNT(*) FROM photo_revisions"), 6);
}

#[test]
fn t07_corrupt_and_unsupported_files_do_not_block_good_ones() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-18 งานปน");
    write_jpeg(&root.join("good_1.jpg"), 1);
    write_png(&root.join("good_2.png"));
    std::fs::write(root.join("broken.jpg"), b"\xFF\xD8\xFF this is not a real jpeg").unwrap();
    std::fs::write(root.join("raw.cr2"), b"raw").unwrap();

    let result = lib.import(&root, "single_event", |_| true);
    let job = lib.call("get_job", json!({ "jobId": result["jobIds"][0] }));
    assert_eq!(job["state"], "completed_with_errors", "มีไฟล์เสียต้องไม่ขึ้นว่าสำเร็จทั้งหมด");
    assert_eq!(job["counts"]["done"], 2);
    assert_eq!(job["counts"]["failed"], 1);
    assert_eq!(job["errorSummary"][0]["code"], "DECODE_FAILED");
    let errors = lib.call("list_job_errors", json!({ "jobId": job["id"] }));
    assert_eq!(errors[0]["filename"], "broken.jpg");

    let page = lib.query(json!({}));
    assert_eq!(page["total"], 3, "ไฟล์เสียยังอยู่ในรายการพร้อมสถานะ ไม่หายเงียบ");
    assert_eq!(page["coverage"]["thumbnailsReady"], 2);
    assert_eq!(page["coverage"]["thumbnailsFailed"], 1);
    let event = lib.call("get_event", json!({ "eventId": result["eventIds"][0] }));
    assert_eq!(event["failedCount"], 1);

    // ลองใหม่เฉพาะรายการผิดพลาด: ไม่ประมวลผลรูปดีซ้ำ
    std::fs::write(root.join("broken.jpg"), jpeg_bytes(32, 32, 5)).unwrap();
    let retry = lib.call("retry_failed_items", json!({ "jobId": job["id"] }));
    lib.run_jobs();
    let retry = lib.call("get_job", json!({ "jobId": retry["id"] }));
    assert_eq!(retry["state"], "completed");
    assert_eq!(retry["counts"]["done"], 1);
    assert_eq!(lib.query(json!({}))["coverage"]["thumbnailsReady"], 3);
}

#[test]
fn t08_changed_file_gets_new_revision_and_labels_do_not_jump() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-18 งานแก้ไฟล์");
    write_jpeg(&root.join("a.jpg"), 1);
    write_jpeg(&root.join("b.jpg"), 2);
    let result = lib.import(&root, "single_event", |_| true);
    lib.label("a.jpg", 0.1, ("name", "คุณกานต์"));
    let (a, b) = (lib.photo_id("a.jpg"), lib.photo_id("b.jpg"));

    // เนื้อหาไฟล์เปลี่ยนที่ path เดิม (ผู้ใช้แก้รูปด้วยโปรแกรมอื่น)
    std::fs::write(root.join("a.jpg"), jpeg_bytes(80, 60, 200)).unwrap();
    std::fs::write(root.join("b.jpg"), jpeg_bytes(80, 60, 201)).unwrap();
    lib.call("rescan_event", json!({ "eventId": result["eventIds"][0] }));
    lib.run_jobs();

    assert_eq!(lib.photo_id("a.jpg"), a, "path เดิม = photo ID เดิม");
    assert_eq!(lib.photo_id("b.jpg"), b);
    assert_eq!(
        lib.count("SELECT COUNT(*) FROM photo_revisions"),
        3,
        "รูปที่มีคำยืนยันได้ revision ใหม่; รูปที่ไม่มีใช้ revision เดิม"
    );
    let details = lib.call("get_photo_details", json!({ "photoId": a }));
    assert_eq!(details["width"], 80);
    assert_eq!(arr(&details["faces"]).len(), 0, "คำยืนยันเดิมไม่ถูกย้ายไป revision เนื้อหาใหม่เอง");
    assert_eq!(
        lib.count("SELECT COUNT(*) FROM face_assignments WHERE revoked_at IS NULL"),
        1,
        "คำยืนยันเดิมยังเก็บเป็นประวัติ"
    );
    assert_eq!(lib.call("list_people", json!({}))[0]["confirmedPhotoCount"], 0);
}

#[test]
fn t10_t11_restart_recovers_interrupted_jobs_and_keeps_paused_ones_paused() {
    let lib = Lib::new();
    let root = year_folder(&lib);
    let preview = lib.preview(&root);
    let result = lib.call(
        "commit_import",
        json!({ "previewId": preview["previewId"], "requestId": new_id(), "mode": "child_events",
                "drafts": drafts_of(&preview, "child_events", |_| true) }),
    );
    let jobs: Vec<String> = arr(&result["jobIds"]).iter().map(|j| j.as_str().unwrap().to_string()).collect();
    // งานแรก: ผู้ใช้สั่งพัก; งานที่สอง: จำลองว่ากำลังทำแล้วแอปถูก kill; งานที่สาม: สั่งยกเลิกค้างไว้
    assert_eq!(lib.call("pause_job", json!({ "jobId": jobs[0] }))["state"], "paused");
    lib.count(&format!("UPDATE jobs SET state = 'running' WHERE id = '{}' RETURNING 1", jobs[1]));
    lib.count(&format!("UPDATE jobs SET state = 'cancel_requested' WHERE id = '{}' RETURNING 1", jobs[2]));

    let lib = lib.reopen();
    let state = |id: &str| lib.call("get_job", json!({ "jobId": id }));
    assert_eq!(state(&jobs[0])["state"], "paused", "งานที่พักไว้ต้องไม่ทำต่อเองหลังเปิดใหม่");
    assert_eq!(state(&jobs[1])["state"], "queued");
    assert_eq!(state(&jobs[1])["recovered"], true);
    assert_eq!(state(&jobs[2])["state"], "cancelled");

    lib.run_jobs();
    assert_eq!(state(&jobs[1])["state"], "completed");
    assert_eq!(state(&jobs[0])["state"], "paused");
    let before = lib.query(json!({}))["total"].as_i64().unwrap();
    assert!(before > 0);

    assert_eq!(lib.call("resume_job", json!({ "jobId": jobs[0] }))["state"], "queued");
    lib.run_jobs();
    assert_eq!(state(&jobs[0])["state"], "completed");
    assert_eq!(
        lib.count("SELECT COUNT(*) FROM photo_locations"),
        lib.count("SELECT COUNT(DISTINCT path_key) FROM photo_locations")
    );
    assert!(lib.query(json!({}))["total"].as_i64().unwrap() > before);
}

#[test]
fn t12_offline_source_keeps_metadata_and_reconnect_restores_same_ids() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-18 งานไดรฟ์นอก");
    write_jpeg(&root.join("a.jpg"), 1);
    write_jpeg(&root.join("b.jpg"), 2);
    let result = lib.import(&root, "single_event", |_| true);
    let event_id = result["eventIds"][0].clone();
    lib.label("a.jpg", 0.1, ("name", "พระมหาอนวัช"));
    let a = lib.photo_id("a.jpg");

    // ไดรฟ์หลุด
    let parked = lib.tmp.path().join("unplugged");
    std::fs::rename(&root, &parked).unwrap();
    let event = lib.call("get_event", json!({ "eventId": event_id.clone() }));
    assert_eq!(event["sourceAvailable"], false);
    assert_eq!(event["photoCount"], 2, "รูปไม่หายจากคลังเพราะหาไฟล์ไม่เจอ");
    assert_eq!(lib.filenames(json!({ "personIds": [lib.person_id("พระมหาอนวัช")] })), ["a.jpg"], "ชื่อที่ยืนยันยังค้นได้");
    let details = lib.call("get_photo_details", json!({ "photoId": a.clone() }));
    assert_eq!(details["originalAvailable"], false);
    assert_eq!(lib.try_call("open_photo", json!({ "photoId": a.clone() })).unwrap_err().code, "SOURCE_UNAVAILABLE");
    assert!(puri_core::api::asset(&lib.app, &format!("thumb/{a}")).is_ok(), "ภาพย่อที่เก็บไว้ยังดูได้");
    assert!(puri_core::api::asset(&lib.app, &format!("photo/{a}")).is_err());

    // สั่งตรวจรูปใหม่ตอนต้นทางไม่อยู่: งานรอ ไม่ล้างข้อมูล
    let job = lib.call("rescan_event", json!({ "eventId": event_id.clone() }));
    lib.run_jobs();
    let job = lib.call("get_job", json!({ "jobId": job["id"] }));
    assert_eq!(job["state"], "blocked");
    assert_eq!(lib.query(json!({}))["total"], 2);

    // ต่อไดรฟ์กลับ แล้วสั่งทำต่อ
    std::fs::rename(&parked, &root).unwrap();
    lib.call("resume_job", json!({ "jobId": job["id"] }));
    lib.run_jobs();
    assert_eq!(lib.call("get_job", json!({ "jobId": job["id"] }))["state"], "completed");
    assert_eq!(lib.call("get_event", json!({ "eventId": event_id }))["sourceAvailable"], true);
    assert_eq!(lib.photo_id("a.jpg"), a, "ID เดิม ไม่ต้องตั้งชื่อบุคคลใหม่");
    assert_eq!(lib.call("list_people", json!({}))[0]["confirmedPhotoCount"], 1);
}

#[test]
fn t13_relink_moved_folder_keeps_ids_names_and_only_binds_files_it_can_prove() {
    let lib = Lib::new();
    let root = year_folder(&lib);
    lib.import(&root, "child_events", |d| d["defaultSelected"] == true);
    let events = lib.call("list_events", json!({}));
    let id_of = |title: &str| arr(&events).iter().find(|e| e["title"] == title).unwrap()["id"].clone();
    let (ai, welcome) = (id_of("งานอบรม AI"), id_of("ต้อนรับคณะญาติโยม"));
    lib.label("IMG_0001.jpg", 0.2, ("name", "คุณกานต์"));
    let kan = lib.person_id("คุณกานต์");
    let photo = lib.photo_id("IMG_0001.jpg");
    let before = lib.count("SELECT COUNT(*) FROM photos");

    // ย้ายทั้งโฟลเดอร์แม่ไปที่อื่นจากนอกแอป แล้วแก้ไฟล์หนึ่งและลบอีกไฟล์ในโฟลเดอร์งานอบรม
    let moved = lib.tmp.path().join("ไดรฟ์ใหม่").join("2569");
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    std::fs::rename(&root, &moved).unwrap();
    let ai_new = moved.join("691118 งานอบรม AI");
    std::fs::write(ai_new.join("กล้อง A/IMG_0002.jpg"), b"not the same file any more").unwrap();
    std::fs::remove_file(ai_new.join("กล้อง B/DSC_0001.jpg")).unwrap();
    assert_eq!(lib.call("get_event", json!({ "eventId": ai.clone() }))["sourceAvailable"], false);

    // ดูก่อน: จับคู่ได้เฉพาะไฟล์ที่ตำแหน่งและขนาดตรง, กิจกรรมพี่น้องที่ย้ายไปด้วยกันถูกพบเอง
    let preview = lib.call("preview_relink", json!({ "eventId": ai.clone(), "newFolder": ai_new }));
    let e = &preview["event"];
    assert_eq!(
        (e["photos"].as_i64(), e["matched"].as_i64(), e["changed"].as_i64(), e["missing"].as_i64()),
        (Some(3), Some(1), Some(1), Some(1))
    );
    let siblings: Vec<&str> = arr(&preview["siblings"]).iter().map(|s| s["title"].as_str().unwrap()).collect();
    assert_eq!(siblings, ["ต้อนรับคณะญาติโยม", "รูปใน 2569"]);
    assert_eq!(lib.call("get_event", json!({ "eventId": ai.clone() }))["sourceAvailable"], false, "ดูก่อนไม่เปลี่ยนอะไร");

    // โฟลเดอร์ของกิจกรรมอื่น หรือโฟลเดอร์ที่ไม่มีรูปของกิจกรรมนี้: ไม่เปลี่ยนตำแหน่ง
    let empty = lib.tmp.path().join("ว่าง");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(lib.try_call("commit_relink", json!({ "eventId": ai.clone(), "newFolder": empty })).is_err());
    assert_eq!(lib.call("get_event", json!({ "eventId": ai.clone() }))["sourceAvailable"], false);

    let result =
        lib.call("commit_relink", json!({ "eventId": ai.clone(), "newFolder": ai_new, "includeSiblings": true }));
    assert_eq!(
        (result["events"].as_i64(), result["photosRelinked"].as_i64(), result["photosUnresolved"].as_i64()),
        (Some(3), Some(4), Some(2))
    );

    // ID เดิม ชื่อเดิม: ไม่มีรูปหรือกิจกรรมใหม่ และรูปที่จับคู่ได้เปิดต้นฉบับได้
    assert_eq!(lib.count("SELECT COUNT(*) FROM photos"), before);
    assert_eq!(arr(&lib.call("list_events", json!({}))).len(), 3);
    for id in [&ai, &welcome] {
        assert_eq!(lib.call("get_event", json!({ "eventId": id }))["sourceAvailable"], true);
    }
    assert_eq!(lib.photo_id("IMG_0001.jpg"), photo);
    assert_eq!(lib.filenames(json!({ "personIds": [kan] })), ["IMG_0001.jpg"]);
    assert_eq!(lib.call("get_photo_details", json!({ "photoId": photo }))["originalAvailable"], true);
    assert!(puri_core::api::asset(&lib.app, &format!("photo/{photo}")).is_ok());
    // ไฟล์ที่ถูกแก้ (ขนาดไม่ตรง) และไฟล์ที่หายไป ไม่ถูกผูกกับไฟล์อื่นเอง
    for name in ["IMG_0002.jpg", "DSC_0001.jpg"] {
        let id = lib.photo_id(name);
        assert_eq!(lib.call("get_photo_details", json!({ "photoId": id }))["originalAvailable"], false, "{name}");
    }
    // ตรวจรูปใหม่ที่ตำแหน่งใหม่ทำงานต่อได้ และโฟลเดอร์แม่ของแหล่งรูปย้ายตาม
    write_jpeg(&ai_new.join("กล้อง A/IMG_NEW.jpg"), 77);
    lib.call("rescan_event", json!({ "eventId": ai.clone() }));
    lib.run_jobs();
    assert!(lib.filenames(json!({ "eventIds": [ai] })).contains(&"IMG_NEW.jpg".to_string()));
    let roots = lib.count("SELECT COUNT(*) FROM sources WHERE root_path LIKE '%ไดรฟ์ใหม่%'");
    assert_eq!(roots, 1);
}

#[test]
fn t15_t16_duplicate_names_and_groups() {
    let lib = Lib::new();
    let save = |name: &str, groups: Vec<Value>| {
        lib.call("save_person", json!({ "requestId": new_id(), "displayName": name, "groupIds": groups }))
    };
    let team = lib.call("create_group", json!({ "name": "ทีมงาน" }));
    let volunteers = lib.call("create_group", json!({ "name": "อาสาสมัคร" }));
    assert_eq!(lib.try_call("create_group", json!({ "name": " ทีมงาน " })).unwrap_err().code, "INVALID_INPUT");

    let one = save("สมชาย", vec![team["id"].clone(), volunteers["id"].clone()]);
    let two = save("สมชาย", vec![]);
    assert_ne!(one["id"], two["id"], "ชื่อซ้ำได้ แยกด้วย ID");
    assert_eq!(arr(&lib.call("list_people", json!({ "text": "สมชาย" }))).len(), 2);
    assert_eq!(arr(&one["groups"]).len(), 2);

    // แก้ชื่อคนหนึ่ง: อีกคนไม่กระทบ และ version เก่าถูกปฏิเสธ
    let renamed = lib.call(
        "save_person",
        json!({ "requestId": new_id(), "personId": two["id"], "expectedVersion": two["recordVersion"], "displayName": "สมชาย (ช่างภาพ)" }),
    );
    assert_eq!(renamed["id"], two["id"]);
    let stale = lib
        .try_call("save_person", json!({ "requestId": new_id(), "personId": two["id"], "expectedVersion": two["recordVersion"], "displayName": "x" }))
        .unwrap_err();
    assert_eq!(stale.code, "VERSION_CONFLICT");
    assert_eq!(lib.call("get_person", json!({ "personId": one["id"] }))["displayName"], "สมชาย");

    // ลบกลุ่มหนึ่ง: คนยังอยู่ และยังอยู่ในอีกกลุ่ม
    lib.call("delete_group", json!({ "groupId": team["id"] }));
    let after = lib.call("get_person", json!({ "personId": one["id"] }));
    assert_eq!(after["groups"], json!([{ "id": volunteers["id"], "name": "อาสาสมัคร" }]));
    assert_eq!(lib.call("list_groups", json!({}))[0]["memberCount"], 1);

    // ชื่อว่าง/ยาวเกิน ถูกปฏิเสธพร้อมเหตุผล ไม่ตัดเงียบ ๆ
    assert_eq!(
        lib.try_call("save_person", json!({ "requestId": new_id(), "displayName": "   " })).unwrap_err().code,
        "INVALID_INPUT"
    );
    let long = "ก".repeat(121);
    assert_eq!(
        lib.try_call("save_person", json!({ "requestId": new_id(), "displayName": long })).unwrap_err().code,
        "INVALID_INPUT"
    );
}

/// S11 จัดกลุ่มบุคคล (DECISIONS ข้อ 54): เพิ่ม/นำออกแตะเฉพาะความสัมพันธ์กับกลุ่มนั้น · บอกผลรายคน · สั่งซ้ำได้ผลเท่าเดิม
#[test]
fn s11_groups_add_remove_rename_and_delete_touch_only_memberships() {
    let lib = Lib::new();
    let (kan, may) = people_fixture(&lib);
    let names = |g: &Value| {
        let mut n: Vec<String> = arr(&lib.call("list_people", json!({ "groupId": g["id"] })))
            .iter()
            .map(|p| p["displayName"].as_str().unwrap().to_string())
            .collect();
        n.sort();
        n
    };
    let save =
        |name: &str| lib.call("save_person", json!({ "requestId": new_id(), "displayName": name }))["id"].clone();

    // กลุ่มทีมงานมี 8 คน เลือก 2 คน นำออก: บุคคลและรูปยังอยู่ (Blueprint 14 · S11)
    let team = lib.call("create_group", json!({ "name": "ทีมงาน" }));
    let mut members: Vec<Value> = (1..=6).map(|i| save(&format!("ทีมงาน {i}"))).collect();
    members.push(json!(kan));
    members.push(json!(may));
    let added = lib.call("add_group_members", json!({ "groupId": team["id"], "personIds": members }));
    assert_eq!((arr(&added["changed"]).len(), added["group"]["memberCount"].as_i64()), (8, Some(8)));
    let before_kan = lib.call("get_person", json!({ "personId": kan }));
    let removed = lib.call("remove_group_members", json!({ "groupId": team["id"], "personIds": [kan, members[0]] }));
    assert_eq!((arr(&removed["changed"]).len(), removed["group"]["memberCount"].as_i64()), (2, Some(6)));
    assert!(!names(&team).contains(&"คุณกานต์".to_string()));
    let after_kan = lib.call("get_person", json!({ "personId": kan }));
    assert_eq!(
        (&after_kan["displayName"], &after_kan["confirmedPhotoCount"], &after_kan["archived"], &after_kan["aliases"]),
        (
            &before_kan["displayName"],
            &before_kan["confirmedPhotoCount"],
            &before_kan["archived"],
            &before_kan["aliases"]
        ),
        "นำออกจากกลุ่มไม่แตะชื่อ รูป หรือสถานะของบุคคล"
    );
    assert_eq!(lib.filenames(json!({ "personIds": [kan] })), ["both.jpg", "only_a.jpg"], "รูปของคนที่นำออกยังค้นพบ");
    assert_eq!(
        after_kan["recordVersion"].as_i64().unwrap(),
        before_kan["recordVersion"].as_i64().unwrap() + 1,
        "สมาชิกภาพเปลี่ยน = ข้อมูลบุคคลเปลี่ยน: หน้าแก้บุคคลที่เปิดค้างไว้บันทึกทับไม่ได้"
    );
    let stale = lib
        .try_call(
            "save_person",
            json!({ "requestId": new_id(), "personId": kan, "expectedVersion": before_kan["recordVersion"], "displayName": "คุณกานต์", "groupIds": [team["id"]] }),
        )
        .unwrap_err();
    assert_eq!(stale.code, "VERSION_CONFLICT");

    // สั่งซ้ำ: ไม่ซ้ำสมาชิกภาพ และบอกว่าเหมือนเดิม · คนที่ไม่มีในคลังบอกแยก ส่วนคนอื่นในคำขอเดียวกันยังเพิ่มได้
    let again = lib.call("add_group_members", json!({ "groupId": team["id"], "personIds": [may, may, "ไม่มีคนนี้", kan] }));
    assert_eq!(again["changed"], json!([kan]));
    assert_eq!(again["unchanged"], json!([may]));
    assert_eq!(again["missing"], json!(["ไม่มีคนนี้"]));
    assert_eq!(again["group"]["memberCount"], 7);
    let none = lib.call("remove_group_members", json!({ "groupId": team["id"], "personIds": [members[0]] }));
    assert_eq!((arr(&none["changed"]).len(), arr(&none["unchanged"]).len()), (0, 1));

    // คนหนึ่งอยู่สองกลุ่ม: เพิ่มเข้ากลุ่มที่สองไม่ลบกลุ่มแรก · ลบกลุ่มแรกแล้วยังอยู่กลุ่มที่สองและยังค้นพบ (Acceptance 1)
    let volunteers = lib.call("create_group", json!({ "name": "อาสาสมัคร" }));
    lib.call("add_group_members", json!({ "groupId": volunteers["id"], "personIds": [may] }));
    let both = lib.call("get_person", json!({ "personId": may }));
    assert_eq!(arr(&both["groups"]).len(), 2, "เพิ่มเข้ากลุ่มไม่ลบสมาชิกภาพของกลุ่มอื่น");
    let may_version = both["recordVersion"].as_i64().unwrap();
    lib.call("delete_group", json!({ "groupId": team["id"] }));
    let after = lib.call("get_person", json!({ "personId": may }));
    assert_eq!(after["groups"], json!([{ "id": volunteers["id"], "name": "อาสาสมัคร" }]));
    assert_eq!(after["recordVersion"].as_i64().unwrap(), may_version + 1);
    assert_eq!(arr(&lib.call("list_people", json!({}))).len(), 8, "ลบกลุ่มแล้วบุคคลยังอยู่ครบ");
    assert_eq!(lib.filenames(json!({ "personIds": [may] })), ["both.jpg", "only_b.jpg"]);

    // เปลี่ยนชื่อ: ชื่อเดิมของตัวเอง (ต่างแค่ตัวพิมพ์/ช่องว่าง) ได้ · ชื่อของกลุ่มอื่น/ว่าง/ยาวเกิน ไม่ได้ · สมาชิกไม่เปลี่ยน
    let staff = lib.call("create_group", json!({ "name": "Staff" }));
    let renamed = lib.call("rename_group", json!({ "groupId": volunteers["id"], "name": "  อาสาสมัคร  " }));
    assert_eq!((&renamed["name"], renamed["memberCount"].as_i64()), (&json!("อาสาสมัคร"), Some(1)));
    lib.call("rename_group", json!({ "groupId": staff["id"], "name": "STAFF" }));
    for bad in ["อาสาสมัคร", "  ", &"ก".repeat(81)] {
        let err = lib.try_call("rename_group", json!({ "groupId": staff["id"], "name": bad })).unwrap_err();
        assert_eq!(err.code, "INVALID_INPUT", "{bad}");
    }
    let renamed = lib.call("rename_group", json!({ "groupId": volunteers["id"], "name": "ผู้เข้าร่วม" }));
    assert_eq!(renamed["memberCount"], 1);
    assert_eq!(lib.call("get_person", json!({ "personId": may }))["groups"][0]["name"], "ผู้เข้าร่วม");
    assert_eq!(names(&renamed), ["คุณเมย์"]);

    // กลุ่มที่ไม่มีอยู่
    for (cmd, args) in [
        ("rename_group", json!({ "groupId": "ไม่มี", "name": "x" })),
        ("add_group_members", json!({ "groupId": "ไม่มี", "personIds": [kan] })),
        ("remove_group_members", json!({ "groupId": "ไม่มี", "personIds": [kan] })),
        ("delete_group", json!({ "groupId": "ไม่มี" })),
    ] {
        assert_eq!(lib.try_call(cmd, args).unwrap_err().code, "NOT_FOUND", "{cmd}");
    }
}

/// สี่รูป: A เดี่ยว (สองหน้า), B เดี่ยว, A+B, ไม่มีใคร
/// S22 Acceptance 2: รายงานวินิจฉัยไม่มีชื่อคน ชื่อเล่น กลุ่ม คลัง กิจกรรม ไฟล์ ที่อยู่โฟลเดอร์ หรือข้อความผิดพลาด
/// บันทึกได้เฉพาะฉบับที่ผู้ใช้เปิดดู ตัวอักษรตรงกันทุกตัว และไม่เขียนทับไฟล์เดิม (DECISIONS ข้อ 55)
#[test]
fn s22_diagnostics_hold_no_names_paths_or_messages_and_save_exactly_what_was_shown() {
    let lib = Lib::new();
    // ทุกข้อความที่ห้ามหลุดมีคำ QZX: ชื่อโฟลเดอร์/กิจกรรม ชื่อไฟล์ ชื่อบุคคล ชื่อเล่น ชื่อกลุ่ม ชื่อคลัง ข้อความผิดพลาด
    let root = lib.photos().join("2026-11-18 กิจกรรมQZXevent");
    write_jpeg(&root.join("รูปQZXfile.jpg"), 1);
    std::fs::write(root.join("เสียQZXbroken.jpg"), b"\xFF\xD8\xFF not a jpeg").unwrap();
    lib.import(&root, "single_event", |_| true);
    lib.label("รูปQZXfile.jpg", 0.1, ("name", "คุณQZXperson"));
    let group = lib.call("create_group", json!({ "name": "กลุ่มQZXgroup" }));
    lib.call(
        "save_person",
        json!({ "requestId": new_id(), "displayName": "พระQZXmonk", "nickname": "QZXnick", "aliases": ["QZXalias"], "groupIds": [group["id"]] }),
    );
    {
        let conn = rusqlite::Connection::open(lib.tmp.path().join("data/library.sqlite")).unwrap();
        let home = lib.tmp.path().to_string_lossy().into_owned();
        conn.execute("INSERT OR REPLACE INTO meta(key, value) VALUES ('name', 'คลังQZXlibrary')", []).unwrap();
        conn.execute("UPDATE job_errors SET message = message || ' ' || ?1 || '/QZXmessage.jpg'", [&home]).unwrap();
        conn.execute("UPDATE jobs SET blocked_reason = 'QZXreason ' || ?1", [&home]).unwrap();
    }
    assert_eq!(lib.count("SELECT COUNT(*) FROM job_errors WHERE message LIKE '%QZXmessage%'"), 1);

    let preview = lib.call("preview_diagnostics", json!({}));
    let everything = preview.to_string();
    let text = preview["text"].as_str().unwrap();
    let tmp = lib.tmp.path().to_string_lossy().into_owned();
    let tmp_real = std::fs::canonicalize(lib.tmp.path()).unwrap().to_string_lossy().into_owned();
    for secret in ["QZX", tmp.as_str(), tmp_real.as_str()] {
        assert!(!everything.contains(secret), "รายงานต้องไม่มี {secret}:\n{text}");
    }
    if let Some(home) = std::env::var_os("HOME").filter(|h| h.len() > 1) {
        assert!(!everything.contains(&*home.to_string_lossy()), "รายงานต้องไม่มีโฟลเดอร์ของผู้ใช้เครื่อง");
    }
    // ยังบอกสิ่งที่ช่วยแก้ปัญหาได้: รุ่น จำนวน และรหัสข้อผิดพลาด
    for fact in [
        format!("รุ่นแอป: {}", env!("CARGO_PKG_VERSION")),
        "รูป: 2".to_string(),
        "รูปที่อ่านไม่ได้: 1".to_string(),
        "บุคคล: 2".to_string(),
        "กลุ่ม: 1".to_string(),
        "โฟลเดอร์ต้นทางที่เปิดไม่ได้ตอนนี้: 0".to_string(),
        "DECODE_FAILED×1".to_string(),
        "มีข้อความแจ้งเหตุ (ไม่ใส่ในรายงาน)".to_string(),
    ] {
        assert!(text.contains(&fact), "รายงานควรมี {fact}:\n{text}");
    }

    // บันทึก: ไฟล์ตรงกับที่แสดงทุกไบต์ · สั่งซ้ำไม่เขียนทับ · ฉบับเก่าหลังเปิดดูใหม่บันทึกไม่ได้ · โฟลเดอร์ที่ไม่มีอยู่ถูกปฏิเสธ
    let dest = lib.tmp.path().join("รายงาน");
    std::fs::create_dir_all(&dest).unwrap();
    let args = json!({ "previewId": preview["previewId"], "folder": dest });
    let saved = lib.call("export_diagnostics", args.clone());
    let path = std::path::PathBuf::from(saved["path"].as_str().unwrap());
    assert_eq!(path.parent().unwrap(), dest);
    assert_eq!(path.file_name().unwrap().to_string_lossy(), preview["fileName"].as_str().unwrap());
    assert_eq!(std::fs::read(&path).unwrap(), text.as_bytes());
    std::fs::write(&path, "ไฟล์เดิมของผู้ใช้").unwrap();
    assert_eq!(lib.try_call("export_diagnostics", args.clone()).unwrap_err().code, "INVALID_INPUT");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "ไฟล์เดิมของผู้ใช้", "ไม่เขียนทับไฟล์ที่มีอยู่");
    let newer = lib.call("preview_diagnostics", json!({}));
    assert_eq!(lib.try_call("export_diagnostics", args).unwrap_err().code, "PREVIEW_STALE");
    let missing = json!({ "previewId": newer["previewId"], "folder": dest.join("ไม่มีโฟลเดอร์นี้") });
    assert_eq!(lib.try_call("export_diagnostics", missing).unwrap_err().code, "INVALID_INPUT");
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 1, "ไม่มีไฟล์อื่นเกิดขึ้น");
}

fn people_fixture(lib: &Lib) -> (String, String) {
    let root = lib.photos().join("2026-11-18 งานอบรม AI");
    for (i, name) in ["only_a.jpg", "only_b.jpg", "both.jpg", "nobody.jpg"].iter().enumerate() {
        write_jpeg(&root.join(name), i as u8 + 1);
    }
    lib.import(&root, "single_event", |_| true);
    let created = lib.label("only_a.jpg", 0.05, ("name", "คุณกานต์"));
    let a = created["createdPerson"]["id"].as_str().unwrap().to_string();
    lib.label("only_a.jpg", 0.6, ("id", &a)); // คนเดียวกันสองหน้าในภาพเดียว (เช่น เงาสะท้อน)
    let b = lib.label("only_b.jpg", 0.1, ("name", "คุณเมย์"))["createdPerson"]["id"].as_str().unwrap().to_string();
    lib.label("both.jpg", 0.05, ("id", &a));
    lib.label("both.jpg", 0.6, ("id", &b));
    (a, b)
}

#[test]
fn t17_and_or_search_counts_distinct_photos() {
    let lib = Lib::new();
    let (a, b) = people_fixture(&lib);

    let all = lib.query(json!({ "personIds": [a, b], "personMode": "all" }));
    assert_eq!(names(&all), ["both.jpg"], "AND: เฉพาะรูปที่มีทุกคน");
    assert_eq!(all["total"], 1);
    let any = lib.query(json!({ "personIds": [a, b], "personMode": "any" }));
    assert_eq!(names(&any), ["both.jpg", "only_a.jpg", "only_b.jpg"], "OR: ทั้งสามแบบ ไม่ซ้ำรูป");
    assert_eq!(lib.filenames(json!({ "personIds": [a, a, a] })), ["both.jpg", "only_a.jpg"], "ID ซ้ำในคำขอถูกรวม");
    assert_eq!(lib.filenames(json!({ "faceFilter": "no_person" })), ["nobody.jpg"]);

    // คนมีสองหน้าในภาพเดียว นับรูปนั้นครั้งเดียว
    let person_a = lib.call("get_person", json!({ "personId": a }));
    assert_eq!(person_a["confirmedPhotoCount"], 2);
    assert_eq!(person_a["confirmedEventCount"], 1);
    assert_eq!(lib.count("SELECT COUNT(*) FROM face_assignments WHERE revoked_at IS NULL"), 5);
    let both = &all["items"][0]["confirmedPeople"];
    assert_eq!(arr(both).len(), 2);

    // กิจกรรม: บุคคลที่พบพร้อมจำนวนรูป
    let events = lib.call("list_events", json!({}));
    let event = lib.call("get_event", json!({ "eventId": events[0]["id"] }));
    assert_eq!(event["people"][0]["person"]["displayName"], "คุณกานต์");
    assert_eq!(event["people"][0]["photoCount"], 2);
}

/// กิจกรรมที่โฟลเดอร์ถูกลบไปแล้ว: นำออกจากคลังได้ (DECISIONS ข้อ 62) — หายจากทุกรายการ ชื่อบุคคลยังเก็บไว้ ไม่มีไฟล์ใดถูกแตะ
/// และนำกลับได้ทั้งด้วยคำสั่งและด้วยการเพิ่มโฟลเดอร์เดิมอีกครั้ง
#[test]
fn removing_an_event_hides_it_everywhere_keeps_names_and_adding_the_folder_again_restores_it() {
    let lib = Lib::new();
    let (a, b) = people_fixture(&lib);
    let root = lib.photos().join("2026-11-18 งานอบรม AI");
    let keep = lib.photos().join("2026-11-19 งานที่อยู่ต่อ");
    write_jpeg(&keep.join("stay.jpg"), 9);
    lib.import(&keep, "single_event", |_| true);
    lib.label("stay.jpg", 0.1, ("id", &a));
    let events = lib.call("list_events", json!({}));
    let id_of = |title: &str| {
        arr(&events).iter().find(|e| e["title"].as_str().unwrap().contains(title)).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let (gone, stays) = (id_of("งานอบรม AI"), id_of("งานที่อยู่ต่อ"));
    let photo_in_gone = lib.photo_id("both.jpg");
    let titles = |args: Value| -> Vec<String> {
        arr(&lib.call("list_events", args)).iter().map(|e| e["title"].as_str().unwrap().to_string()).collect()
    };
    let count_of =
        |person: &String| lib.call("get_person", json!({ "personId": person }))["confirmedPhotoCount"].clone();
    let confirmations = || lib.count("SELECT COUNT(*) FROM face_assignments WHERE revoked_at IS NULL");
    assert_eq!((count_of(&a), count_of(&b), confirmations()), (json!(3), json!(2), 6));

    // งานที่กำลังรอทำของกิจกรรมนั้นถูกยกเลิกไปด้วย และทำต่อไม่ได้จนกว่าจะนำกิจกรรมกลับ
    let job = lib.call("rescan_event", json!({ "eventId": gone }));
    let files = tree_state(&lib.photos());
    let removed = lib.call("set_event_archived", json!({ "eventId": gone, "archived": true }));
    assert_eq!(
        (&removed["archived"], &removed["photoCount"], &removed["title"]),
        (&json!(true), &json!(4), &json!("งานอบรม AI"))
    );
    assert_eq!(tree_state(&lib.photos()), files, "นำออกจากคลังไม่แตะไฟล์ในโฟลเดอร์");
    assert_eq!(lib.call("get_job", json!({ "jobId": job["id"] }))["state"], "cancelled");
    assert_eq!(lib.try_call("resume_job", json!({ "jobId": job["id"] })).unwrap_err().code, "INVALID_INPUT");
    lib.run_jobs();

    // หายจากทุกรายการ: กิจกรรม ผลค้นหา เลือกผลทั้งหมด สรุปคลัง จำนวนรูปของบุคคล และคำสั่งที่รับรหัสรูป/กิจกรรมตรง ๆ
    assert_eq!(titles(json!({})), ["งานที่อยู่ต่อ"]);
    let listed = lib.call("list_events", json!({ "archived": true }));
    assert_eq!(
        (arr(&listed).len(), &listed[0]["id"], &listed[0]["archived"], &listed[0]["photoCount"]),
        (1, &json!(gone), &json!(true), &json!(4))
    );
    assert_eq!(lib.filenames(json!({})), ["stay.jpg"]);
    assert_eq!(lib.query(json!({ "personIds": [b] }))["total"], 0);
    assert_eq!(lib.query(json!({ "eventIds": [gone] }))["total"], 0);
    let all = json!({ "personIds": [], "personMode": "all", "eventIds": [], "faceFilter": "any", "sort": "filename", "limit": 10 });
    assert_eq!(lib.call("create_selection", all)["count"], 1);
    let summary = lib.call("get_library_summary", json!({}));
    assert_eq!((&summary["eventCount"], &summary["photoCount"]), (&json!(1), &json!(1)));
    assert_eq!((count_of(&a), count_of(&b)), (json!(1), json!(0)));
    assert_eq!(lib.call("get_person", json!({ "personId": a }))["confirmedEventCount"], 1);
    assert_eq!(arr(&lib.call("list_people", json!({}))).len(), 2, "บุคคลยังอยู่ในรายชื่อ");
    for (cmd, args) in [
        ("get_event", json!({ "eventId": gone })),
        ("rescan_event", json!({ "eventId": gone })),
        ("get_photo_details", json!({ "photoId": photo_in_gone })),
        ("remove_missing_photos", json!({ "eventId": gone })),
        (
            "create_manual_face",
            json!({ "requestId": new_id(), "photoId": photo_in_gone, "bbox": { "x": 0.3, "y": 0.1, "w": 0.2, "h": 0.3 }, "personId": a }),
        ),
        ("save_photo_edit", json!({ "photoId": photo_in_gone, "settings": { "rotate": 90 } })),
        (
            "preview_export",
            json!({ "selection": { "kind": "explicit", "photoIds": [photo_in_gone] }, "destination": lib.tmp.path() }),
        ),
    ] {
        assert_eq!(lib.try_call(cmd, args).unwrap_err().code, "NOT_FOUND", "{cmd} กับของที่ถูกนำออก");
    }
    // ชื่อบุคคลบนรูปของกิจกรรมนั้นถูกเก็บไว้ทุกใบ · สั่งซ้ำได้ผลเดิม
    assert_eq!(confirmations(), 6);
    assert_eq!(lib.call("set_event_archived", json!({ "eventId": gone, "archived": true }))["archived"], true);
    assert_eq!(
        lib.try_call("set_event_archived", json!({ "eventId": "no-such-event", "archived": true })).unwrap_err().code,
        "NOT_FOUND"
    );

    // นำกลับด้วยคำสั่ง: ทุกอย่างกลับมาเหมือนเดิม
    assert_eq!(lib.call("set_event_archived", json!({ "eventId": gone, "archived": false }))["archived"], false);
    assert_eq!(titles(json!({})), ["งานที่อยู่ต่อ", "งานอบรม AI"]);
    assert_eq!((count_of(&a), count_of(&b)), (json!(3), json!(2)));
    assert_eq!(arr(&lib.call("list_events", json!({ "archived": true }))).len(), 0);

    // นำออกอีกครั้ง แล้วเพิ่มโฟลเดอร์เดิม: ได้กิจกรรมเดิมกลับมา (ไม่สร้างกิจกรรมซ้ำ ไม่ชนกับรูปเดิม) พร้อมชื่อบุคคล
    lib.call("set_event_archived", json!({ "eventId": gone, "archived": true }));
    // โฟลเดอร์ที่ลบไปถูกคัดลอกกลับมาจากสำรอง: ไฟล์เดิมทุกไบต์ แต่เวลาแก้ไขเป็นเวลาใหม่ — ต้องยังเป็นรูปเดิม ชื่อบุคคลไม่หลุด
    let bytes = std::fs::read(root.join("both.jpg")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(root.join("both.jpg"), &bytes).unwrap();
    let revisions = lib.count("SELECT COUNT(*) FROM photo_revisions");
    let preview = lib.preview(&root);
    assert_eq!(
        (
            &preview["single"]["existingEventId"],
            &preview["single"]["existingEventArchived"],
            &preview["single"]["defaultSelected"]
        ),
        (&json!(gone), &json!(true), &json!(true))
    );
    let again = lib.import(&root, "single_event", |_| true);
    assert_eq!((&again["reusedEvents"], &again["createdEvents"]), (&json!(1), &json!(0)));
    assert_eq!(lib.count("SELECT COUNT(*) FROM events"), 2);
    assert_eq!(lib.filenames(json!({})), ["both.jpg", "nobody.jpg", "only_a.jpg", "only_b.jpg", "stay.jpg"]);
    assert_eq!((count_of(&a), count_of(&b), confirmations()), (json!(3), json!(2), 6));
    assert_eq!(lib.count("SELECT COUNT(*) FROM photo_revisions"), revisions, "ไฟล์เดิมที่คัดลอกกลับมาไม่ถูกนับเป็นรูปที่ถูกแก้");
    assert_eq!(lib.call("get_event", json!({ "eventId": gone }))["archived"], false);
    // กิจกรรมที่ไม่ได้ถูกนำออกไม่ถูกแตะ
    assert_eq!(lib.call("get_event", json!({ "eventId": stays }))["photoCount"], 1);
}

/// รูปที่ไฟล์ถูกลบไปแล้ว (โฟลเดอร์ยังอยู่): นำออกได้โดยตรวจดิสก์ตอนกด — รูปที่ยังมีไฟล์ไม่ถูกนำออกเด็ดขาด
/// ไฟล์กลับมาที่เดิมแล้วตรวจรูปใหม่ = รูปกลับเข้าคลังพร้อมชื่อบุคคล · โฟลเดอร์หายทั้งโฟลเดอร์ = ปฏิเสธ (แยกไม่ออกจากไดรฟ์ที่ถอดไว้)
#[test]
fn removing_missing_photos_checks_the_disk_and_a_returned_file_comes_back_with_its_names() {
    let lib = Lib::new();
    let (_a, b) = people_fixture(&lib);
    let root = lib.photos().join("2026-11-18 งานอบรม AI");
    let away = lib.tmp.path().join("away");
    std::fs::create_dir_all(&away).unwrap();
    let event = lib.call("list_events", json!({}))[0]["id"].clone();
    let event_of = || lib.call("get_event", json!({ "eventId": event }));
    let b_count = || lib.call("get_person", json!({ "personId": b }))["confirmedPhotoCount"].clone();
    let remove = || lib.call("remove_missing_photos", json!({ "eventId": event }));
    let rescan = || {
        lib.call("rescan_event", json!({ "eventId": event }));
        lib.run_jobs();
    };
    let outcome = |r: &Value| (r["removed"].clone(), r["foundAgain"].clone(), r["remaining"].clone());

    // ลบสองไฟล์ (ย้ายออกหนึ่ง ลบจริงหนึ่ง) โดยยังไม่ได้ตรวจรูปใหม่: แอปยังคิดว่าไฟล์อยู่ครบ คำสั่งต้องดูดิสก์เอง
    std::fs::rename(root.join("only_b.jpg"), away.join("only_b.jpg")).unwrap();
    std::fs::remove_file(root.join("nobody.jpg")).unwrap();
    assert_eq!(event_of()["unavailablePhotoCount"], 0);
    let files = tree_state(&root);
    assert_eq!(outcome(&remove()), (json!(2), json!(0), json!(2)));
    assert_eq!(tree_state(&root), files, "ไม่แตะไฟล์ที่เหลือ");
    assert_eq!(lib.filenames(json!({})), ["both.jpg", "only_a.jpg"]);
    assert_eq!(
        (event_of()["photoCount"].clone(), event_of()["unavailablePhotoCount"].clone(), b_count()),
        (json!(2), json!(0), json!(1))
    );
    assert_eq!(lib.count("SELECT COUNT(*) FROM face_assignments WHERE revoked_at IS NULL"), 5, "ชื่อบนรูปที่นำออกถูกเก็บไว้");
    assert_eq!(outcome(&remove()), (json!(0), json!(0), json!(2)), "สั่งซ้ำไม่มีอะไรให้นำออก");

    // ตรวจรูปใหม่ขณะไฟล์หนึ่งหายชั่วคราว → ถูกทำเครื่องหมายว่าไม่พบ · ไฟล์กลับมาก่อนกดนำออก → ไม่ถูกนำออก
    std::fs::rename(root.join("only_a.jpg"), away.join("only_a.jpg")).unwrap();
    rescan();
    assert_eq!(event_of()["unavailablePhotoCount"], 1);
    std::fs::rename(away.join("only_a.jpg"), root.join("only_a.jpg")).unwrap();
    assert_eq!(outcome(&remove()), (json!(0), json!(1), json!(2)));
    assert_eq!(
        (lib.filenames(json!({})), event_of()["unavailablePhotoCount"].clone()),
        (vec!["both.jpg".to_string(), "only_a.jpg".into()], json!(0))
    );

    // ไฟล์ของรูปที่นำออกไปแล้วกลับมาที่เดิม → ตรวจรูปใหม่ → กลับเข้าคลังด้วยรูปเดิม ใบหน้าเดิม ชื่อเดิม
    std::fs::rename(away.join("only_b.jpg"), root.join("only_b.jpg")).unwrap();
    rescan();
    assert_eq!(lib.filenames(json!({})), ["both.jpg", "only_a.jpg", "only_b.jpg"]);
    assert_eq!(b_count(), 2);
    let back = lib.call("get_photo_details", json!({ "photoId": lib.photo_id("only_b.jpg") }));
    assert_eq!(back["faces"][0]["person"]["id"], json!(b));
    assert_eq!(lib.count("SELECT COUNT(*) FROM photos"), 4, "ไม่สร้างรูปซ้ำ");

    // ไฟล์ที่ตำแหน่งเดิมขนาดเท่าเดิมแต่เนื้อหาเปลี่ยน (ถูกแก้จริง): ยังนับเป็นเนื้อหาเปลี่ยน ได้ revision ใหม่ตามเดิม
    let revisions = lib.count("SELECT COUNT(*) FROM photo_revisions");
    let mut edited = std::fs::read(root.join("only_b.jpg")).unwrap();
    let last = edited.len() - 3;
    edited[last] ^= 0x55;
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(root.join("only_b.jpg"), &edited).unwrap();
    rescan();
    assert_eq!(lib.count("SELECT COUNT(*) FROM photo_revisions"), revisions + 1, "ไฟล์ที่ถูกแก้ไม่ถูกมองว่าเป็นไฟล์เดิม");

    // โฟลเดอร์หายทั้งโฟลเดอร์: แยกไม่ออกจากไดรฟ์ที่ถอดไว้ — ไม่นำรูปใดออก บอกให้ใช้การนำกิจกรรมออกแทน
    std::fs::rename(&root, lib.tmp.path().join("moved-folder")).unwrap();
    let refused = lib.try_call("remove_missing_photos", json!({ "eventId": event })).unwrap_err();
    assert_eq!(refused.code, "SOURCE_UNAVAILABLE");
    assert!(refused.message.contains("นำกิจกรรมออกจากคลัง"), "{}", refused.message);
    assert_eq!(lib.query(json!({}))["total"], 3);
}

/// รูปปกถูกลบ (โฟลเดอร์ยังอยู่): รายการกิจกรรมและการ์ดในหน้าบุคคลบอกว่าไฟล์รูปปกหาย โดยไม่ต้องตรวจรูปใหม่ก่อน ·
/// นำรูปที่ไม่พบไฟล์ออกแล้วกิจกรรมได้ปกจากรูปที่เหลือทันที (เดิมปกว่างค้าง การ์ดขึ้น "กำลังเตรียมภาพปก" ตลอด) ·
/// ตรวจรูปใหม่ไม่หยิบรูปที่นำออกไปแล้วกลับมาเป็นปก · โฟลเดอร์หายทั้งโฟลเดอร์เป็นอีกสถานะหนึ่ง ไม่นับเป็นไฟล์รูปปกหาย
#[test]
fn a_deleted_cover_is_flagged_and_replaced_when_missing_photos_are_removed() {
    let lib = Lib::new();
    let (a, _b) = people_fixture(&lib);
    let root = lib.photos().join("2026-11-18 งานอบรม AI");
    let summary = || lib.call("list_events", json!({}))[0].clone();
    let event = summary()["id"].clone();
    let person_card = || lib.call("get_person", json!({ "personId": a }))["events"][0].clone();
    let remove = || lib.call("remove_missing_photos", json!({ "eventId": event }));
    let name_of = |id: &Value| {
        let all = ["both.jpg", "nobody.jpg", "only_a.jpg", "only_b.jpg"];
        *all.iter()
            .find(|name| lib.filenames(json!({})).contains(&name.to_string()) && json!(lib.photo_id(name)) == *id)
            .unwrap()
    };
    let archived_covers = || {
        lib.count(
            "SELECT COUNT(*) FROM events e JOIN photos p ON p.id = e.cover_photo_id WHERE p.catalog_state != 'active'",
        )
    };

    let cover = summary()["coverPhotoId"].clone();
    assert!(cover.is_string());
    assert_eq!(
        (summary()["coverFileMissing"].clone(), person_card()["coverFileMissing"].clone()),
        (json!(false), json!(false))
    );

    // ลบไฟล์รูปปก ยังไม่ได้ตรวจรูปใหม่: แอปยังคิดว่าไฟล์อยู่ครบ แต่รายการบอกได้ว่าไฟล์รูปปกหาย
    std::fs::remove_file(root.join(name_of(&cover))).unwrap();
    let flagged = summary();
    assert_eq!(
        (
            &flagged["coverPhotoId"],
            &flagged["coverFileMissing"],
            &flagged["sourceAvailable"],
            &flagged["unavailablePhotoCount"]
        ),
        (&cover, &json!(true), &json!(true), &json!(0))
    );
    assert_eq!(lib.call("get_event", json!({ "eventId": event }))["coverFileMissing"], true);

    // นำรูปที่ไม่พบไฟล์ออก: ได้ปกใหม่จากรูปที่เหลือ (รูปแรกตามชื่อไฟล์) ทันที
    assert_eq!(remove()["removed"], 1);
    let healed = summary();
    assert_ne!(healed["coverPhotoId"], cover);
    assert_eq!(name_of(&healed["coverPhotoId"]), lib.filenames(json!({}))[0]);
    assert_eq!((&healed["coverFileMissing"], &healed["photoCount"]), (&json!(false), &json!(3)));
    // ตรวจรูปใหม่: ปกที่ถูกเก็บลงคลังต้องเป็นรูปที่ยังอยู่ในคลัง ไม่ใช่รูปที่นำออกไปแล้ว
    lib.call("rescan_event", json!({ "eventId": event }));
    lib.run_jobs();
    assert_eq!((summary()["coverPhotoId"].clone(), archived_covers()), (healed["coverPhotoId"].clone(), 0));

    // การ์ดกิจกรรมในหน้าบุคคลใช้รูปของคนนั้นเป็นปก: ไฟล์ของรูปนั้นหายก็บอกได้ และนำออกแล้วการ์ดไม่ชี้รูปที่หายอีก
    let mine = person_card()["coverPhotoId"].clone();
    std::fs::remove_file(root.join(name_of(&mine))).unwrap();
    assert_eq!(person_card()["coverFileMissing"], true);
    assert_eq!(remove()["removed"], 1);
    let events = lib.call("get_person", json!({ "personId": a }))["events"].clone();
    assert!(arr(&events).iter().all(|e| e["coverPhotoId"] != mine && e["coverFileMissing"] == false), "{events}");
    assert_eq!(archived_covers(), 0);

    // โฟลเดอร์หายทั้งโฟลเดอร์: เป็น "โฟลเดอร์ไม่พร้อม" ไม่ใช่ไฟล์รูปปกหาย
    std::fs::rename(&root, lib.tmp.path().join("moved-folder")).unwrap();
    assert_eq!(
        (summary()["sourceAvailable"].clone(), summary()["coverFileMissing"].clone()),
        (json!(false), json!(false))
    );
}

/// ภาพปกที่หน้าคนไม่ขาด: รายการกิจกรรมบอกส่วนของรูปปกที่การ์ดต้องไม่ตัดออก (กรอบรวมของใบหน้า เผื่อศีรษะ) บนภาพที่แสดงจริง ·
/// แต่งรูป (ตัดภาพ) แล้วกรอบย้ายตามภาพที่แต่ง · รูปไม่มีใบหน้า หรือใบหน้าถูกตัดออกจากภาพไปแล้ว = ไม่มี (การ์ดจัดกึ่งกลางตามเดิม)
#[test]
fn the_event_cover_reports_where_its_faces_are() {
    let lib = Lib::new();
    let (a, _b) = people_fixture(&lib);
    let event = lib.call("list_events", json!({}))[0]["id"].clone();
    let listed = || lib.call("list_events", json!({}))[0]["coverFocus"].clone();
    let set_cover = |name: &str| {
        lib.call("set_event_cover", json!({ "eventId": event, "photoId": lib.photo_id(name) }))["coverFocus"].clone()
    };
    let assert_focus = |got: &Value, want: [f64; 5]| {
        let got: Vec<f64> = ["x", "y", "w", "h", "aspect"].iter().map(|k| got[*k].as_f64().unwrap()).collect();
        assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-6), "{got:?} != {want:?}");
    };

    // รูปไม่มีใบหน้า: ไม่มีส่วนที่ต้องรักษา
    assert!(set_cover("nobody.jpg").is_null());
    assert!(listed().is_null());

    // หนึ่งใบหน้า (0.1, 0.1) กว้าง 0.2 สูง 0.3 บนภาพ 64×48: เผื่อข้าง 30% ของกว้าง · เหนือศีรษะ 60% และใต้คาง 30% ของสูง (ล้นขอบบนจึงเริ่มที่ 0)
    assert_focus(&set_cover("only_b.jpg"), [0.04, 0.0, 0.32, 0.49, 64.0 / 48.0]);
    assert_focus(&listed(), [0.04, 0.0, 0.32, 0.49, 64.0 / 48.0]);
    // สองใบหน้า: กรอบรวมของทั้งคู่
    assert_focus(&set_cover("both.jpg"), [0.0, 0.0, 0.86, 0.49, 64.0 / 48.0]);

    // ตัดภาพเหลือครึ่งซ้าย: การ์ดแสดงภาพที่แต่ง กรอบจึงคิดบนภาพนั้น (ใบหน้ากว้างขึ้นเท่าตัว ภาพแคบลงครึ่งหนึ่ง)
    let only_b = lib.photo_id("only_b.jpg");
    let crop = |x: f64| {
        let settings = json!({ "crop": { "x": x, "y": 0.0, "w": 0.5, "h": 1.0 } });
        lib.call("save_photo_edit", json!({ "photoId": only_b, "settings": settings }));
    };
    set_cover("only_b.jpg");
    // รุ่นของภาพปก (ใส่ใน URL ของภาพย่อ) เปลี่ยนทุกครั้งที่แต่งรูปนั้น: การ์ดได้ภาพใหม่พร้อมตำแหน่งใหม่ ไม่ใช้ภาพเดิมที่ค้างใน cache
    let version = || lib.call("list_events", json!({}))[0]["coverVersion"].as_str().unwrap().to_string();
    let unedited = version();
    crop(0.0);
    assert_focus(&listed(), [0.08, 0.0, 0.64, 0.49, 32.0 / 48.0]);
    let cropped = version();
    assert_ne!(cropped, unedited);
    // ตัดเหลือครึ่งขวา: ใบหน้าไม่อยู่ในภาพแล้ว
    crop(0.5);
    assert!(listed().is_null());
    assert_ne!(version(), cropped);
    assert!(lib.call("get_event", json!({ "eventId": event }))["coverFocus"].is_null());

    // การ์ดกิจกรรมในหน้าบุคคล (ปกเป็นรูปของคนนั้น) บอกแบบเดียวกัน
    let card = lib.call("get_person", json!({ "personId": a }))["events"][0].clone();
    assert!(card["coverFocus"]["aspect"].as_f64().is_some_and(|v| (v - 64.0 / 48.0).abs() < 1e-6), "{card}");
    assert!(card["coverVersion"].is_string(), "{card}");

    // ตารางรูป (ภาพย่อถูกตัดให้เต็มช่อง) ได้ส่วนเดียวกันของทุกรูปในหน้า: รูปไม่มีใบหน้าไม่มีค่า · รูปที่ตัดภาพคิดบนภาพที่แต่ง
    let tile = |name: &str| {
        let page = lib.query(json!({}));
        page["items"].as_array().unwrap().iter().find(|i| i["filename"] == name).unwrap()["focus"].clone()
    };
    assert!(tile("nobody.jpg").is_null());
    assert_focus(&tile("both.jpg"), [0.0, 0.0, 0.86, 0.49, 64.0 / 48.0]);
    assert!(tile("only_b.jpg").is_null(), "ใบหน้าถูกตัดออกจากภาพแล้ว");
    crop(0.0);
    assert_focus(&tile("only_b.jpg"), [0.08, 0.0, 0.64, 0.49, 32.0 / 48.0]);
}

/// "อ่านไม่ได้" ไม่ใช่ "ไม่มีไฟล์": โฟลเดอร์ย่อยที่แอปไม่มีสิทธิ์เข้า ตรวจไฟล์ข้างในไม่ได้ — รูปในนั้นต้องไม่ถูกนำออก (DECISIONS ข้อ 62)
#[cfg(unix)]
#[test]
fn photos_whose_files_cannot_be_checked_are_never_removed() {
    use std::os::unix::fs::PermissionsExt;
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-20 งานสองโฟลเดอร์");
    write_jpeg(&root.join("top.jpg"), 1);
    write_jpeg(&root.join("locked/inside_a.jpg"), 2);
    write_jpeg(&root.join("locked/inside_b.jpg"), 3);
    lib.import(&root, "single_event", |_| true);
    let event = lib.call("list_events", json!({}))[0]["id"].clone();
    assert_eq!(lib.query(json!({}))["total"], 3);

    let locked = root.join("locked");
    let mode = std::fs::metadata(&locked).unwrap().permissions().mode();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    // เครื่องที่รันเทสต์ด้วยสิทธิ์ผู้ดูแล (root) อ่านได้ทุกอย่าง: ข้ามส่วนที่ต้องอาศัยการถูกปฏิเสธสิทธิ์
    let denied = std::fs::read_dir(&locked).is_err();
    let result = lib.try_call("remove_missing_photos", json!({ "eventId": event }));
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(mode)).unwrap();
    let result = result.unwrap();
    if denied {
        assert_eq!(
            (&result["removed"], &result["unchecked"], &result["remaining"]),
            (&json!(0), &json!(2), &json!(3)),
            "ตรวจไม่ได้สองรูป ไม่นำออกสักรูป"
        );
    }
    assert_eq!(lib.query(json!({}))["total"], 3);

    // โฟลเดอร์ของกิจกรรมเองอ่านไม่ได้: ปฏิเสธทั้งคำสั่ง เหมือนไม่พบโฟลเดอร์
    let root_mode = std::fs::metadata(&root).unwrap().permissions().mode();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o000)).unwrap();
    let denied = std::fs::read_dir(&root).is_err();
    let refused = lib.try_call("remove_missing_photos", json!({ "eventId": event }));
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(root_mode)).unwrap();
    if denied {
        assert_eq!(refused.unwrap_err().code, "SOURCE_UNAVAILABLE");
    }
    assert_eq!(lib.query(json!({}))["total"], 3);
}

#[test]
fn search_by_group_finds_photos_of_any_active_member() {
    let lib = Lib::new();
    let (a, b) = people_fixture(&lib);
    let group = |name: &str, members: &[&String]| {
        let id = lib.call("create_group", json!({ "name": name }))["id"].as_str().unwrap().to_string();
        lib.call("add_group_members", json!({ "groupId": id, "personIds": members }));
        id
    };
    let team = group("ทีมงาน", &[&a, &b]);
    let speakers = group("วิทยากร", &[&b]);
    let empty = group("ยังไม่มีสมาชิก", &[]);

    // สมาชิกคนใดคนหนึ่งอยู่ในรูป ไม่ซ้ำรูป · รูปที่ไม่มีใครในกลุ่มไม่เข้า
    let found = lib.query(json!({ "groupIds": [team] }));
    assert_eq!(
        (names(&found), &found["total"]),
        (vec!["both.jpg".into(), "only_a.jpg".into(), "only_b.jpg".into()], &json!(3))
    );
    assert_eq!(lib.filenames(json!({ "groupIds": [speakers] })), ["both.jpg", "only_b.jpg"]);
    // หลายกลุ่ม = กลุ่มใดกลุ่มหนึ่ง · รหัสซ้ำถูกรวม · กลุ่มว่างหรือกลุ่มที่ไม่มีแล้วไม่ได้แปลว่า "ไม่กรอง"
    assert_eq!(lib.filenames(json!({ "groupIds": [speakers, empty, speakers] })), ["both.jpg", "only_b.jpg"]);
    assert_eq!(lib.query(json!({ "groupIds": [empty] }))["total"], 0);
    assert_eq!(lib.query(json!({ "groupIds": ["no-such-group"] }))["total"], 0);
    // ใช้ร่วมกับบุคคลแบบ "และ": มีคุณกานต์ และมีคนในกลุ่มวิทยากร
    assert_eq!(lib.filenames(json!({ "personIds": [a], "groupIds": [speakers] })), ["both.jpg"]);
    // เลือกผลทั้งหมดใช้เงื่อนไขเดียวกัน
    let all = json!({ "personIds": [], "personMode": "all", "groupIds": [speakers], "eventIds": [], "faceFilter": "any", "sort": "filename", "limit": 10 });
    assert_eq!(lib.call("create_selection", all)["count"], 2);

    // คนที่เก็บออกจากรายชื่อไม่นับเป็นสมาชิก (ตรงกับจำนวนสมาชิกของกลุ่ม) · นำกลับมาแล้วนับอีก
    lib.call("set_person_archived", json!({ "personId": b, "archived": true }));
    assert_eq!(lib.filenames(json!({ "groupIds": [team] })), ["both.jpg", "only_a.jpg"]);
    assert_eq!(lib.query(json!({ "groupIds": [speakers] }))["total"], 0);
    lib.call("set_person_archived", json!({ "personId": b, "archived": false }));
    // นำออกจากกลุ่ม หรือลบกลุ่ม: ผลตามทันที
    lib.call("remove_group_members", json!({ "groupId": team, "personIds": [a] }));
    assert_eq!(lib.filenames(json!({ "groupIds": [team] })), ["both.jpg", "only_b.jpg"]);
    lib.call("delete_group", json!({ "groupId": team }));
    assert_eq!(lib.query(json!({ "groupIds": [team] }))["total"], 0);

    let many: Vec<String> = (0..21).map(|i| format!("g{i}")).collect();
    assert_eq!(lib.try_call("query_photos", json!({ "personIds": [], "personMode": "all", "groupIds": many, "eventIds": [], "faceFilter": "any", "sort": "filename", "limit": 10 })).unwrap_err().code, "INVALID_INPUT");
}

#[test]
fn t19_wrong_person_is_fixed_per_face_only() {
    let lib = Lib::new();
    let (a, b) = people_fixture(&lib);
    let both = lib.photo_id("both.jpg");
    let faces = lib.call("get_photo_details", json!({ "photoId": both.clone() }))["faces"].clone();
    let face_a = arr(&faces).iter().find(|f| f["person"]["id"] == a.as_str()).unwrap()["id"].clone();

    // "ไม่ใช่บุคคลนี้" บนหน้าของ A: B ในภาพเดียวกันไม่กระทบ และกรอบยังอยู่
    let after = lib.call("unassign_faces", json!({ "faceIds": [face_a.clone()] }));
    assert_eq!(arr(&after["faces"]).len(), 2);
    assert_eq!(lib.filenames(json!({ "personIds": [a.clone()] })), ["only_a.jpg"]);
    assert_eq!(lib.filenames(json!({ "personIds": [b.clone()] })), ["both.jpg", "only_b.jpg"]);

    // เปลี่ยนเป็นคนที่ถูก: เพิกถอนของเดิม + สร้างใหม่ ใบหน้าเดียวมีคนที่ยืนยันได้คนเดียว
    lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [face_a.clone()], "personId": b.clone() }));
    assert_eq!(
        lib.count(
            "SELECT MAX(n) FROM (SELECT COUNT(*) n FROM face_assignments WHERE revoked_at IS NULL GROUP BY face_id)"
        ),
        1
    );
    assert_eq!(
        lib.call("get_person", json!({ "personId": b.clone() }))["confirmedPhotoCount"],
        2,
        "B สองหน้าใน both.jpg ยังนับเป็นหนึ่งรูป"
    );
    let req = new_id();
    let args = json!({ "requestId": req, "faceIds": [face_a.clone()], "personId": a.clone() });
    lib.call("assign_faces", args.clone());
    lib.call("assign_faces", args); // retry คำขอเดิม
    assert_eq!(lib.count("SELECT COUNT(*) FROM operations WHERE kind = 'assign_faces'"), 2);

    // "ไม่ใช่ใบหน้า": เอากรอบออกจากการแสดงผล แต่เก็บการตัดสินไว้
    let after = lib.call("ignore_faces", json!({ "faceIds": [face_a] }));
    assert_eq!(arr(&after["faces"]).len(), 1);
    assert_eq!(lib.count("SELECT COUNT(*) FROM faces WHERE status = 'ignored'"), 1);
    assert_eq!(lib.filenames(json!({ "personIds": [a] })), ["only_a.jpg"]);
    // รูปและชื่อบุคคลไม่ถูกลบ
    assert_eq!(lib.query(json!({}))["total"], 4);
    assert_eq!(arr(&lib.call("list_people", json!({}))).len(), 2);
}

#[test]
fn t23_manual_face_on_exif_rotated_photo() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-18 งานแนวตั้ง");
    std::fs::create_dir_all(&root).unwrap();
    // เซนเซอร์บันทึกแนวนอน 120×80 แต่ EXIF บอกให้หมุน 90° → ภาพที่ผู้ใช้เห็นคือ 80×120
    std::fs::write(root.join("portrait.jpg"), jpeg_with_exif(120, 80, 6, "2026:11:18 09:30:00")).unwrap();
    std::fs::write(root.join("landscape.jpg"), jpeg_with_exif(120, 80, 1, "2026:11:17 08:00:00")).unwrap();
    lib.import(&root, "single_event", |_| true);

    let id = lib.photo_id("portrait.jpg");
    let details = lib.call("get_photo_details", json!({ "photoId": id.clone() }));
    assert_eq!((details["width"].as_i64(), details["height"].as_i64()), (Some(80), Some(120)), "ขนาดตามภาพที่หมุนแล้ว");
    assert_eq!(details["takenAt"], "2026-11-18T09:30:00");
    assert_eq!(details["takenSource"], "exif");
    let thumb = puri_core::api::asset(&lib.app, &format!("thumb/{id}")).unwrap();
    let thumb = image::load_from_memory(&thumb.bytes).unwrap();
    assert!(thumb.height() > thumb.width(), "ภาพย่อหมุนถูกทิศ");

    let result = lib.call(
        "create_manual_face",
        json!({ "requestId": new_id(), "photoId": id.clone(), "bbox": { "x": 0.25, "y": 0.1, "w": 0.5, "h": 0.3 }, "newPersonName": "ภูริ" }),
    );
    let face = &result["faces"][0];
    assert_eq!(face["origin"], "manual");
    assert_eq!(face["bbox"], json!({ "x": 0.25, "y": 0.1, "w": 0.5, "h": 0.3 }), "พิกัดเก็บตามที่วาดบนภาพหมุนแล้ว");
    assert_eq!(lib.filenames(json!({ "text": "ภูริ" })), ["portrait.jpg"], "ชื่อที่ตั้งค้นเจอทันที ไม่ต้องสแกนซ้ำ");
    let crop = puri_core::api::asset(&lib.app, &format!("face/{}", face["id"].as_str().unwrap())).unwrap();
    let crop = image::load_from_memory(&crop.bytes).unwrap();
    assert_eq!(crop.width(), crop.height());

    // กรอบนอกภาพ/เล็กเกินถูกปฏิเสธ; กรอบล้นขอบถูกหนีบให้อยู่ในภาพ
    let bad = lib.try_call(
        "create_manual_face",
        json!({ "requestId": new_id(), "photoId": id.clone(), "bbox": { "x": 0.5, "y": 0.5, "w": 0.001, "h": 0.001 }, "newPersonName": "x" }),
    );
    assert_eq!(bad.unwrap_err().code, "INVALID_INPUT");
    let clamped = lib.call(
        "create_manual_face",
        json!({ "requestId": new_id(), "photoId": id, "bbox": { "x": 0.8, "y": 0.8, "w": 0.5, "h": 0.5 }, "personId": lib.person_id("ภูริ") }),
    );
    let last = arr(&clamped["faces"]).iter().find(|f| f["bbox"]["x"] == 0.8).unwrap();
    assert!(
        (last["bbox"]["w"].as_f64().unwrap() - 0.2).abs() < 1e-9
            && (last["bbox"]["h"].as_f64().unwrap() - 0.2).abs() < 1e-9
    );

    // วันถ่าย: เรียงและกรองตามเวลาท้องถิ่นจาก EXIF
    assert_eq!(lib.filenames(json!({ "sort": "taken_asc" })), ["landscape.jpg", "portrait.jpg"]);
    let day = json!({ "field": "photo_taken", "from": "2026-11-18", "to": "2026-11-18", "includeUnknown": false });
    assert_eq!(lib.filenames(json!({ "date": day })), ["portrait.jpg"]);
}

fn export_fixture(lib: &Lib) -> (std::path::PathBuf, std::path::PathBuf) {
    let root = lib.photos().join("งานรวม");
    write_jpeg(&root.join("2026-11-18 งานเช้า/IMG_0001.jpg"), 1);
    write_jpeg(&root.join("2026-11-18 งานเช้า/IMG_0002.jpg"), 2);
    write_jpeg(&root.join("2026-11-19 งานบ่าย/IMG_0001.jpg"), 3); // ชื่อชนกับงานเช้า
    lib.import(&root, "child_events", |_| true);
    let dest = lib.tmp.path().join("ส่งออก");
    std::fs::create_dir_all(&dest).unwrap();
    (root, dest)
}

fn run_export(lib: &Lib, selection: Value, dest: &Path) -> (Value, Value) {
    let plan = lib.call("preview_export", json!({ "selection": selection, "destination": dest }));
    assert_eq!(plan["canStart"], true, "{plan}");
    let req = new_id();
    let job = lib.call("start_export", json!({ "planId": plan["planId"], "requestId": req }));
    let again = lib.call("start_export", json!({ "planId": plan["planId"], "requestId": req }));
    assert_eq!(job["id"], again["id"], "กดเริ่มซ้ำได้งานเดิม");
    lib.run_jobs();
    (plan, lib.call("get_export_report", json!({ "jobId": job["id"] })))
}

#[test]
fn t27_export_copies_without_overwriting_and_reports_every_input() {
    let lib = Lib::new();
    let (root, dest) = export_fixture(&lib);
    std::fs::write(dest.join("IMG_0002.jpg"), b"existing file that must survive").unwrap();
    let before = tree_state(&root);

    let ids: Vec<Value> = arr(&lib.query(json!({}))["items"]).iter().map(|i| i["id"].clone()).collect();
    // ต้นฉบับหนึ่งรูปหายก่อนส่งออก
    let gone = root.join("2026-11-19 งานบ่าย/IMG_0001.jpg");
    let parked = lib.tmp.path().join("gone.jpg");
    std::fs::rename(&gone, &parked).unwrap();

    let (plan, report) = run_export(&lib, json!({ "kind": "explicit", "photoIds": ids }), &dest);
    assert_eq!(plan["inputCount"], 3);
    assert_eq!(plan["plannedOutputCount"], 2);
    assert_eq!(plan["unavailableInputs"], 1);
    assert_eq!(plan["renamedCount"], 1);
    assert_eq!(report["inputCount"], 3, "รายงานครบทุกรูปที่เลือก");
    assert_eq!(
        (report["copied"].as_i64(), report["unavailable"].as_i64(), report["failed"].as_i64()),
        (Some(2), Some(1), Some(0))
    );

    assert_eq!(
        std::fs::read(dest.join("IMG_0002.jpg")).unwrap(),
        b"existing file that must survive",
        "ไม่เขียนทับไฟล์ปลายทางเดิม"
    );
    assert_eq!(
        std::fs::read(dest.join("IMG_0002 (2).jpg")).unwrap(),
        std::fs::read(root.join("2026-11-18 งานเช้า/IMG_0002.jpg")).unwrap()
    );
    assert_eq!(
        std::fs::read(dest.join("IMG_0001.jpg")).unwrap(),
        std::fs::read(root.join("2026-11-18 งานเช้า/IMG_0001.jpg")).unwrap(),
        "สำเนา byte ตรงต้นฉบับ"
    );
    let leftovers: Vec<_> = std::fs::read_dir(&dest)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with('.'))
        .collect();
    assert!(leftovers.is_empty(), "ไม่เหลือไฟล์ชั่วคราว: {leftovers:?}");

    std::fs::rename(&parked, &gone).unwrap();
    assert_eq!(tree_state(&root), before, "ต้นฉบับไม่ถูกแก้ ย้าย หรือเปลี่ยนเวลา");

    // ชื่อชนระหว่างสองงานในการส่งออกเดียวกัน: เติมเลขท้าย ไม่ทับกันเอง
    let dest2 = lib.tmp.path().join("ส่งออก2");
    std::fs::create_dir_all(&dest2).unwrap();
    let ids: Vec<Value> = arr(&lib.query(json!({}))["items"]).iter().map(|i| i["id"].clone()).collect();
    let (_, report) = run_export(&lib, json!({ "kind": "explicit", "photoIds": ids }), &dest2);
    assert_eq!(report["copied"], 3);
    let mut out: Vec<String> =
        std::fs::read_dir(&dest2).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    out.sort();
    assert_eq!(out, ["IMG_0001 (2).jpg", "IMG_0001.jpg", "IMG_0002.jpg"]);

    // ปลายทางอยู่ในโฟลเดอร์ที่คลังติดตาม: ไม่ให้เริ่ม
    let inside = root.join("2026-11-18 งานเช้า");
    let plan = lib.call(
        "preview_export",
        json!({ "selection": { "kind": "explicit", "photoIds": [ids[0]] }, "destination": inside }),
    );
    assert_eq!(plan["canStart"], false);
    assert!(plan["blockedReason"].as_str().unwrap().contains("ติดตาม"));
}

#[test]
fn t27c_export_resized_copies_keep_dates_and_leave_originals_alone() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-18 งานย่อ");
    std::fs::create_dir_all(&root).unwrap();
    // กล้องบอกให้หมุน 90° (orientation 6): ภาพจริงเป็นแนวตั้ง 1200×1600
    std::fs::write(root.join("IMG_A.jpg"), jpeg_with_exif(1600, 1200, 6, "2026:11:18 09:15:00")).unwrap();
    write_jpeg(&root.join("IMG_B.jpg"), 2); // 64×48 เล็กกว่าที่ขอ: คัดลอกไฟล์เดิม
    std::fs::write(root.join("scan.png"), {
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(1000, 800, |x, y| image::Rgb([x as u8, y as u8, 90])))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        png
    })
    .unwrap();
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let ids: Vec<Value> = arr(&lib.query(json!({}))["items"]).iter().map(|i| i["id"].clone()).collect();
    let selection = json!({ "kind": "explicit", "photoIds": ids });
    let dest = lib.tmp.path().join("ส่งออกย่อ");
    std::fs::create_dir_all(&dest).unwrap();

    // ค่าที่อยู่นอกช่วงถูกปฏิเสธตั้งแต่ตรวจแผน
    let bad = lib.try_call(
        "preview_export",
        json!({ "selection": selection, "destination": dest, "resize": { "mode": "long_edge", "px": 100 } }),
    );
    assert_eq!(bad.unwrap_err().code, "INVALID_INPUT");

    let plan = lib.call(
        "preview_export",
        json!({ "selection": selection, "destination": dest, "resize": { "mode": "long_edge", "px": 640 } }),
    );
    assert_eq!((plan["plannedOutputCount"].as_i64(), plan["resizedCount"].as_i64()), (Some(3), Some(2)));
    assert_eq!(plan["resize"], json!({ "mode": "long_edge", "px": 640 }));
    assert!(
        arr(&plan["sampleNames"]).iter().any(|s| s["source"] == "scan.png" && s["output"] == "scan.jpg"),
        "สำเนาที่ย่อเป็น JPEG: {plan}"
    );
    let job = lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    assert!(job["title"].as_str().unwrap().contains("ย่อขนาด"));
    lib.run_jobs();
    let report = lib.call("get_export_report", json!({ "jobId": job["id"] }));
    assert_eq!((report["copied"].as_i64(), report["failed"].as_i64()), (Some(3), Some(0)), "{report}");
    assert_eq!(report["resize"]["mode"], "long_edge");
    assert!(report["outputBytes"].as_u64().unwrap() < report["sourceBytes"].as_u64().unwrap());

    // หมุนตั้งตรง ด้านยาว 640 เก็บวันถ่ายไว้ และแอปอื่นไม่หมุนซ้ำ
    let out = std::fs::read(dest.join("IMG_A.jpg")).unwrap();
    let img = image::load_from_memory(&out).unwrap();
    assert_eq!((img.width(), img.height()), (480, 640));
    let exif = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(&out)).unwrap();
    assert_eq!(exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY).unwrap().value.get_uint(0), Some(1));
    assert_eq!(
        exif.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY).unwrap().display_value().to_string(),
        "2026-11-18 09:15:00"
    );
    assert_eq!(
        std::fs::metadata(dest.join("IMG_A.jpg")).unwrap().modified().unwrap(),
        std::fs::metadata(root.join("IMG_A.jpg")).unwrap().modified().unwrap(),
        "เวลาแก้ไขไฟล์เท่าต้นฉบับ"
    );
    assert_eq!(std::fs::read(dest.join("IMG_B.jpg")).unwrap(), std::fs::read(root.join("IMG_B.jpg")).unwrap());
    let scan =
        image::load_from_memory_with_format(&std::fs::read(dest.join("scan.jpg")).unwrap(), image::ImageFormat::Jpeg)
            .unwrap();
    assert_eq!((scan.width(), scan.height()), (640, 512));
    assert_eq!(tree_state(&root), before, "ต้นฉบับไม่ถูกแก้ ย้าย หรือเปลี่ยนเวลา");

    // ขนาดไฟล์ไม่เกินที่ตั้ง: รูปที่ใหญ่กว่าถูกย่อจนพอดี รูปที่เล็กพออยู่แล้วคัดลอกไฟล์เดิม
    let dest2 = lib.tmp.path().join("ส่งออกขนาดไฟล์");
    std::fs::create_dir_all(&dest2).unwrap();
    let limit = 60_000u64;
    let plan = lib.call(
        "preview_export",
        json!({ "selection": selection, "destination": dest2, "resize": { "mode": "max_bytes", "bytes": limit } }),
    );
    let job = lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    let report = lib.call("get_export_report", json!({ "jobId": job["id"] }));
    assert_eq!(report["copied"], 3, "{report}");
    for name in ["IMG_A.jpg", "IMG_B.jpg"] {
        let src = std::fs::metadata(root.join(name)).unwrap().len();
        let out = std::fs::metadata(dest2.join(name)).unwrap().len();
        assert!(out <= limit.max(src) && out <= src, "{name}: {out} (ต้นฉบับ {src})");
    }
    assert_eq!(tree_state(&root), before);
}

fn db_text(lib: &Lib, sql: &str, arg: &str) -> Option<String> {
    let conn = rusqlite::Connection::open(lib.tmp.path().join("data/library.sqlite")).unwrap();
    conn.query_row(sql, [arg], |r| r.get(0)).unwrap()
}

/// ต้นฉบับที่ถูกย้ายไปถังขยะระหว่างเทสต์: ตรวจว่าเป็นไฟล์เดิมทุกไบต์ แล้วลบออกจากถังขยะของเครื่อง
/// (Windows ไม่บอกตำแหน่งในถังขยะ — runner ของ CI ถูกทิ้งหลังจบงานอยู่แล้ว)
fn take_from_trash(lib: &Lib, filename: &str, original: Option<&[u8]>) {
    let trashed =
        db_text(lib, "SELECT trashed_path FROM shrink_items WHERE filename = ?1 AND status = 'shrunk'", filename);
    if cfg!(target_os = "macos") {
        let trashed = trashed.unwrap_or_else(|| panic!("{filename}: ไม่รู้ตำแหน่งในถังขยะ"));
        if let Some(original) = original {
            assert_eq!(std::fs::read(&trashed).unwrap(), original, "{filename}: ต้นฉบับในถังขยะครบทุกไบต์");
        }
        let _ = std::fs::remove_file(&trashed);
    }
}

fn no_temp_files(dir: &Path) -> bool {
    walkdir::WalkDir::new(dir).into_iter().all(|e| !e.unwrap().file_name().to_string_lossy().contains("puri-shrink"))
}

#[test]
fn t27d_shrink_originals_in_place_keeps_faces_names_and_dates() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-20 งานย่อต้นฉบับ");
    std::fs::create_dir_all(&root).unwrap();
    // เซนเซอร์บันทึก 3000×2000 แต่ EXIF บอกให้หมุน 90° → ภาพที่เห็นคือแนวตั้ง 2000×3000
    let original = jpeg_with_exif(3000, 2000, 6, "2026:11:20 08:15:00");
    std::fs::write(root.join("big.jpg"), &original).unwrap();
    image::RgbImage::from_fn(2400, 1600, |x, y| image::Rgb([x as u8, y as u8, 40]))
        .save_with_format(root.join("scan.png"), image::ImageFormat::Png)
        .unwrap();
    write_jpeg(&root.join("small.jpg"), 3);
    lib.import(&root, "single_event", |_| true);
    let mtime = std::fs::metadata(root.join("big.jpg")).unwrap().modified().unwrap();
    let others = ["scan.png", "small.jpg"].map(|name| (name, std::fs::read(root.join(name)).unwrap()));

    // คำตัดสินของผู้ใช้บนรูปที่จะย่อ: ใบหน้าที่วาดเองพร้อมชื่อ
    let big = lib.photo_id("big.jpg");
    let face = lib.label("big.jpg", 0.3, ("name", "คุณกานต์"))["faces"][0].clone();
    let revision = db_text(&lib, "SELECT current_revision_id FROM photos WHERE id = ?1", &big).unwrap();
    let ids: Vec<Value> = arr(&lib.query(json!({}))["items"]).iter().map(|i| i["id"].clone()).collect();
    let selection = json!({ "kind": "explicit", "photoIds": ids });

    // ไม่ยอมย่อต่ำกว่าภาพที่ตัววิเคราะห์ใบหน้าใช้ และต้องเลือกขนาดก่อน
    for resize in [
        json!({ "mode": "long_edge", "px": 1080 }),
        json!({ "mode": "max_bytes", "bytes": 200 * 1024 }),
        json!({ "mode": "original" }),
    ] {
        let err = lib.try_call("preview_shrink", json!({ "selection": selection, "resize": resize })).unwrap_err();
        assert_eq!(err.code, "INVALID_INPUT", "{resize}");
    }

    let plan =
        lib.call("preview_shrink", json!({ "selection": selection, "resize": { "mode": "long_edge", "px": 1600 } }));
    assert_eq!(
        (plan["plannedCount"].as_i64(), plan["alreadySmall"].as_i64(), plan["notJpeg"].as_i64()),
        (Some(1), Some(1), Some(1)),
        "{plan}"
    );
    assert!(plan["estimatedBytes"].as_u64().unwrap() < plan["sourceBytes"].as_u64().unwrap());
    let job = lib.call("start_shrink", json!({ "planId": plan["planId"], "requestId": new_id() }));
    assert_eq!(job["kind"], "shrink");
    lib.run_jobs();
    let report = lib.call("get_shrink_report", json!({ "jobId": job["id"] }));
    assert_eq!(
        (report["shrunk"].as_i64(), report["skipped"].as_i64(), report["failed"].as_i64()),
        (Some(1), Some(2), Some(0)),
        "{report}"
    );
    assert!(report["outputBytes"].as_u64().unwrap() < report["sourceBytes"].as_u64().unwrap());

    // ไฟล์ที่ที่เดิม: หมุนตั้งตรง ด้านยาว 1600 เก็บวันถ่าย เวลาแก้ไขไฟล์เท่าต้นฉบับ
    let out = std::fs::read(root.join("big.jpg")).unwrap();
    let img = image::load_from_memory(&out).unwrap();
    assert_eq!((img.width(), img.height()), (1067, 1600));
    let exif = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(&out)).unwrap();
    assert_eq!(exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY).unwrap().value.get_uint(0), Some(1));
    assert_eq!(
        exif.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY).unwrap().display_value().to_string(),
        "2026-11-20 08:15:00"
    );
    assert_eq!(std::fs::metadata(root.join("big.jpg")).unwrap().modified().unwrap(), mtime);
    for (name, bytes) in &others {
        assert_eq!(&std::fs::read(root.join(name)).unwrap(), bytes, "{name} ไม่ถูกแตะ");
    }
    assert!(no_temp_files(&root));
    take_from_trash(&lib, "big.jpg", Some(&original));

    // คลัง: revision เดิม ใบหน้าเดิม ชื่อเดิม ขนาดใหม่
    assert_eq!(db_text(&lib, "SELECT current_revision_id FROM photos WHERE id = ?1", &big).unwrap(), revision);
    let details = lib.call("get_photo_details", json!({ "photoId": big.clone() }));
    assert_eq!((details["width"].as_i64(), details["height"].as_i64()), (Some(1067), Some(1600)));
    assert_eq!(details["takenAt"], "2026-11-20T08:15:00");
    assert_eq!(details["faces"][0]["id"], face["id"]);
    assert_eq!(details["faces"][0]["bbox"], face["bbox"], "กรอบเป็นสัดส่วนของภาพ จึงตรงตำแหน่งเดิม");
    assert_eq!(lib.filenames(json!({ "text": "คุณกานต์" })), ["big.jpg"]);
    puri_core::api::asset(&lib.app, &format!("face/{}", face["id"].as_str().unwrap())).unwrap();

    // ตรวจรูปใหม่: ไฟล์ที่ย่อไม่ถูกมองเป็นเนื้อหาใหม่ (ไม่สร้าง revision ใหม่ ไม่วิเคราะห์ซ้ำ)
    let event_id = lib.call("list_events", json!({}))[0]["id"].clone();
    lib.call("rescan_event", json!({ "eventId": event_id }));
    lib.run_jobs();
    assert_eq!(lib.count("SELECT COUNT(*) FROM photo_revisions"), 3);
    assert_eq!(db_text(&lib, "SELECT current_revision_id FROM photos WHERE id = ?1", &big).unwrap(), revision);
    assert_eq!(lib.filenames(json!({ "text": "คุณกานต์" })), ["big.jpg"]);

    // ย่อซ้ำ: เล็กพออยู่แล้วทั้งหมด จึงไม่มีอะไรให้เริ่ม
    let again =
        lib.call("preview_shrink", json!({ "selection": selection, "resize": { "mode": "long_edge", "px": 1600 } }));
    assert_eq!(again["plannedCount"], 0);
    assert_eq!(
        lib.try_call("start_shrink", json!({ "planId": again["planId"], "requestId": new_id() })).unwrap_err().code,
        "INVALID_INPUT"
    );
}

#[test]
fn t27e_shrink_interrupted_at_any_step_finishes_or_reverts_on_next_open() {
    use sha2::Digest;
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-20 ปิดกลางคัน");
    std::fs::create_dir_all(&root).unwrap();
    let names = ["a.jpg", "b.jpg", "c.jpg", "d.jpg"];
    for name in names {
        std::fs::write(root.join(name), jpeg_with_exif(2400, 1600, 1, "2026:11:20 09:00:00")).unwrap();
    }
    lib.import(&root, "single_event", |_| true);
    lib.label("a.jpg", 0.4, ("name", "คุณเอ"));
    let ids: Vec<Value> = arr(&lib.query(json!({}))["items"]).iter().map(|i| i["id"].clone()).collect();
    let plan = lib.call(
        "preview_shrink",
        json!({ "selection": { "kind": "explicit", "photoIds": ids }, "resize": { "mode": "long_edge", "px": 1600 } }),
    );
    let job = lib.call("start_shrink", json!({ "planId": plan["planId"], "requestId": new_id() }));

    // จำลองแอปปิดตรงแต่ละขั้น ด้วยไฟล์และสถานะเดียวกับที่งานจริงทิ้งไว้
    let original = std::fs::read(root.join("a.jpg")).unwrap();
    let resized = puri_core::media::export_jpeg(&original, puri_core::media::Fit::LongEdge(1600), None, None).unwrap();
    let sha = puri_core::util::hex(&sha2::Sha256::digest(&resized));
    let (w, h) = image::load_from_memory(&resized).map(|i| (i.width(), i.height())).unwrap();
    let conn = rusqlite::Connection::open(lib.tmp.path().join("data/library.sqlite")).unwrap();
    let mark = |name: &str, status: &str, temp: &Path| {
        conn.execute(
            "UPDATE shrink_items SET status = ?2, temp_path = ?3, new_sha256 = ?4, new_width = ?5, new_height = ?6 WHERE filename = ?1",
            rusqlite::params![name, status, temp.to_string_lossy(), sha, w, h],
        )
        .unwrap();
    };
    let temp = |name: &str| root.join(format!(".puri-shrink-test-{name}.part"));
    let away = lib.tmp.path().join("ถังขยะจำลอง");
    std::fs::create_dir_all(&away).unwrap();
    // a: ต้นฉบับไปถังขยะแล้ว ไฟล์ที่ย่อยังเป็นไฟล์ชั่วคราว
    std::fs::write(temp("a"), &resized).unwrap();
    std::fs::rename(root.join("a.jpg"), away.join("a.jpg")).unwrap();
    mark("a.jpg", "replacing", &temp("a"));
    // b: เขียนไฟล์ที่ย่อแล้ว แต่ต้นฉบับยังไม่ถูกย้าย
    std::fs::write(temp("b"), &resized).unwrap();
    mark("b.jpg", "replacing", &temp("b"));
    // c: วางไฟล์ที่ย่อแทนแล้ว แต่ยังไม่ได้บันทึกในคลัง
    std::fs::rename(root.join("c.jpg"), away.join("c.jpg")).unwrap();
    std::fs::write(root.join("c.jpg"), &resized).unwrap();
    mark("c.jpg", "replacing", &temp("c"));
    // d: ไฟล์ชั่วคราวค้างก่อนถึงขั้นแทนที่
    std::fs::write(temp("d"), &resized).unwrap();
    mark("d.jpg", "planned", &temp("d"));
    drop(conn);

    let lib = lib.reopen();
    let status = |name: &str| db_text(&lib, "SELECT status FROM shrink_items WHERE filename = ?1", name).unwrap();
    assert_eq!(
        (status("a.jpg"), status("b.jpg"), status("c.jpg"), status("d.jpg")),
        ("shrunk".into(), "planned".into(), "shrunk".into(), "planned".into())
    );
    assert!(no_temp_files(&root), "ไม่มีไฟล์ชั่วคราวค้างในโฟลเดอร์ของผู้ใช้");
    for name in ["a.jpg", "c.jpg"] {
        assert_eq!(std::fs::read(root.join(name)).unwrap(), resized);
        let size = lib.count(&format!(
            "SELECT r.size FROM photo_revisions r JOIN photos p ON p.current_revision_id = r.id JOIN photo_locations l ON l.photo_id = p.id WHERE l.filename = '{name}'"
        ));
        assert_eq!(size as usize, resized.len(), "{name}: คลังรู้จักไฟล์ที่ย่อแล้ว");
    }
    assert_eq!(std::fs::read(root.join("b.jpg")).unwrap(), original, "b: ต้นฉบับอยู่ที่เดิม");
    assert_eq!(lib.filenames(json!({ "text": "คุณเอ" })), ["a.jpg"]);

    // งานทำต่อเฉพาะรูปที่ยังไม่เสร็จ
    lib.run_jobs();
    let report = lib.call("get_shrink_report", json!({ "jobId": job["id"] }));
    assert_eq!(
        (report["shrunk"].as_i64(), report["failed"].as_i64(), report["pending"].as_i64()),
        (Some(4), Some(0), Some(0)),
        "{report}"
    );
    take_from_trash(&lib, "b.jpg", Some(&original));
    take_from_trash(&lib, "d.jpg", Some(&original));
    let event_id = lib.call("list_events", json!({}))[0]["id"].clone();
    lib.call("rescan_event", json!({ "eventId": event_id }));
    lib.run_jobs();
    assert_eq!(lib.count("SELECT COUNT(*) FROM photo_revisions"), 4, "ไม่มีรูปถูกมองเป็นเนื้อหาใหม่");
    assert_eq!(lib.filenames(json!({ "text": "คุณเอ" })), ["a.jpg"]);
}

#[test]
fn t27f_export_with_watermark_marks_every_copy_and_never_the_original() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-20 ลายน้ำ");
    std::fs::create_dir_all(&root).unwrap();
    // กล้องสั่งหมุน 90°: ภาพที่เห็นเป็นแนวตั้ง 1200×1600
    std::fs::write(root.join("IMG_A.jpg"), jpeg_with_exif(1600, 1200, 6, "2026:11:20 10:00:00")).unwrap();
    write_jpeg(&root.join("IMG_B.jpg"), 2);
    write_png(&root.join("scan.png"));
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);

    // โลโก้ PNG 400×200: ครึ่งซ้ายน้ำเงินทึบ ครึ่งขวาโปร่งใส · ไฟล์ที่ไม่ใช่รูปถูกปฏิเสธ
    let logo = lib.tmp.path().join("โลโก้วัด.png");
    image::RgbaImage::from_fn(400, 200, |x, _| image::Rgba(if x < 200 { [0, 0, 255, 255] } else { [0, 0, 0, 0] }))
        .save_with_format(&logo, image::ImageFormat::Png)
        .unwrap();
    let junk = lib.tmp.path().join("notes.txt");
    std::fs::write(&junk, "hello").unwrap();
    assert_eq!(lib.try_call("add_watermark", json!({ "path": junk })).unwrap_err().code, "UNSUPPORTED_FORMAT");
    let wm = lib.call("add_watermark", json!({ "path": logo }));
    assert_eq!(
        (wm["name"].as_str(), wm["transparent"].as_bool(), wm["width"].as_i64()),
        (Some("โลโก้วัด"), Some(true), Some(400))
    );
    assert_eq!(arr(&lib.call("list_watermarks", json!({}))).len(), 1);
    let id = wm["id"].as_str().unwrap().to_string();
    let png = puri_core::api::asset(&lib.app, &format!("watermark/{id}")).unwrap();
    assert_eq!((png.mime, image::load_from_memory(&png.bytes).unwrap().width()), ("image/png", 400));

    let ids: Vec<Value> = arr(&lib.query(json!({}))["items"]).iter().map(|i| i["id"].clone()).collect();
    let selection = json!({ "kind": "explicit", "photoIds": ids });
    let spec = |id: &str, scale: u32| json!({ "id": id, "anchor": "bottom_right", "scale": scale, "opacity": 100 });
    let plan_for = |dest: &Path, watermark: Value| {
        std::fs::create_dir_all(dest).unwrap();
        lib.try_call("preview_export", json!({ "selection": selection, "destination": dest, "watermark": watermark }))
    };
    let dest = lib.tmp.path().join("ส่งออกลายน้ำ");
    assert_eq!(plan_for(&dest, spec(&id, 200)).unwrap_err().code, "INVALID_INPUT");
    assert_eq!(plan_for(&dest, spec("ไม่มีจริง", 25)).unwrap_err().code, "NOT_FOUND");

    // ขนาดเดิม + ลายน้ำ: ทุกรูปถูกบันทึกใหม่ (PNG เป็น .jpg) แต่ไม่มีรูปไหนถูกย่อ
    let plan = plan_for(&dest, spec(&id, 25)).unwrap();
    assert_eq!((plan["plannedOutputCount"].as_i64(), plan["resizedCount"].as_i64()), (Some(3), Some(0)), "{plan}");
    assert_eq!(plan["watermark"]["anchor"], "bottom_right");
    assert!(arr(&plan["sampleNames"]).iter().any(|s| s["output"] == "scan.jpg"), "{plan}");
    let job = lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    assert!(job["title"].as_str().unwrap().contains("ลายน้ำ"));
    lib.run_jobs();
    let report = lib.call("get_export_report", json!({ "jobId": job["id"] }));
    assert_eq!((report["copied"].as_i64(), report["failed"].as_i64()), (Some(3), Some(0)), "{report}");
    assert_eq!(report["watermark"]["id"], id.as_str());

    // ขนาดเดิมและตั้งตรง วันถ่ายอยู่ครบ · โลโก้กว้าง 300 (25% ของด้านสั้น 1200) ชิดขวาล่าง ขอบ 36 → กรอบเริ่มที่ (864, 1414)
    let out = std::fs::read(dest.join("IMG_A.jpg")).unwrap();
    let img = image::load_from_memory(&out).unwrap().to_rgb8();
    assert_eq!(img.dimensions(), (1200, 1600));
    let far = |p: [u8; 3], q: [u8; 3]| p.iter().zip(q).map(|(a, b)| a.abs_diff(b)).max().unwrap();
    assert!(far(img.get_pixel(900, 1489).0, [0, 0, 255]) <= 20, "ส่วนทึบของโลโก้: {:?}", img.get_pixel(900, 1489));
    assert!(far(img.get_pixel(1100, 1489).0, [0, 0, 255]) > 50, "ส่วนโปร่งใสเห็นรูปเดิม");
    let exif = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(&out)).unwrap();
    assert_eq!(exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY).unwrap().value.get_uint(0), Some(1));
    assert!(exif.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY).is_some());
    assert_eq!(image::load_from_memory(&std::fs::read(dest.join("IMG_B.jpg")).unwrap()).unwrap().width(), 64);
    assert_eq!(tree_state(&root), before, "ต้นฉบับไม่ถูกแตะ");

    // ลบลายน้ำหลังตรวจแผน: เริ่มงานไม่ได้ · ลบหลังเริ่มงาน: งานหยุดรอพร้อมเหตุผล ไม่ส่งออกสำเนาที่ไม่มีลายน้ำแทน
    let stale = plan_for(&lib.tmp.path().join("ส่งออก2"), spec(&id, 25)).unwrap();
    assert_eq!(arr(&lib.call("delete_watermark", json!({ "id": id }))).len(), 0);
    let err = lib.try_call("start_export", json!({ "planId": stale["planId"], "requestId": new_id() })).unwrap_err();
    assert_eq!(err.code, "NOT_FOUND");
    let id2 = lib.call("add_watermark", json!({ "path": logo }))["id"].as_str().unwrap().to_string();
    let dest3 = lib.tmp.path().join("ส่งออก3");
    let plan = plan_for(&dest3, spec(&id2, 25)).unwrap();
    let job = lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.call("delete_watermark", json!({ "id": id2 }));
    lib.run_jobs();
    let job = lib.call("get_job", json!({ "jobId": job["id"] }));
    assert_eq!(job["state"], "blocked", "{job}");
    assert!(job["blockedReason"].as_str().unwrap().contains("ลายน้ำ"));
    assert_eq!(std::fs::read_dir(&dest3).unwrap().count(), 0);
}

#[test]
fn edit_crop_and_rotate_keep_faces_names_and_the_original_file() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-21 แต่งภาพ");
    std::fs::create_dir_all(&root).unwrap();
    // ภาพ 400×300 (EXIF ไม่หมุน) วันถ่ายอยู่ใน EXIF
    std::fs::write(root.join("group.jpg"), jpeg_with_exif(400, 300, 1, "2026:11:21 09:00:00")).unwrap();
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let id = lib.photo_id("group.jpg");
    // ใบหน้าซ้ายและขวา พร้อมชื่อ
    let left = lib.call(
        "create_manual_face",
        json!({ "requestId": new_id(), "photoId": id, "bbox": { "x": 0.1, "y": 0.2, "w": 0.1, "h": 0.2 }, "newPersonName": "คุณซ้าย" }),
    )["faces"][0]["id"]
        .clone();
    lib.call(
        "create_manual_face",
        json!({ "requestId": new_id(), "photoId": id, "bbox": { "x": 0.7, "y": 0.2, "w": 0.1, "h": 0.2 }, "newPersonName": "คุณขวา" }),
    );
    let face_of = |details: &Value, name: &str| {
        arr(&details["faces"]).iter().find(|f| f["person"]["displayName"] == name).unwrap().clone()
    };

    // ค่าที่ผิดถูกปฏิเสธ
    for bad in [
        json!({ "rotate": 45 }),
        json!({ "straighten": 60.0 }),
        json!({ "crop": { "x": 0.5, "y": 0.0, "w": 0.8, "h": 1.0 } }),
    ] {
        assert_eq!(
            lib.try_call("save_photo_edit", json!({ "photoId": id, "settings": bad })).unwrap_err().code,
            "INVALID_INPUT"
        );
    }

    // หมุนตามเข็ม 90° แล้วตัดครึ่งล่างทิ้ง: ภาพที่แต่งเป็น 300×200 · ใบหน้าซ้ายเดิมย้ายไปอยู่ขวาบน
    let settings = json!({ "rotate": 90, "straighten": 0.0, "crop": { "x": 0.0, "y": 0.0, "w": 1.0, "h": 0.5 } });
    let details = lib.call("save_photo_edit", json!({ "photoId": id, "settings": settings }));
    assert_eq!((details["edit"]["width"].as_i64(), details["edit"]["height"].as_i64()), (Some(300), Some(200)));
    assert!(details["editId"].is_string());
    let l = face_of(&details, "คุณซ้าย");
    assert_eq!(l["id"], left, "ใบหน้าเดิม ไม่ใช่ใบใหม่");
    assert_eq!(l["outsideCrop"], false);
    let close = |v: &Value, want: f64| (v.as_f64().unwrap() - want).abs() < 1e-6;
    // (0.1, 0.2)–(0.2, 0.4) บนภาพเดิม → หมุน 90°: x = 1−0.4 … 1−0.2, y = 0.1 … 0.2 → ตัดครึ่งบน: y × 2
    assert!(
        close(&l["bbox"]["x"], 0.6)
            && close(&l["bbox"]["w"], 0.2)
            && close(&l["bbox"]["y"], 0.2)
            && close(&l["bbox"]["h"], 0.2),
        "{l}"
    );
    assert_eq!(face_of(&details, "คุณขวา")["outsideCrop"], true, "ใบหน้าขวาอยู่ครึ่งที่ตัดทิ้ง");
    assert_eq!(lib.filenames(json!({ "text": "คุณขวา" })), ["group.jpg"], "ไม่แตะไฟล์: ชื่อและการค้นหายังอยู่ครบ");

    // ภาพที่แสดงเป็นภาพที่แต่ง · ต้นฉบับยังเปิดได้สำหรับหน้าแต่งภาพ
    let dims = |kind: &str| {
        let a = puri_core::api::asset(&lib.app, &format!("{kind}/{id}")).unwrap();
        let img = image::load_from_memory(&a.bytes).unwrap();
        (img.width(), img.height())
    };
    assert_eq!(dims("photo"), (300, 200));
    assert_eq!(dims("thumb"), (300, 200));
    assert_eq!(dims("original"), (400, 300));

    // วาดกรอบบนภาพที่แต่ง: เก็บเป็นพิกัดบนภาพเดิม และแสดงกลับตรงที่วาด
    let drawn = lib.call(
        "create_manual_face",
        json!({ "requestId": new_id(), "photoId": id, "bbox": { "x": 0.1, "y": 0.5, "w": 0.2, "h": 0.3 }, "newPersonName": "คุณใหม่" }),
    );
    let shown = arr(&drawn["faces"]).iter().find(|f| f["person"]["displayName"] == "คุณใหม่").unwrap().clone();
    assert!(
        close(&shown["bbox"]["x"], 0.1) && close(&shown["bbox"]["y"], 0.5) && close(&shown["bbox"]["w"], 0.2),
        "{shown}"
    );
    let conn = rusqlite::Connection::open(lib.tmp.path().join("data/library.sqlite")).unwrap();
    let stored: (f64, f64) = conn
        .query_row("SELECT bbox_x, bbox_y FROM faces WHERE id = ?1", [shown["id"].as_str().unwrap()], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    // บนภาพที่แต่ง (0.1, 0.5) = บนภาพหลังหมุน (0.1, 0.25)–(0.3, 0.4) → ภาพเดิม x = 0.25, y = 1−0.3 = 0.7
    assert!((stored.0 - 0.25).abs() < 1e-6 && (stored.1 - 0.7).abs() < 1e-6, "{stored:?}");

    // ส่งออก: ได้ภาพที่แต่งเต็มความละเอียด พร้อมวันถ่าย
    let dest = lib.tmp.path().join("ส่งออกที่แต่ง");
    std::fs::create_dir_all(&dest).unwrap();
    let plan = lib
        .call("preview_export", json!({ "selection": { "kind": "explicit", "photoIds": [id] }, "destination": dest }));
    lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    let out = std::fs::read(dest.join("group.jpg")).unwrap();
    let img = image::load_from_memory(&out).unwrap();
    assert_eq!((img.width(), img.height()), (300, 200));
    let exif = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(&out)).unwrap();
    assert!(exif.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY).is_some());

    // กลับเป็นต้นฉบับ: กรอบเดิม ภาพเดิม · ไฟล์ต้นฉบับไม่เคยถูกแตะ
    let details = lib.call("reset_photo_edit", json!({ "photoId": id }));
    assert!(details["edit"].is_null() && details["editId"].is_null());
    let l = face_of(&details, "คุณซ้าย");
    assert!(close(&l["bbox"]["x"], 0.1) && close(&l["bbox"]["y"], 0.2));
    assert_eq!(dims("photo"), (400, 300));
    assert_eq!(tree_state(&root), before, "แต่งภาพไม่แตะไฟล์ต้นฉบับ");
}

/// ฉากทดสอบของการคัด: ลายตารางหมากรุก + วงกลม เลื่อนได้ (`shift`) เบลอได้ (`blur`) · `hue` เปลี่ยนสีทั้งฉาก
fn cull_scene(shift: u32, blur: f32, hue: u8) -> Vec<u8> {
    let img = image::RgbImage::from_fn(640, 480, |x, y| {
        let check = ((x + shift) / 40 + y / 40).is_multiple_of(2);
        let (dx, dy) = (x as f32 - 320.0 - shift as f32, y as f32 - 240.0);
        let v: u8 = if dx * dx + dy * dy < 100.0 * 100.0 {
            230
        } else if check {
            170
        } else {
            50
        };
        image::Rgb([v, v.saturating_sub(hue), (v / 2).saturating_add(hue)])
    });
    let img = if blur > 0.0 { image::imageops::blur(&img, blur) } else { img };
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode_image(&img).unwrap();
    out.into_inner()
}

#[test]
fn ai_cull_keeps_the_best_of_each_burst_and_never_touches_the_users_own_picks() {
    // AI ช่วยคัดภาพ (DECISIONS ข้อ 37): วัดในงานเบื้องหลัง · ระดับ 1–5 · ไม่แตะการคัดของผู้ใช้ · ไฟล์ไม่ถูกแตะ
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-22 ปล่อยปลา");
    std::fs::create_dir_all(&root).unwrap();
    let shots = [
        // ช่วง A: กดถ่ายต่อกัน 3 ใบ ใบกลางคมที่สุด
        ("a1.jpg", cull_scene(0, 1.6, 0), "2026:11:22 10:00:00"),
        ("a2.jpg", cull_scene(3, 0.0, 0), "2026:11:22 10:00:01"),
        ("a3.jpg", cull_scene(6, 1.2, 0), "2026:11:22 10:00:02"),
        // ฉาก B ใบเดียว
        ("b.jpg", cull_scene(120, 0.0, 90), "2026:11:22 10:05:00"),
        // ฉาก C เบลอมากใบเดียว · ฉาก D คมใบเดียว
        ("c.jpg", cull_scene(200, 9.0, 40), "2026:11:22 10:10:00"),
        ("d.jpg", cull_scene(260, 0.0, 120), "2026:11:22 10:12:00"),
        // ช่วง E: ผู้ใช้เลือกใบแรกไว้เอง (แม้ใบที่สองคมกว่า)
        ("e1.jpg", cull_scene(330, 1.0, 60), "2026:11:22 10:20:00"),
        ("e2.jpg", cull_scene(333, 0.0, 60), "2026:11:22 10:20:01"),
    ];
    for (name, jpeg, time) in &shots {
        std::fs::write(root.join(name), common::add_exif(jpeg, 1, time)).unwrap();
    }
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let id = |name: &str| lib.photo_id(name);
    let event = lib.query(json!({}))["items"][0]["eventId"].as_str().unwrap().to_string();
    lib.call(
        "set_photo_flags",
        json!({ "selection": { "kind": "explicit", "photoIds": [id("e1.jpg")] }, "flag": "pick" }),
    );

    // ยังไม่ได้วัด → เริ่มงานวัด (งานเดียวต่อกิจกรรม) → วัดครบ
    let status = lib.call("get_cull_status", json!({ "eventId": event }));
    assert_eq!(
        (status["total"].as_i64(), status["measured"].as_i64(), status["userFlagged"].as_i64()),
        (Some(8), Some(0), Some(1))
    );
    let job = lib.call("start_cull_analysis", json!({ "eventId": event }));
    assert_eq!((job["kind"].as_str(), job["counts"]["total"].as_i64()), (Some("cull"), Some(8)));
    assert_eq!(lib.call("start_cull_analysis", json!({ "eventId": event }))["id"], job["id"], "ไม่สร้างงานซ้ำ");
    lib.run_jobs();
    let status = lib.call("get_cull_status", json!({ "eventId": event }));
    assert_eq!((status["measured"].as_i64(), status["job"].clone()), (Some(8), Value::Null));
    assert_eq!(lib.call("start_cull_analysis", json!({ "eventId": event })), Value::Null, "วัดครบแล้วไม่มีงาน");

    // ดูผลก่อนใช้: ทุกระดับบอกจำนวน · ระดับเข้มขึ้นเก็บไม่มากขึ้น
    let preview = lib.call("preview_cull", json!({ "eventId": event, "level": 2 }));
    let keeps: Vec<i64> = arr(&preview["levels"]).iter().map(|l| l["keep"].as_i64().unwrap()).collect();
    assert_eq!(keeps.len(), 5);
    assert!(keeps.windows(2).all(|w| w[0] >= w[1]), "{keeps:?}");
    assert_eq!(preview["userFlagged"], 1);
    let decision = |name: &str| {
        arr(&preview["decisions"]).iter().find(|d| d["photoId"] == id(name).as_str()).cloned().unwrap_or(Value::Null)
    };
    assert_eq!(decision("a2.jpg")["reason"], json!({ "kind": "best" }));
    assert_eq!(decision("a1.jpg")["reason"], json!({ "kind": "duplicate", "of": id("a2.jpg") }));
    assert_eq!(decision("c.jpg")["reason"], json!({ "kind": "blur" }));
    assert_eq!(
        decision("e2.jpg")["reason"],
        json!({ "kind": "duplicate", "of": id("e1.jpg") }),
        "ใบที่ผู้ใช้เลือกเป็นตัวแทนของช่วง"
    );
    assert_eq!(decision("e1.jpg"), Value::Null, "ไม่แตะรูปที่ผู้ใช้คัดเอง");
    assert_eq!(preview["filenames"].as_object().unwrap().len(), 8);
    assert_eq!(preview["filenames"][id("e1.jpg")], "e1.jpg", "มีชื่อไฟล์ของรูปที่ผู้ใช้คัดเองด้วย");

    // ใช้ผล → เลือก a2 b d · ไม่เอา a1 a3 c e2 · e1 ยังเป็นของผู้ใช้
    let applied = lib.call("apply_cull", json!({ "eventId": event, "level": 2 }));
    assert_eq!(
        (applied["picked"].as_i64(), applied["rejected"].as_i64(), applied["updated"].as_i64()),
        (Some(3), Some(4), Some(7))
    );
    let names = |filter: &str| lib.filenames(json!({ "flagFilter": filter }));
    assert_eq!(names("picked"), ["a2.jpg", "b.jpg", "d.jpg", "e1.jpg"]);
    assert_eq!(names("rejected"), ["a1.jpg", "a3.jpg", "c.jpg", "e2.jpg"]);
    let items = lib.query(json!({}));
    let item = |name: &str| arr(&items["items"]).iter().find(|i| i["filename"] == name).unwrap().clone();
    assert_eq!(item("a1.jpg")["flagAi"], json!({ "reason": "duplicate", "of": id("a2.jpg") }));
    assert_eq!(item("a2.jpg")["flagAi"], json!({ "reason": "best", "of": null }));
    assert!(item("e1.jpg").get("flagAi").is_none(), "การคัดของผู้ใช้ไม่มีป้าย AI");
    assert_eq!(lib.call("apply_cull", json!({ "eventId": event, "level": 2 }))["updated"], 0, "ใช้ซ้ำไม่เปลี่ยนอะไร");

    // ผู้ใช้เปลี่ยนใจกับรูปที่ AI คัด → เป็นของผู้ใช้ · ปรับระดับใหม่ AI ไม่แตะรูปนั้น
    lib.call(
        "set_photo_flags",
        json!({ "selection": { "kind": "explicit", "photoIds": [id("a1.jpg")] }, "flag": "pick" }),
    );
    assert!(lib.query(json!({}))["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["filename"] == "a1.jpg" && i["flag"] == "pick" && i.get("flagAi").is_none()));
    lib.call("apply_cull", json!({ "eventId": event, "level": 5 }));
    assert!(names("picked").contains(&"a1.jpg".to_string()));
    let status = lib.call("get_cull_status", json!({ "eventId": event }));
    assert_eq!(status["userFlagged"], 2);

    // ล้างการคัดของ AI: การคัดของผู้ใช้อยู่ครบ
    let cleared = lib.call("clear_ai_picks", json!({ "eventId": event }));
    assert_eq!(cleared["cleared"].as_i64(), Some(6));
    assert_eq!(names("picked"), ["a1.jpg", "e1.jpg"]);
    assert!(names("rejected").is_empty());

    // ผู้ใช้กดเปลี่ยนในหน้าต่างก่อนใช้ผล: เก็บ a3 เพิ่ม ไม่เอา b → เป็นของผู้ใช้ ปรับระดับใหม่หรือล้างของ AI ก็ยังอยู่
    let applied = lib.call(
        "apply_cull",
        json!({ "eventId": event, "level": 2, "keep": [id("a3.jpg"), "ไม่มีรูปนี้"], "drop": [id("b.jpg")] }),
    );
    assert_eq!((applied["picked"].as_i64(), applied["rejected"].as_i64()), (Some(2), Some(4)), "{applied}");
    assert_eq!(names("picked"), ["a1.jpg", "a3.jpg", "d.jpg", "e1.jpg"]);
    assert_eq!(names("rejected"), ["a2.jpg", "b.jpg", "c.jpg", "e2.jpg"]);
    lib.call("apply_cull", json!({ "eventId": event, "level": 5 }));
    lib.call("clear_ai_picks", json!({ "eventId": event }));
    assert_eq!(names("picked"), ["a1.jpg", "a3.jpg", "e1.jpg"]);
    assert_eq!(names("rejected"), ["b.jpg"]);
    let both = json!({ "eventId": event, "level": 2, "keep": [id("d.jpg")], "drop": [id("d.jpg")] });
    assert_eq!(lib.try_call("apply_cull", both).unwrap_err().code, "INVALID_INPUT");
    assert_eq!(names("rejected"), ["b.jpg"], "คำสั่งที่ผิดไม่บันทึกอะไร");
    assert_eq!(tree_state(&root), before, "ไฟล์ต้นฉบับไม่ถูกแตะ");

    // ค่าที่ผิด
    assert_eq!(lib.try_call("start_cull_analysis", json!({ "eventId": "nope" })).unwrap_err().code, "NOT_FOUND");
}

/// [`cull_scene`] ที่มีจุดสีน้ำเงินตรงกลางกรอบใบหน้าจำลอง = ตาหลับ (`common::FakeEyes`)
fn eyes_scene(shift: u32, blur: f32, shut: bool) -> Vec<u8> {
    let mut img = image::load_from_memory(&cull_scene(shift, blur, 0)).unwrap().to_rgb8();
    if shut {
        for (x, y) in (262..282).flat_map(|x| (182..202).map(move |y| (x, y))) {
            img.put_pixel(x, y, image::Rgb([20, 60, 250]));
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95).encode_image(&img).unwrap();
    out.into_inner()
}

#[test]
fn ai_cull_prefers_open_eyes_once_the_eye_model_is_installed() {
    // ตาหลับ (DECISIONS ข้อ 37): ตัวดูตาเป็นตัวเสริม · ติดตั้งทีหลังแล้วดูตาของรูปที่วัดไว้ก่อนด้วย · เทียบในช่วงเดียวกันเท่านั้น
    let lib = Lib::with_ai_and_eyes();
    lib.install_model();
    let root = lib.photos().join("2027-01-01 ปีใหม่");
    std::fs::create_dir_all(&root).unwrap();
    for (name, jpeg, time) in [
        // ใบแรกคมกว่าแต่ตาหลับ
        ("a1.jpg", eyes_scene(0, 0.0, true), "2027:01:01 10:00:00"),
        ("a2.jpg", eyes_scene(3, 0.5, false), "2027:01:01 10:00:01"),
        // ใบเดี่ยวตาหลับ: ไม่มีใบอื่นให้เทียบ
        ("b.jpg", eyes_scene(70, 0.0, true), "2027:01:01 11:00:00"),
    ] {
        std::fs::write(root.join(name), common::add_exif(&jpeg, 1, time)).unwrap();
    }
    lib.import(&root, "single_event", |_| true);
    lib.run_jobs();
    let before = tree_state(&root);
    let id = |name: &str| lib.photo_id(name);
    let event = lib.query(json!({}))["items"][0]["eventId"].as_str().unwrap().to_string();
    let status = || lib.call("get_cull_status", json!({ "eventId": event }));
    let measure = || {
        let job = lib.call("start_cull_analysis", json!({ "eventId": event }));
        lib.run_jobs();
        job["counts"]["total"].as_i64()
    };
    let reasons = || {
        let p = lib.call("preview_cull", json!({ "eventId": event, "level": 2 }));
        ["a1.jpg", "a2.jpg", "b.jpg"].map(|n| {
            arr(&p["decisions"])
                .iter()
                .find(|d| d["photoId"] == id(n).as_str())
                .map_or(Value::Null, |d| d["reason"].clone())
        })
    };

    // ยังไม่มีตัวดูตา: คัดจากความคมเหมือนเดิม
    assert_eq!(measure(), Some(3));
    let s = status();
    assert_eq!((s["withFaces"].as_i64(), s["eyes"]["state"].as_str()), (Some(3), Some("not_installed")), "{s}");
    assert_eq!(s["measured"], 3);
    let best = json!({ "kind": "best" });
    assert_eq!(reasons(), [best.clone(), json!({ "kind": "duplicate", "of": id("a1.jpg") }), best.clone()]);

    // ติดตั้งตัวดูตาตัวเดียว (ไม่พาตัวแยกตัวคนมาด้วย) → รูปที่วัดไว้แล้วต้องดูตาเพิ่ม → ใบที่ลืมตาชนะ
    lib.call("install_subject_model", json!({ "eyes": true }));
    lib.run_jobs();
    assert_eq!(lib.call("get_subject_status", json!({}))["state"], "not_installed");
    let s = status();
    assert_eq!((s["eyes"]["state"].as_str(), s["measured"].as_i64()), (Some("ready"), Some(0)), "{s}");
    assert_eq!(measure(), Some(3));
    assert_eq!(status()["measured"], 3);
    assert_eq!(lib.call("start_cull_analysis", json!({ "eventId": event })), Value::Null, "ดูตาครบแล้วไม่มีงาน");
    assert_eq!(reasons(), [json!({ "kind": "eyes", "of": id("a2.jpg") }), best.clone(), best]);
    let preview = lib.call("preview_cull", json!({ "eventId": event, "level": 2 }));
    let level = &preview["levels"][1];
    assert_eq!(
        (level["keep"].as_i64(), level["duplicates"].as_i64(), level["eyesShut"].as_i64()),
        (Some(2), Some(0), Some(1))
    );

    // ใช้ผล: เหตุผลติดไปกับรูป · ผู้ใช้เลือกใบที่ตาหลับเองได้ AI ไม่แตะอีก
    lib.call("apply_cull", json!({ "eventId": event, "level": 2 }));
    let ai = |name: &str| {
        arr(&lib.query(json!({}))["items"]).iter().find(|i| i["filename"] == name).unwrap()["flagAi"].clone()
    };
    assert_eq!(ai("a1.jpg"), json!({ "reason": "eyes", "of": id("a2.jpg") }));
    lib.call(
        "set_photo_flags",
        json!({ "selection": { "kind": "explicit", "photoIds": [id("a1.jpg")] }, "flag": "pick" }),
    );
    lib.call("apply_cull", json!({ "eventId": event, "level": 2 }));
    assert_eq!(lib.filenames(json!({ "flagFilter": "picked" })), ["a1.jpg", "b.jpg"]);
    assert_eq!(tree_state(&root), before, "ไฟล์ต้นฉบับไม่ถูกแตะ");
}

#[test]
fn a_v13_library_keeps_every_pick_when_upgraded_to_v14() {
    // v14 สร้างตารางการคัดใหม่ (เพิ่มเหตุผล eyes): การคัดของผู้ใช้และของ AI ต้องอยู่ครบทุกช่อง และผลวัดเดิมยังใช้ได้
    let lib = Lib::new();
    let root = lib.photos().join("2026-12-31 ก่อนอัปเกรด");
    std::fs::create_dir_all(&root).unwrap();
    for (name, shift, blur) in [("a1.jpg", 0, 1.5), ("a2.jpg", 3, 0.0), ("b.jpg", 200, 0.0), ("c.jpg", 260, 9.0)] {
        let time = if name.starts_with('a') { "2026:12:31 10:00:00" } else { "2026:12:31 11:00:00" };
        std::fs::write(root.join(name), common::add_exif(&cull_scene(shift, blur, 0), 1, time)).unwrap();
    }
    lib.import(&root, "single_event", |_| true);
    let event = lib.query(json!({}))["items"][0]["eventId"].as_str().unwrap().to_string();
    lib.call(
        "set_photo_flags",
        json!({ "selection": { "kind": "explicit", "photoIds": [lib.photo_id("b.jpg")] }, "flag": "reject" }),
    );
    lib.call("start_cull_analysis", json!({ "eventId": event }));
    lib.run_jobs();
    lib.call("apply_cull", json!({ "eventId": event, "level": 2 }));
    let dump = |base: &std::path::Path| -> Vec<String> {
        rusqlite::Connection::open(base.join("data/library.sqlite"))
            .unwrap()
            .prepare(
                "SELECT json_array(photo_id, flag, updated_at, source, reason, reason_photo_id) FROM photo_picks ORDER BY photo_id",
            )
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    let before = dump(lib.tmp.path());
    assert_eq!(before.len(), 4, "{before:?}");

    let lib = lib.reopen_after(|base| {
        let conn = rusqlite::Connection::open(base.join("data/library.sqlite")).unwrap();
        conn.execute_batch(common::BACK_TO_V14).unwrap();
        conn.execute_batch(
            "ALTER TABLE photo_quality DROP COLUMN eyes; ALTER TABLE photo_quality DROP COLUMN eyes_version;
             CREATE TABLE old (
               photo_id TEXT PRIMARY KEY REFERENCES photos(id) ON DELETE CASCADE,
               flag TEXT NOT NULL CHECK (flag IN ('pick', 'reject')), updated_at TEXT NOT NULL,
               source TEXT NOT NULL DEFAULT 'user' CHECK (source IN ('user', 'ai')),
               reason TEXT CHECK (reason IN ('best', 'blur', 'duplicate')), reason_photo_id TEXT);
             INSERT INTO old SELECT photo_id, flag, updated_at, source, reason, reason_photo_id FROM photo_picks;
             DROP TABLE photo_picks; ALTER TABLE old RENAME TO photo_picks; PRAGMA user_version = 13;",
        )
        .unwrap();
    });
    assert_eq!(lib.call("get_capabilities", json!({}))["schemaVersion"], 15);
    assert_eq!(dump(lib.tmp.path()), before);
    let status = lib.call("get_cull_status", json!({ "eventId": event }));
    assert_eq!((status["measured"].as_i64(), status["userFlagged"].as_i64()), (Some(4), Some(1)), "ไม่ต้องวัดใหม่");
    assert_eq!(lib.call("apply_cull", json!({ "eventId": event, "level": 2 }))["updated"], 0, "ผลการคัดเท่าเดิม");
    assert_eq!(lib.call("get_backup_status", json!({}))["automatic"][0]["schemaVersion"], 13, "สำรองคลังเดิมไว้ก่อน");
}

#[test]
fn pick_and_reject_filter_count_and_select_without_touching_files() {
    // คัดก่อนแต่ง (DECISIONS ข้อ 33): เลือก/ไม่เอาแบบ Lightroom เป็นข้อมูลของคลัง ไฟล์ไม่ถูกแตะ
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-21 คัดก่อนแต่ง");
    std::fs::create_dir_all(&root).unwrap();
    for name in ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg"] {
        std::fs::write(root.join(name), jpeg_with_exif(400, 300, 1, "2026:11:21 09:00:00")).unwrap();
    }
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let id = |name: &str| lib.photo_id(name);
    let flag = |names: &[&str], flag: Value| {
        let ids: Vec<String> = names.iter().map(|n| id(n)).collect();
        lib.call("set_photo_flags", json!({ "selection": { "kind": "explicit", "photoIds": ids }, "flag": flag }))
            ["updated"]
            .as_i64()
            .unwrap()
    };
    assert_eq!(flag(&["a.jpg", "b.jpg"], json!("pick")), 2);
    assert_eq!(flag(&["c.jpg"], json!("reject")), 1);
    assert_eq!(flag(&["a.jpg"], json!("pick")), 0, "ค่าเดิมไม่นับว่าเปลี่ยน");

    let names = |filter: &str| lib.filenames(json!({ "flagFilter": filter }));
    assert_eq!(names("picked"), ["a.jpg", "b.jpg"]);
    assert_eq!(names("unflagged"), ["d.jpg", "e.jpg"]);
    assert_eq!(names("rejected"), ["c.jpg"]);
    let all = lib.query(json!({}));
    assert_eq!((all["coverage"]["picked"].as_i64(), all["coverage"]["rejected"].as_i64()), (Some(2), Some(1)));
    let flag_of = |name: &str| arr(&all["items"]).iter().find(|i| i["filename"] == name).unwrap()["flag"].clone();
    assert_eq!((flag_of("a.jpg"), flag_of("c.jpg"), flag_of("d.jpg")), (json!("pick"), json!("reject"), Value::Null));

    // แต่งเฉพาะรูปที่เลือก: ตัวกรองการคัดใช้ร่วมกับตัวกรองการแต่ง · ตัวเลขของขอบเขตนับก่อนกรอง
    lib.call("save_photo_edit", json!({ "photoId": id("b.jpg"), "settings": { "rotate": 90 } }));
    let left = lib.query(json!({ "flagFilter": "picked", "editFilter": "unedited" }));
    assert_eq!((names_in(&left), left["total"].as_i64()), (vec!["a.jpg".to_string()], Some(1)));
    assert_eq!((left["coverage"]["eligiblePhotos"].as_i64(), left["coverage"]["picked"].as_i64()), (Some(5), Some(2)));

    // เลือกผลทั้งหมดขณะกรอง แล้วคัดทั้งชุด (ผ่าน snapshot)
    let snapshot = lib.call(
        "create_selection",
        json!({ "personIds": [], "personMode": "all", "eventIds": [], "faceFilter": "any", "sort": "filename", "limit": 10, "flagFilter": "unflagged" }),
    );
    assert_eq!(snapshot["count"], 2);
    let flagged = lib.call(
        "set_photo_flags",
        json!({ "selection": { "kind": "snapshot", "selectionToken": snapshot["selectionToken"] }, "flag": "reject" }),
    );
    assert_eq!(flagged["updated"], 2);
    assert_eq!(names("rejected"), ["c.jpg", "d.jpg", "e.jpg"]);

    // เปลี่ยนใจ: ไม่เอา → เลือก · ล้างกลับเป็นยังไม่คัด
    assert_eq!(flag(&["c.jpg"], json!("pick")), 1);
    assert_eq!(flag(&["a.jpg"], Value::Null), 1);
    assert_eq!(names("picked"), ["b.jpg", "c.jpg"]);
    assert_eq!(names("unflagged"), ["a.jpg"]);

    // ค่าที่ผิดถูกปฏิเสธ
    let bad = |args: Value| lib.try_call("set_photo_flags", args).unwrap_err().code;
    assert_eq!(
        bad(json!({ "selection": { "kind": "explicit", "photoIds": [id("a.jpg")] }, "flag": "maybe" })),
        "INVALID_INPUT"
    );
    assert_eq!(bad(json!({ "selection": { "kind": "explicit", "photoIds": [] }, "flag": "pick" })), "INVALID_INPUT");
    assert_eq!(
        lib.try_call("query_photos", json!({ "personIds": [], "personMode": "all", "eventIds": [], "faceFilter": "any", "sort": "filename", "limit": 10, "flagFilter": "best" }))
            .unwrap_err()
            .code,
        "INVALID_INPUT"
    );
    assert_eq!(tree_state(&root), before, "คัดรูป (รวม \"ไม่เอา\") ไม่แตะไฟล์");
}

fn names_in(page: &Value) -> Vec<String> {
    arr(&page["items"]).iter().map(|i| i["filename"].as_str().unwrap().to_string()).collect()
}

#[test]
fn edit_filter_lists_what_is_left_to_edit_for_a_person_and_counts_progress() {
    // แต่งตามคน (DECISIONS ข้อ 32): รูปของคนนี้ที่ยังไม่แต่ง · แต่งแล้ว X จาก Y · เลือกผลทั้งหมดได้เฉพาะที่กรองอยู่
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-21 แต่งตามคน");
    std::fs::create_dir_all(&root).unwrap();
    for name in ["a.jpg", "b.jpg", "c.jpg", "d.jpg"] {
        std::fs::write(root.join(name), jpeg_with_exif(400, 300, 1, "2026:11:21 09:00:00")).unwrap();
    }
    lib.import(&root, "single_event", |_| true);
    let id = |name: &str| lib.photo_id(name);
    let person = lib.call(
        "create_manual_face",
        json!({ "requestId": new_id(), "photoId": id("a.jpg"), "bbox": { "x": 0.1, "y": 0.2, "w": 0.1, "h": 0.2 }, "newPersonName": "คุณสำคัญ" }),
    )["faces"][0]["person"]["id"]
        .clone();
    for name in ["b.jpg", "c.jpg"] {
        lib.call(
            "create_manual_face",
            json!({ "requestId": new_id(), "photoId": id(name), "bbox": { "x": 0.1, "y": 0.2, "w": 0.1, "h": 0.2 }, "personId": person }),
        );
    }
    // b แต่งแล้ว · d (ไม่มีคนนี้) แต่งแล้ว · บันทึกค่าที่เท่ากับไม่ได้แต่งของ c ไม่นับว่าแต่ง
    lib.call("save_photo_edit", json!({ "photoId": id("b.jpg"), "settings": { "rotate": 90 } }));
    lib.call("save_photo_edit", json!({ "photoId": id("d.jpg"), "settings": { "rotate": 180 } }));
    assert!(lib.call("save_photo_edit", json!({ "photoId": id("c.jpg"), "settings": {} }))["editId"].is_null());

    let of_person = |filter: &str| lib.query(json!({ "personIds": [person], "editFilter": filter }));
    let names_of = |page: &Value| {
        arr(&page["items"]).iter().map(|i| i["filename"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    let left = of_person("unedited");
    assert_eq!(names_of(&left), ["a.jpg", "c.jpg"]);
    assert_eq!(left["total"], 2, "จำนวนของรายการที่กรอง (ใช้แบ่งหน้า)");
    assert_eq!(
        (left["coverage"]["eligiblePhotos"].as_i64(), left["coverage"]["edited"].as_i64()),
        (Some(3), Some(1)),
        "แต่งแล้ว 1 จาก 3 รูปของคนนี้"
    );
    let done = of_person("edited");
    assert_eq!((names_of(&done), done["total"].as_i64()), (vec!["b.jpg".to_string()], Some(1)));
    assert!(arr(&done["items"])[0]["editId"].is_string());
    assert_eq!(names_of(&of_person("any")), ["a.jpg", "b.jpg", "c.jpg"]);
    assert_eq!(lib.filenames(json!({ "editFilter": "unedited" })), ["a.jpg", "c.jpg"], "ทั้งคลัง: d แต่งแล้วจึงไม่อยู่");

    // เลือกผลทั้งหมดขณะกรอง = เฉพาะรูปที่ยังไม่แต่ง
    let snapshot = lib.call(
        "create_selection",
        json!({ "personIds": [person], "personMode": "all", "eventIds": [], "faceFilter": "any", "sort": "filename", "limit": 3, "editFilter": "unedited" }),
    );
    assert_eq!(snapshot["count"], 2);
    assert_eq!(lib.try_call("query_photos", json!({ "personIds": [], "personMode": "all", "eventIds": [], "faceFilter": "any", "sort": "filename", "limit": 10, "editFilter": "done" })).unwrap_err().code, "INVALID_INPUT");

    // กลับเป็นต้นฉบับ = กลับไปอยู่ในรายการที่ยังไม่แต่ง
    lib.call("reset_photo_edit", json!({ "photoId": id("b.jpg") }));
    assert_eq!(names_of(&of_person("unedited")), ["a.jpg", "b.jpg", "c.jpg"]);
}

#[test]
fn edit_light_and_color_change_views_and_exports_but_not_faces_or_the_file() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-21 แสงสี");
    std::fs::create_dir_all(&root).unwrap();
    // ภาพเทากลาง 300×200
    let grey = image::RgbImage::from_pixel(300, 200, image::Rgb([90, 90, 90]));
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 95).encode_image(&grey).unwrap();
    std::fs::write(root.join("grey.jpg"), &bytes).unwrap();
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let id = lib.photo_id("grey.jpg");
    let face = lib.call(
        "create_manual_face",
        json!({ "requestId": new_id(), "photoId": id, "bbox": { "x": 0.4, "y": 0.3, "w": 0.2, "h": 0.3 }, "newPersonName": "คุณเทา" }),
    )["faces"][0]
        .clone();
    let center = |kind: &str| {
        let a = puri_core::api::asset(&lib.app, &format!("{kind}/{id}")).unwrap();
        image::load_from_memory(&a.bytes).unwrap().to_rgb8().get_pixel(150, 100).0
    };
    assert!(center("photo")[0].abs_diff(90) <= 3);

    // ค่าเกินช่วงถูกปฏิเสธ
    let bad = json!({ "adjust": { "exposure": 9.0 } });
    assert_eq!(
        lib.try_call("save_photo_edit", json!({ "photoId": id, "settings": bad })).unwrap_err().code,
        "INVALID_INPUT"
    );

    // ค่าแสง +1 EV และอุ่นขึ้น: ภาพที่แสดงและภาพย่อสว่างขึ้นและแดงกว่าน้ำเงิน · ขนาดภาพเท่าเดิม · กรอบใบหน้าไม่ขยับ
    let settings = json!({ "adjust": { "exposure": 1.0, "temperature": 40.0 } });
    let details = lib.call("save_photo_edit", json!({ "photoId": id, "settings": settings }));
    assert_eq!((details["edit"]["width"].as_i64(), details["edit"]["height"].as_i64()), (Some(300), Some(200)));
    assert_eq!(details["faces"][0]["bbox"], face["bbox"]);
    let shown = center("photo");
    assert!(shown[1] > 110 && shown[0] > shown[2], "{shown:?}");
    let thumb = center("thumb");
    assert!(thumb[1] > 110, "{thumb:?}");
    assert!(center("original")[0].abs_diff(90) <= 3, "ต้นฉบับยังเป็นภาพเดิม");

    // สำเนาที่ส่งออกได้แสงสีชุดเดียวกัน
    let dest = lib.tmp.path().join("ส่งออกแสงสี");
    std::fs::create_dir_all(&dest).unwrap();
    let plan = lib
        .call("preview_export", json!({ "selection": { "kind": "explicit", "photoIds": [id] }, "destination": dest }));
    lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    let out = image::load_from_memory(&std::fs::read(dest.join("grey.jpg")).unwrap()).unwrap().to_rgb8();
    let px = out.get_pixel(150, 100).0;
    assert!(px.iter().zip(shown).all(|(a, b)| a.abs_diff(b) <= 4), "ส่งออก {px:?} ตรงกับที่แสดง {shown:?}");
    assert_eq!(lib.filenames(json!({ "text": "คุณเทา" })), ["grey.jpg"]);
    assert_eq!(tree_state(&root), before, "แต่งแสงสีไม่แตะไฟล์ต้นฉบับ");
}

/// ส่วนเบี่ยงเบนของความสว่าง และของ แดง−เขียว ในสี่เหลี่ยมกลางภาพ (ครึ่งหนึ่งของแต่ละด้าน)
fn noise_of(img: &image::RgbImage) -> (f64, f64) {
    let (w, h) = img.dimensions();
    let values: Vec<(f64, f64)> = (h / 4..h * 3 / 4)
        .flat_map(|y| (w / 4..w * 3 / 4).map(move |x| (x, y)))
        .map(|(x, y)| {
            let [r, g, b] = img.get_pixel(x, y).0.map(f64::from);
            (0.2126 * r + 0.7152 * g + 0.0722 * b, r - g)
        })
        .collect();
    let n = values.len() as f64;
    let mean = values.iter().fold((0.0, 0.0), |a, v| (a.0 + v.0 / n, a.1 + v.1 / n));
    let var =
        values.iter().fold((0.0, 0.0), |a, v| (a.0 + (v.0 - mean.0).powi(2) / n, a.1 + (v.1 - mean.1).powi(2) / n));
    (var.0.sqrt(), var.1.sqrt())
}

#[test]
fn edit_noise_reduction_cleans_views_and_exports_pastes_with_light_and_comes_with_lightroom_presets() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-12-10 ลดนอยส์");
    std::fs::create_dir_all(&root).unwrap();
    // ภาพเทา 1500×1000 มีนอยส์ของความสว่างและจุดสี (สุ่มซ้ำได้) — ขนาดนอยส์ราวภาพ ISO สูงที่ย่อมาเท่านี้
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut gauss = move || {
        (0..12)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                (seed >> 40) as f64 / (1u64 << 24) as f64
            })
            .sum::<f64>()
            - 6.0
    };
    let noisy = image::RgbImage::from_fn(1500, 1000, |_, _| {
        let shared = gauss() * 2.0;
        image::Rgb([120.0, 115.0, 110.0].map(|v: f64| (v + shared + gauss() * 3.5).clamp(0.0, 255.0) as u8))
    });
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 97).encode_image(&noisy).unwrap();
    std::fs::write(root.join("noisy.jpg"), &bytes).unwrap();
    std::fs::write(root.join("other.jpg"), jpeg_with_exif(400, 300, 1, "2026:12:10 10:00:00")).unwrap();
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let (id, other) = (lib.photo_id("noisy.jpg"), lib.photo_id("other.jpg"));
    let view = |kind: &str| {
        let a = puri_core::api::asset(&lib.app, &format!("{kind}/{id}")).unwrap();
        image::load_from_memory(&a.bytes).unwrap().to_rgb8()
    };
    let (luma_before, color_before) = noise_of(&view("photo"));
    assert!(luma_before > 2.5 && color_before > 3.0, "ภาพทดสอบต้องมีนอยส์: {luma_before:.1} {color_before:.1}");

    // ค่าเกินช่วงถูกปฏิเสธ
    for bad in [json!({ "luminance": 150.0 }), json!({ "color": -5.0 }), json!({ "luminance": 10.0, "detail": 101.0 })]
    {
        let settings = json!({ "adjust": { "denoise": bad } });
        assert_eq!(
            lib.try_call("save_photo_edit", json!({ "photoId": id, "settings": settings })).unwrap_err().code,
            "INVALID_INPUT"
        );
    }
    // แถบรายละเอียดอย่างเดียว = ไม่ได้แต่ง
    let details = lib
        .call("save_photo_edit", json!({ "photoId": id, "settings": { "adjust": { "denoise": { "detail": 80.0 } } } }));
    assert!(details["edit"].is_null(), "{}", details["edit"]);

    // ลดนอยส์สีอย่างเดียว: จุดสีหาย ความสว่างยังมีเกรนเท่าเดิม
    let color_only = json!({ "adjust": { "denoise": { "color": 50.0 } } });
    lib.call("save_photo_edit", json!({ "photoId": id, "settings": color_only }));
    let (luma, color) = noise_of(&view("photo"));
    assert!(color < color_before * 0.5, "จุดสี {color_before:.2} → {color:.2}");
    // (ภาพที่แต่งถูกเข้ารหัส JPEG ใหม่ เกรนจึงลดลงเองเล็กน้อย — เทียบกับตอนลดนอยส์ความสว่างข้างล่าง)
    assert!(luma > luma_before * 0.75, "ความสว่างไม่ควรถูกแตะ {luma_before:.2} → {luma:.2}");
    let grain_kept = luma;

    // ลดทั้งสองอย่าง: ภาพที่แสดงเรียบขึ้นทั้งสองแบบ ความสว่างเฉลี่ยเท่าเดิม · ค่าที่ไม่ได้ส่งมา (รายละเอียด) = ค่าเริ่มต้น
    let both = json!({ "adjust": { "denoise": { "luminance": 100.0, "color": 50.0 } } });
    let details = lib.call("save_photo_edit", json!({ "photoId": id, "settings": both }));
    let saved = details["edit"]["settings"]["adjust"]["denoise"].clone();
    assert_eq!(saved, json!({ "luminance": 100.0, "detail": 50.0, "color": 50.0 }));
    let shown = view("photo");
    let (luma, color) = noise_of(&shown);
    assert!(
        luma < grain_kept * 0.6 && color < color_before * 0.5,
        "{luma_before:.2}/{color_before:.2} → {luma:.2}/{color:.2}"
    );
    let center = shown.get_pixel(750, 500).0;
    assert!(center[0].abs_diff(120) <= 12 && center[2].abs_diff(110) <= 12, "{center:?}");
    let (original_luma, _) = noise_of(&view("original"));
    assert!(original_luma > luma_before * 0.95, "ต้นฉบับยังเป็นภาพเดิม");

    // สำเนาที่ส่งออก (เต็มขนาด) ลดนอยส์ด้วย
    let dest = lib.tmp.path().join("ส่งออกลดนอยส์");
    std::fs::create_dir_all(&dest).unwrap();
    let plan = lib
        .call("preview_export", json!({ "selection": { "kind": "explicit", "photoIds": [id] }, "destination": dest }));
    lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    let out = image::load_from_memory(&std::fs::read(dest.join("noisy.jpg")).unwrap()).unwrap().to_rgb8();
    assert_eq!(out.dimensions(), (1500, 1000));
    let (luma, color) = noise_of(&out);
    assert!(luma < luma_before * 0.6 && color < color_before * 0.5, "ส่งออก {luma:.2}/{color:.2}");

    // วางการแต่ง: ลดนอยส์ไปกับส่วน "แสง" ไม่ไปกับ "สี"
    let copied = details["edit"]["settings"].clone();
    let to = json!({ "kind": "explicit", "photoIds": [other] });
    let parts = |light: bool, color: bool| json!({ "geometry": false, "light": light, "color": color });
    lib.call("apply_photo_edits", json!({ "selection": to, "settings": copied, "parts": parts(false, true) }));
    assert!(lib.call("get_photo_details", json!({ "photoId": other }))["edit"].is_null());
    lib.call("apply_photo_edits", json!({ "selection": to, "settings": copied, "parts": parts(true, false) }));
    let pasted =
        lib.call("get_photo_details", json!({ "photoId": other }))["edit"]["settings"]["adjust"]["denoise"].clone();
    assert_eq!(pasted, saved);

    // preset ของ Lightroom ที่ตั้งลดนอยส์: นำเข้าได้ค่าเดียวกัน
    let xmp = lib.tmp.path().join("Clean.xmp");
    std::fs::write(
        &xmp,
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:LuminanceSmoothing="30" crs:LuminanceNoiseReductionDetail="60" crs:ColorNoiseReduction="25"><crs:Name><rdf:Alt><rdf:li xml:lang="x-default">Clean</rdf:li></rdf:Alt></crs:Name></rdf:Description></rdf:RDF></x:xmpmeta>"#,
    )
    .unwrap();
    let imported = lib.call("import_lightroom_preset", json!({ "path": xmp.to_string_lossy() }));
    assert_eq!(imported["adjust"]["denoise"], json!({ "luminance": 30.0, "detail": 60.0, "color": 25.0 }));
    assert_eq!(imported["unsupported"], json!([]));
    assert_eq!(tree_state(&root), before, "ลดนอยส์ไม่แตะไฟล์ต้นฉบับ");
}

/// ต่างเฉลี่ยต่อช่องสีระหว่างภาพในช่องขยายกับส่วนของ `whole` ที่มุมซ้ายบน `at`
fn patch_diff(patch: &image::RgbImage, whole: &image::RgbImage, at: (u32, u32)) -> f64 {
    let (w, h) = patch.dimensions();
    let part = image::imageops::crop_imm(whole, at.0, at.1, w, h).to_image();
    patch.as_raw().iter().zip(part.as_raw()).map(|(a, b)| (*a as f64 - *b as f64).abs()).sum::<f64>()
        / patch.as_raw().len() as f64
}

#[test]
fn edit_loupe_shows_the_pixels_of_the_exported_file_at_full_size() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-12-10 ช่องขยาย");
    std::fs::create_dir_all(&root).unwrap();
    // ตาราง 40 พิกเซลสลับสี + ไล่ระดับ: ช่องที่เลื่อนผิดไปไม่กี่พิกเซลต่างจากของจริงชัดเจน
    let scene = image::RgbImage::from_fn(1500, 1000, |x, y| {
        let on = (x / 40 + y / 40) % 2 == 0;
        let (gx, gy) = ((x * 90 / 1500) as u8, (y * 90 / 1000) as u8);
        if on {
            image::Rgb([60 + gx, 150 - gy, 90])
        } else {
            image::Rgb([150 - gx, 70 + gy, 120])
        }
    });
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 97).encode_image(&scene).unwrap();
    std::fs::write(root.join("grid.jpg"), &bytes).unwrap();
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let id = lib.photo_id("grid.jpg");

    // หมุน 90° + ตัด + แสง + ลดนอยส์ + ความคม — ทั้งหมดคิดเฉพาะส่วนที่ขอ (ไม่ต้องวาดทั้งภาพ)
    let settings = json!({
        "rotate": 90, "crop": { "x": 0.1, "y": 0.2, "w": 0.6, "h": 0.5 },
        "adjust": { "exposure": 0.4, "denoise": { "luminance": 40.0, "color": 30.0 },
                    "sharpen": { "amount": 80.0, "radius": 1.0, "detail": 25.0, "masking": 0.0 } }
    });
    let ask = |x: f64, y: f64, adjust: bool| {
        json!({ "photoId": id, "source": "original", "settings": settings, "x": x, "y": y,
                "width": 200, "height": 120, "adjust": adjust })
    };
    let (patch, at, full) = loupe_of(&lib, ask(0.3, 0.7, true)).unwrap();
    assert_eq!(patch.dimensions(), (200, 120));
    assert_eq!(full, (600, 750), "ขนาดของภาพที่บันทึกเต็มขนาด: หมุนแล้ว 1000×1500 ตัดเหลือ 60% × 50%");
    assert_eq!(at, (80, 465), "ช่องอยู่รอบจุด (0.3, 0.7) ของภาพที่ตัดแล้ว");

    // บันทึกแล้วส่งออกเต็มขนาด: ส่วนเดียวกันของไฟล์ = ภาพในช่อง (ไฟล์เข้ารหัส JPEG จึงต่างได้เล็กน้อย)
    lib.call("save_photo_edit", json!({ "photoId": id, "settings": settings }));
    let dest = lib.tmp.path().join("ส่งออกเทียบช่องขยาย");
    std::fs::create_dir_all(&dest).unwrap();
    let plan = lib
        .call("preview_export", json!({ "selection": { "kind": "explicit", "photoIds": [id] }, "destination": dest }));
    lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    let out = image::load_from_memory(&std::fs::read(dest.join("grid.jpg")).unwrap()).unwrap().to_rgb8();
    assert_eq!(out.dimensions(), full);
    let same = patch_diff(&patch, &out, at);
    let shifted = patch_diff(&patch, &out, (at.0 + 6, at.1));
    eprintln!("ช่องขยายเทียบไฟล์ส่งออก: ตรง {same:.2} เลื่อน 6 พิกเซล {shifted:.2}");
    assert!(same < 2.0, "ช่องขยายต้องเท่ากับส่วนเดียวกันของไฟล์ที่ส่งออก: ต่างเฉลี่ย {same:.2}");
    assert!(shifted > same * 4.0, "และต้องเป็นตำแหน่งนั้นจริง: ตรง {same:.2} เลื่อน 6 พิกเซล {shifted:.2}");

    // มุมภาพ: ช่องชิดขอบ ไม่เลยออกนอกภาพ · ภาพก่อนปรับ = ส่วนเดียวกันที่ยังไม่ได้ปรับแสง (มืดกว่า)
    let (corner, corner_at, _) = loupe_of(&lib, ask(1.0, 1.0, true)).unwrap();
    assert_eq!((corner.dimensions(), corner_at), ((200, 120), (400, 630)));
    assert!(patch_diff(&corner, &out, corner_at) < 2.0);
    let (plain, plain_at, _) = loupe_of(&lib, ask(0.3, 0.7, false)).unwrap();
    assert_eq!(plain_at, at);
    let mean = |img: &image::RgbImage| img.as_raw().iter().map(|v| *v as f64).sum::<f64>() / img.as_raw().len() as f64;
    assert!(mean(&patch) > mean(&plain) + 8.0, "ก่อนปรับ {:.1} หลังปรับ {:.1}", mean(&plain), mean(&patch));

    // ปิดช่อง (คืนหน่วยความจำ) แล้วเปิดใหม่ได้ภาพเดิม · ปิดช่องของรูปที่ไม่ได้เปิดไม่มีผล
    lib.call("close_loupe", json!({ "photoId": new_id() }));
    lib.call("close_loupe", json!({ "photoId": id }));
    let (again, again_at, _) = loupe_of(&lib, ask(0.3, 0.7, true)).unwrap();
    assert!(again == patch && again_at == at);

    // คำขอที่ไม่ถูกต้อง
    let mut bad = ask(0.5, 0.5, true);
    bad["width"] = json!(0);
    assert_eq!(loupe_of(&lib, bad).unwrap_err().code, "INVALID_INPUT");
    let mut bad = ask(0.5, 0.5, true);
    bad["height"] = json!(8193);
    assert_eq!(loupe_of(&lib, bad).unwrap_err().code, "INVALID_INPUT");
    let mut bad = ask(0.5, 0.5, true);
    bad["settings"]["adjust"]["denoise"]["color"] = json!(500.0);
    assert_eq!(loupe_of(&lib, bad).unwrap_err().code, "INVALID_INPUT");
    let mut bad = ask(0.5, 0.5, true);
    bad["photoId"] = json!(new_id());
    assert_eq!(loupe_of(&lib, bad).unwrap_err().code, "NOT_FOUND");
    assert_eq!(tree_state(&root), before, "ช่องขยายไม่แตะไฟล์ต้นฉบับ");
}

/// จำนวนไฟล์ทั้งหมดใต้โฟลเดอร์ (รวมโฟลเดอร์ย่อย)
fn files_under(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |entries| {
        entries.filter_map(Result::ok).map(|e| if e.path().is_dir() { files_under(&e.path()) } else { 1 }).sum()
    })
}

/// ดูที่ 100% ในตัวดูภาพ (DECISIONS ข้อ 53): ภาพ `photo` ของรูปที่แต่งแล้วและรูป RAW ย่อเหลือด้านยาว 2560 ขยายดูความคมไม่ได้ —
/// `full` คือภาพเต็มขนาดที่พิกเซลเท่ากับไฟล์ส่งออก · JPEG ที่ยังไม่แต่ง `full` = ไฟล์ต้นฉบับ · ไม่เขียนลงดิสก์ จำไว้ในหน่วยความจำ
#[test]
fn viewer_full_size_view_has_the_pixels_of_the_exported_file() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-12-11 ดูที่ 100%");
    std::fs::create_dir_all(&root).unwrap();
    // JPEG ใหญ่กว่าภาพของตัวดูภาพ · ตาราง 3 พิกเซลสลับสี: ภาพที่ขยายจากภาพย่อต่างจากไฟล์จริงชัดเจน
    let scene = image::RgbImage::from_fn(3200, 2000, |x, y| {
        let (gx, gy) = ((x * 80 / 3200) as u8, (y * 80 / 2000) as u8);
        if (x / 3 + y / 3) % 2 == 0 {
            image::Rgb([70 + gx, 160 - gy, 90])
        } else {
            image::Rgb([160 - gx, 80 + gy, 130])
        }
    });
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 97).encode_image(&scene).unwrap();
    std::fs::write(root.join("big.jpg"), &bytes).unwrap();
    // RAW ที่ไม่มี JPEG คู่ ใหญ่กว่าภาพของตัวดูภาพ
    let (rw, rh) = (2800, 1800);
    let raw_scene = puri_core::raw::Linear::from_fn(rw, rh, |x, y| {
        let v = (if (x / 4) % 2 == 0 { 0.08 } else { 0.3 }) + 0.1 * y as f32 / rh as f32;
        image::Rgb([v, v * 0.9, v * 0.8])
    });
    std::fs::write(root.join("R002.dng"), puri_core::raw::test_dng(&raw_scene, 1, "2026:12:11 08:00:00")).unwrap();
    let preview = lib.preview(&root);
    let drafts = drafts_of(&preview, "single_event", |_| true);
    lib.call(
        "commit_import",
        json!({ "previewId": preview["previewId"], "requestId": new_id(), "mode": "single_event", "drafts": drafts,
                "analyzeFaces": false, "watch": false, "includeRaw": true }),
    );
    lib.run_jobs();
    let before = tree_state(&root);
    let (jpg, raw) = (lib.photo_id("big.jpg"), lib.photo_id("R002.dng"));
    let asset = |kind: &str, id: &str| puri_core::api::asset(&lib.app, &format!("{kind}/{id}")).unwrap().bytes;
    let decoded = |bytes: &[u8]| image::load_from_memory(bytes).unwrap().to_rgb8();
    let export = |id: &str, name: &str| {
        let dest = lib.tmp.path().join(format!("ส่งออก-{}", new_id()));
        std::fs::create_dir_all(&dest).unwrap();
        let plan = lib.call(
            "preview_export",
            json!({ "selection": { "kind": "explicit", "photoIds": [id] }, "destination": dest, "resize": { "mode": "original" } }),
        );
        lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
        lib.run_jobs();
        decoded(&std::fs::read(dest.join(name)).unwrap())
    };
    let mean = |img: &image::RgbImage| img.as_raw().iter().map(|v| *v as f64).sum::<f64>() / img.as_raw().len() as f64;

    // JPEG ที่ยังไม่แต่ง: ตัวดูภาพได้ไฟล์ต้นฉบับเต็มขนาดอยู่แล้ว — full ก็คือไฟล์นั้น
    assert!(asset("full", &jpg) == bytes, "JPEG ที่ยังไม่แต่ง: ภาพเต็มขนาดคือไฟล์ต้นฉบับ");

    // แต่งแล้ว (ตัด + แสง + ความคม): ภาพของตัวดูภาพย่อเหลือ 2560 · ภาพเต็มขนาด = ไฟล์ส่งออก
    let settings = json!({ "crop": { "x": 0.05, "y": 0.1, "w": 0.9, "h": 0.85 },
                           "adjust": { "exposure": 0.3, "sharpen": { "amount": 60.0, "radius": 1.0, "detail": 25.0, "masking": 0.0 } } });
    lib.call("save_photo_edit", json!({ "photoId": jpg, "settings": settings }));
    let shown = decoded(&asset("photo", &jpg));
    assert_eq!(shown.width().max(shown.height()), 2560, "ภาพของตัวดูภาพย่อไว้");
    let cached = files_under(&lib.app.cache_dir);
    let full_bytes = asset("full", &jpg);
    let full = decoded(&full_bytes);
    let out = export(&jpg, "big.jpg");
    assert_eq!(full.dimensions(), out.dimensions());
    assert_eq!(full.dimensions(), (2880, 1700), "เต็มขนาดหลังตัด 90% × 85%");
    let same = patch_diff(&full, &out, (0, 0));
    // ภาพย่อที่ขยายกลับเต็มขนาด (สิ่งที่ตัวดูภาพเคยแสดงเมื่อขยาย) ต่างจากไฟล์มาก — เทสต์นี้จึงแยกสองแบบได้จริง
    let enlarged = image::imageops::resize(&shown, out.width(), out.height(), image::imageops::FilterType::Triangle);
    let blurred = patch_diff(&enlarged, &out, (0, 0));
    eprintln!("ภาพเต็มขนาดเทียบไฟล์ส่งออก: ต่างเฉลี่ย {same:.2} · ภาพย่อที่ขยาย {blurred:.2}");
    // ภาพเดียวกัน เข้ารหัสด้วยคุณภาพเดียวกัน = พิกเซลเท่ากันทุกพิกเซล
    assert!(same < 0.01, "ภาพเต็มขนาดต้องเท่ากับไฟล์ส่งออก: ต่างเฉลี่ย {same:.2}");
    assert!(blurred > 5.0, "ภาพย่อที่ขยายต้องต่างจากไฟล์ชัดเจน: {blurred:.2}");
    assert_eq!(files_under(&lib.app.cache_dir), cached, "ภาพเต็มขนาดไม่เขียนลงดิสก์");
    assert!(asset("full", &jpg) == full_bytes, "ขอซ้ำได้ภาพเดิมที่จำไว้");

    // RAW ที่ยังไม่แต่ง: ภาพเต็มขนาด = ไฟล์ส่งออกของรูปที่ยังไม่แต่ง (ค่าตั้งต้นของ RAW — ข้อ 50)
    assert_eq!(decoded(&asset("photo", &raw)).width(), 2560, "ภาพของตัวดูภาพย่อไว้");
    let raw_full = decoded(&asset("full", &raw));
    assert_eq!(raw_full.dimensions(), (rw, rh));
    let raw_same = patch_diff(&raw_full, &export(&raw, "R002.jpg"), (0, 0));
    assert!(raw_same < 0.01, "RAW เต็มขนาดต้องเท่ากับไฟล์ส่งออก: ต่างเฉลี่ย {raw_same:.2}");
    // แต่งแล้วได้ภาพใหม่ ไม่ใช่ภาพที่จำไว้ของก่อนแต่ง — และเท่ากับไฟล์ส่งออกของภาพที่แต่ง
    lib.call("save_photo_edit", json!({ "photoId": raw, "settings": { "adjust": { "exposure": 0.7 } } }));
    let brighter = decoded(&asset("full", &raw));
    assert_eq!(brighter.dimensions(), (rw, rh));
    assert!(mean(&brighter) > mean(&raw_full) + 8.0, "แต่งแล้ว {:.1} ก่อนแต่ง {:.1}", mean(&brighter), mean(&raw_full));
    let edited_out = export(&raw, "R002.jpg");
    assert_eq!(brighter.dimensions(), edited_out.dimensions());
    let edited_same = patch_diff(&brighter, &edited_out, (0, 0));
    assert!(edited_same < 0.01, "RAW ที่แต่ง: ภาพเต็มขนาดต้องเท่ากับไฟล์ส่งออก ต่างเฉลี่ย {edited_same:.2}");

    let missing = puri_core::api::asset(&lib.app, &format!("full/{}", new_id())).err().unwrap();
    assert_eq!(missing.code, "NOT_FOUND");
    assert_eq!(tree_state(&root), before, "ไม่แตะไฟล์ต้นฉบับ");

    // ต้นฉบับไม่พร้อม (ไดรฟ์ไม่ได้ต่อ): ภาพของตัวดูภาพยังแสดงได้จากที่เก็บไว้ แต่ภาพเต็มขนาดบอกตามจริงว่าไม่มี
    // (ไม่ส่งภาพที่ขยายจากภาพย่อมาแทน) — แต่งใหม่ก่อน ให้ไม่มีภาพที่จำไว้ของการแต่งนี้
    // (ภาพที่จำไว้ในหน่วยความจำเป็นพิกเซลจริง ใช้ต่อได้แม้ไดรฟ์หลุด)
    lib.call("save_photo_edit", json!({ "photoId": jpg, "settings": { "adjust": { "exposure": 0.1 } } }));
    lib.call("save_photo_edit", json!({ "photoId": raw, "settings": { "adjust": { "exposure": 0.6 } } }));
    let away = lib.tmp.path().join("ย้ายออก");
    std::fs::rename(&root, &away).unwrap();
    let gone = puri_core::api::asset(&lib.app, &format!("full/{jpg}")).err().unwrap();
    assert_eq!(gone.code, "SOURCE_UNAVAILABLE");
    let gone_raw = puri_core::api::asset(&lib.app, &format!("full/{raw}")).err().unwrap();
    assert_eq!(gone_raw.code, "SOURCE_UNAVAILABLE");
    std::fs::rename(&away, &root).unwrap();
}

#[test]
fn viewer_full_size_of_a_raw_pair_is_the_size_of_its_jpeg_like_the_export() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-12-11 คู่ RAW ดูที่ 100%");
    std::fs::create_dir_all(&root).unwrap();
    // RAW 1600×1000 กับ JPEG จากกล้องขนาดครึ่งหนึ่ง (ชื่อเดียวกัน โฟลเดอร์เดียวกัน): ไฟล์ที่ส่งออกจากรูปคู่ใช้ขนาดของ JPEG
    // ภาพเต็มขนาดของตัวดูภาพต้องใช้ขนาดเดียวกัน ไม่ใช่ขนาดของ RAW ที่ใหญ่กว่า
    let scene = puri_core::raw::Linear::from_fn(1600, 1000, |x, y| {
        let v = (if (x / 3 + y / 3) % 2 == 0 { 0.08 } else { 0.28 }) + 0.12 * x as f32 / 1600.0;
        image::Rgb([v, v * 0.85, v * 0.7])
    });
    let dng = puri_core::raw::test_dng(&scene, 1, "2026:12:11 09:00:00");
    let info = puri_core::raw::info(&dng).unwrap();
    let small = (info.width / 2, info.height / 2);
    let base = puri_core::pair::RawBase {
        raw_path: Default::default(),
        frame: puri_core::pair::Frame::FULL,
        jpeg: small,
        start: Default::default(),
        lens: true,
        unsupported: vec![],
    };
    let settings = puri_core::edit::EditSettings { from_raw: true, ..Default::default() };
    let img = puri_core::pair::render(&dng, &base, &settings, small.0.max(small.1)).unwrap();
    assert_eq!(img.dimensions(), small);
    let mut encoded = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, 95).encode_image(&img).unwrap();
    let mut camera_jpeg = encoded[..2].to_vec();
    camera_jpeg.extend(info.exif_app1());
    camera_jpeg.extend(&encoded[2..]);
    std::fs::write(root.join("P003.JPG"), &camera_jpeg).unwrap();
    std::fs::write(root.join("P003.DNG"), &dng).unwrap();
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let id = lib.photo_id("P003.JPG");
    let details = lib.call("get_photo_details", json!({ "photoId": id }));
    let start = details["rawPairInfo"]["start"].clone();
    assert_eq!(start["fromRaw"], true, "{details}");

    // แต่งจาก RAW: ตัด + ค่าแสง
    let mut edit = start.clone();
    edit["crop"] = json!({ "x": 0.1, "y": 0.1, "w": 0.8, "h": 0.8 });
    edit["adjust"]["exposure"] = json!(0.4);
    let saved = lib.call("save_photo_edit", json!({ "photoId": id, "settings": edit }));
    assert_eq!(saved["edit"]["settings"]["fromRaw"], true, "{saved}");
    let dims = (saved["edit"]["width"].as_u64().unwrap() as u32, saved["edit"]["height"].as_u64().unwrap() as u32);
    let decoded = |bytes: &[u8]| image::load_from_memory(bytes).unwrap().to_rgb8();
    let full = decoded(&puri_core::api::asset(&lib.app, &format!("full/{id}")).unwrap().bytes);
    let dest = lib.tmp.path().join("ส่งออก-คู่");
    std::fs::create_dir_all(&dest).unwrap();
    let plan = lib.call(
        "preview_export",
        json!({ "selection": { "kind": "explicit", "photoIds": [id] }, "destination": dest, "resize": { "mode": "original" } }),
    );
    lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    let out = decoded(&std::fs::read(dest.join("P003.JPG")).unwrap());
    assert_eq!(out.dimensions(), dims, "ไฟล์ส่งออกขนาดเท่าที่ตัวดูภาพใช้เป็น 100%");
    assert_eq!(full.dimensions(), out.dimensions(), "ขนาดของ JPEG หลังตัด ไม่ใช่ขนาดของ RAW");
    assert!(dims.0 < info.width / 2, "เล็กกว่าภาพจาก RAW ที่ตัดแล้ว: {dims:?}");
    let same = patch_diff(&full, &out, (0, 0));
    assert!(same < 0.01, "รูปคู่ที่แต่ง: ภาพเต็มขนาดต้องเท่ากับไฟล์ส่งออก ต่างเฉลี่ย {same:.2}");
    assert_eq!(tree_state(&root), before, "ไม่แตะไฟล์ต้นฉบับ");
}

#[test]
fn edit_paste_to_many_photos_replaces_only_the_chosen_parts() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-21 วางการแต่ง");
    std::fs::create_dir_all(&root).unwrap();
    for name in ["a.jpg", "b.jpg", "c.jpg"] {
        std::fs::write(root.join(name), jpeg_with_exif(400, 300, 1, "2026:11:21 10:00:00")).unwrap();
    }
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let (a, b, c) = (lib.photo_id("a.jpg"), lib.photo_id("b.jpg"), lib.photo_id("c.jpg"));
    let crop_a = json!({ "x": 0.1, "y": 0.1, "w": 0.5, "h": 0.5 });
    let crop_b = json!({ "x": 0.3, "y": 0.2, "w": 0.6, "h": 0.6 });
    let source = json!({ "rotate": 90, "crop": crop_a, "adjust": { "exposure": 1.0, "contrast": 20.0, "temperature": 30.0, "vibrance": 15.0 } });
    lib.call("save_photo_edit", json!({ "photoId": a, "settings": source }));
    lib.call(
        "save_photo_edit",
        json!({ "photoId": b, "settings": { "crop": crop_b, "adjust": { "saturation": -50.0 } } }),
    );
    let edit_of = |id: &str| lib.call("get_photo_details", json!({ "photoId": id }))["edit"]["settings"].clone();
    let copied = edit_of(&a);
    let both = json!({ "kind": "explicit", "photoIds": [b, c] });

    // ไม่เลือกส่วนไหนเลย → ปฏิเสธ
    let none = json!({ "geometry": false, "light": false, "color": false });
    let err =
        lib.try_call("apply_photo_edits", json!({ "selection": both, "settings": copied, "parts": none })).unwrap_err();
    assert_eq!(err.code, "INVALID_INPUT");

    // วางเฉพาะแสง: b เก็บกรอบตัดและความอิ่มสีของตัวเอง · c ได้แค่แสง
    let light = json!({ "geometry": false, "light": true, "color": false });
    let r = lib.call("apply_photo_edits", json!({ "selection": both, "settings": copied, "parts": light }));
    assert_eq!((r["updated"].as_i64(), r["unchanged"].as_i64()), (Some(2), Some(0)));
    let eb = edit_of(&b);
    assert_eq!(eb["crop"], crop_b);
    assert_eq!((eb["adjust"]["exposure"].as_f64(), eb["adjust"]["contrast"].as_f64()), (Some(1.0), Some(20.0)));
    assert_eq!((eb["adjust"]["saturation"].as_f64(), eb["adjust"]["temperature"].as_f64()), (Some(-50.0), Some(0.0)));
    let ec = edit_of(&c);
    assert_eq!((ec["rotate"].as_i64(), ec["crop"].is_null()), (Some(0), true));
    assert_eq!(ec["adjust"]["exposure"].as_f64(), Some(1.0));
    // วางซ้ำ = ไม่มีอะไรเปลี่ยน
    let r = lib.call("apply_photo_edits", json!({ "selection": both, "settings": copied, "parts": light }));
    assert_eq!((r["updated"].as_i64(), r["unchanged"].as_i64()), (Some(0), Some(2)));

    // วางทุกส่วน: ได้ตัด/หมุนและสีของ a ด้วย · ภาพย่อเป็นภาพที่แต่ง (หมุนแล้วเป็นแนวตั้ง)
    let all = json!({ "geometry": true, "light": true, "color": true });
    lib.call("apply_photo_edits", json!({ "selection": both, "settings": copied, "parts": all }));
    assert_eq!(edit_of(&b), copied);
    let thumb = puri_core::api::asset(&lib.app, &format!("thumb/{c}")).unwrap();
    let thumb = image::load_from_memory(&thumb.bytes).unwrap();
    assert!(thumb.height() > thumb.width());

    // วางค่าว่าง (เหมือนรีเซ็ต) ทุกส่วน → กลับเป็นภาพต้นฉบับ
    lib.call("apply_photo_edits", json!({ "selection": both, "settings": {}, "parts": all }));
    assert!(lib.call("get_photo_details", json!({ "photoId": c }))["edit"].is_null());
    assert_eq!(tree_state(&root), before, "วางการแต่งไม่แตะไฟล์ต้นฉบับ");
}

/// ภาพทดสอบ 400×300: ฉากเทา + จีวรสีส้มด้านซ้ายล่าง + "ใบหน้า" สีผิวรูปวงรีที่ (fx, fy) รัศมี 30×40
fn face_scene(fx: u32, fy: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(400, 300, |x, y| {
        let (dx, dy) = ((x as f64 - fx as f64) / 30.0, (y as f64 - fy as f64) / 40.0);
        if dx * dx + dy * dy <= 1.0 {
            image::Rgb([205, 150, 125])
        } else if (40..120).contains(&x) && y >= 150 {
            image::Rgb([235, 140, 20])
        } else {
            image::Rgb([120, 120, 120])
        }
    });
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 95).encode_image(&img).unwrap();
    bytes
}

/// ภาพทดสอบ 400×300 แบบ [`face_scene`] แต่ผิวมีลายละเอียด (รูขุมขน) และตาสองข้างสีเข้ม
fn textured_face(fx: u32, fy: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(400, 300, |x, y| {
        let (dx, dy) = ((x as f64 - fx as f64) / 30.0, (y as f64 - fy as f64) / 40.0);
        if dx * dx + dy * dy > 1.0 {
            return image::Rgb([120, 120, 120]);
        }
        let eye =
            [-11i32, 11].iter().any(|ex| (x as i32 - fx as i32 - ex).pow(2) + (y as i32 - fy as i32 + 12).pow(2) < 12);
        if eye {
            return image::Rgb([35, 28, 28]);
        }
        let pore = ((x * 7 + y * 13) % 5) as i32 * 4 - 8;
        image::Rgb([(205 + pore) as u8, (150 + pore) as u8, (125 + pore) as u8])
    });
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 97).encode_image(&img).unwrap();
    bytes
}

#[test]
fn edit_face_retouch_smooths_and_slims_and_pastes_onto_each_photos_own_faces() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-21 รีทัชใบหน้า");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.jpg"), textured_face(200, 120)).unwrap();
    std::fs::write(root.join("b.jpg"), textured_face(300, 160)).unwrap();
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let (a, b) = (lib.photo_id("a.jpg"), lib.photo_id("b.jpg"));
    // กรอบใบหน้าเท่าวงรีที่วาด (แบบกรอบของตัววิเคราะห์ใบหน้า: แก้มถึงแก้ม หน้าผากถึงใต้คาง)
    let face_box = |fx: f64, fy: f64| [(fx - 30.0) / 400.0, (fy - 40.0) / 300.0, 60.0 / 400.0, 80.0 / 300.0];
    for (id, fx, fy, name) in [(&a, 200.0, 120.0, "คุณเอ"), (&b, 300.0, 160.0, "คุณบี")] {
        let bx = face_box(fx, fy);
        lib.call(
            "create_manual_face",
            json!({ "requestId": new_id(), "photoId": id, "bbox": { "x": bx[0], "y": bx[1], "w": bx[2], "h": bx[3] }, "newPersonName": name }),
        );
    }
    let image_of = |kind: &str, id: &str| {
        let a = puri_core::api::asset(&lib.app, &format!("{kind}/{id}")).unwrap();
        image::load_from_memory(&a.bytes).unwrap().to_rgb8()
    };
    let skin_width = |im: &image::RgbImage, y: u32| (0..400).filter(|&x| im.get_pixel(x, y).0[0] > 165).count();
    let spread = |im: &image::RgbImage, cx: u32, cy: u32| {
        let v: Vec<f64> = (cy..cy + 10)
            .flat_map(|y| (cx - 8..cx + 8).map(move |x| (x, y)))
            .map(|(x, y)| im.get_pixel(x, y).0[1] as f64)
            .collect();
        let m = v.iter().sum::<f64>() / v.len() as f64;
        (v.iter().map(|p| (p - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
    };
    let retouch = |faces: serde_json::Value, level: f64| json!({ "retouch": { "faces": faces, "smooth": level, "wrinkles": level, "slim": level, "thin": level } });

    // ค่าเกินช่วงถูกปฏิเสธ
    let err = lib
        .try_call(
            "save_photo_edit",
            json!({ "photoId": a, "settings": retouch(json!([face_box(200.0, 120.0)]), 150.0) }),
        )
        .unwrap_err();
    assert_eq!(err.code, "INVALID_INPUT");

    // ผิวเนียน + หน้าเรียว/ผอม: ลายบนแก้มลดลง ความกว้างของหน้าที่ระดับกรามแคบลง ตาและฉากหลังเท่าเดิม
    let original = image_of("original", &a);
    lib.call("save_photo_edit", json!({ "photoId": a, "settings": retouch(json!([face_box(200.0, 120.0)]), 80.0) }));
    let shown = image_of("photo", &a);
    assert!(spread(&shown, 200, 125) < spread(&original, 200, 125) * 0.7, "ผิวเนียนขึ้น");
    let jaw = 120 + 28;
    assert!(
        skin_width(&shown, jaw) + 3 <= skin_width(&original, jaw),
        "{} → {}",
        skin_width(&original, jaw),
        skin_width(&shown, jaw)
    );
    assert!(shown.get_pixel(189, 108).0[0] < 80, "ตาซ้ายยังอยู่ที่เดิมและเข้มเหมือนเดิม");
    assert!(shown.get_pixel(20, 20).0.iter().zip(original.get_pixel(20, 20).0).all(|(p, q)| p.abs_diff(q) <= 2));

    // สำเนาที่ส่งออกเหมือนที่แสดง
    let dest = lib.tmp.path().join("ส่งออกรีทัช");
    std::fs::create_dir_all(&dest).unwrap();
    let plan = lib
        .call("preview_export", json!({ "selection": { "kind": "explicit", "photoIds": [a] }, "destination": dest }));
    lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    let out = image::load_from_memory(&std::fs::read(dest.join("a.jpg")).unwrap()).unwrap().to_rgb8();
    for (x, y) in [(200, 125), (176, jaw), (20, 20)] {
        let (p, q) = (out.get_pixel(x, y).0, shown.get_pixel(x, y).0);
        assert!(p.iter().zip(q).all(|(a, b)| a.abs_diff(b) <= 4), "({x},{y}) ส่งออก {p:?} แสดง {q:?}");
    }

    // วางรีทัชให้อีกรูป: ใช้ใบหน้าของรูปนั้นเอง
    let settings = lib.call("get_photo_details", json!({ "photoId": a }))["edit"]["settings"].clone();
    let parts = json!({ "geometry": false, "light": false, "color": false, "masks": false, "retouch": true });
    let to_b = json!({ "kind": "explicit", "photoIds": [b] });
    let r = lib.call("apply_photo_edits", json!({ "selection": to_b, "settings": settings, "parts": parts }));
    assert_eq!(r["updated"].as_i64(), Some(1));
    let eb = lib.call("get_photo_details", json!({ "photoId": b }))["edit"]["settings"].clone();
    let fb = eb["retouch"]["faces"][0][0].as_f64().unwrap();
    assert!((fb - face_box(300.0, 160.0)[0]).abs() < 1e-6, "{fb}");
    let (ob, sb) = (image_of("original", &b), image_of("photo", &b));
    assert!(skin_width(&sb, 160 + 28) + 3 <= skin_width(&ob, 160 + 28), "หน้าของ b เรียวลง");
    assert_eq!(tree_state(&root), before, "รีทัชไม่แตะไฟล์ต้นฉบับ");
}

#[test]
fn what_was_set_for_one_person_follows_that_person_to_other_photos() {
    let lib = Lib::new();
    let root = lib.photos().join("2027-01-02 แต่งหน้าตามคน");
    std::fs::create_dir_all(&root).unwrap();
    for name in ["a.jpg", "b.jpg", "c.jpg"] {
        std::fs::write(root.join(name), face_scene(200, 120)).unwrap();
    }
    lib.import(&root, "single_event", |_| true);
    let [a, b, c] = ["a.jpg", "b.jpg", "c.jpg"].map(|n| lib.photo_id(n));
    let (left, right) = ([0.05, 0.2, 0.2, 0.3], [0.6, 0.2, 0.2, 0.3]);
    let add = |photo: &str, at: [f64; 4], who: serde_json::Value| {
        let mut args = json!({ "requestId": new_id(), "photoId": photo, "bbox": { "x": at[0], "y": at[1], "w": at[2], "h": at[3] } });
        args.as_object_mut().unwrap().extend(who.as_object().unwrap().clone());
        lib.call("create_manual_face", args);
    };
    add(&a, left, json!({ "newPersonName": "โยมแม่" }));
    add(&a, right, json!({ "newPersonName": "พระอาจารย์" }));
    let person = |photo: &str, i: usize| {
        lib.call("get_photo_details", json!({ "photoId": photo }))["faces"][i]["person"]["id"].clone()
    };
    let (mother, monk) = (person(&a, 0), person(&a, 1));
    // b: สลับข้างกัน · c: มีแต่คนที่ยังไม่มีชื่อ ตรงที่โยมแม่อยู่ในรูป a
    add(&b, left, json!({ "personId": monk }));
    add(&b, right, json!({ "personId": mother }));
    add(&c, left, json!({ "personId": mother }));
    let face = lib.call("get_photo_details", json!({ "photoId": c }))["faces"][0]["id"].clone();
    lib.call("unassign_faces", json!({ "requestId": new_id(), "faceIds": [face] }));

    let hers = json!({ "smooth": 0, "wrinkles": 0, "slim": 0, "thin": 0, "lips": 60, "lipColor": 0xB3202E });
    let settings = json!({ "retouch": { "faces": [left, right], "smooth": 0, "wrinkles": 0, "slim": 0, "thin": 0, "own": [hers, null] } });
    let to = json!({ "kind": "explicit", "photoIds": [b, c] });
    let parts = json!({ "geometry": false, "light": false, "color": false, "makeup": true });
    let paste = |from: serde_json::Value| {
        lib.call(
            "apply_photo_edits",
            json!({ "selection": to, "settings": settings, "parts": parts, "fromPhotoId": from }),
        )
    };
    assert_eq!(paste(json!(null))["updated"].as_i64(), Some(0), "ไม่รู้ว่ามาจากรูปไหน = ไม่รู้ว่าเป็นใคร");
    assert_eq!(paste(json!(a))["updated"].as_i64(), Some(1));
    let edit = |id: &str| lib.call("get_photo_details", json!({ "photoId": id }))["edit"].clone();
    let own = edit(&b)["settings"]["retouch"]["own"].clone();
    assert!(own[0].is_null(), "พระอาจารย์ไม่ได้ลิปสติก {own}");
    assert_eq!((own[1]["lips"].as_f64(), own[1]["lipColor"].as_u64()), (Some(60.0), Some(0xB3202E)));
    assert!(edit(&c).is_null(), "คนที่ยังไม่มีชื่อไม่ได้อะไร");
    assert_eq!(paste(json!(a))["unchanged"].as_i64(), Some(2), "วางซ้ำ = เท่าเดิม");
}

#[test]
fn edit_face_mask_brightens_only_skin_and_pastes_onto_each_photos_own_faces() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-21 ปรับเฉพาะส่วน");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.jpg"), face_scene(200, 100)).unwrap();
    std::fs::write(root.join("b.jpg"), face_scene(320, 180)).unwrap();
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let (a, b) = (lib.photo_id("a.jpg"), lib.photo_id("b.jpg"));
    let face_box =
        |fx: f64, fy: f64| json!({ "x": (fx - 30.0) / 400.0, "y": (fy - 40.0) / 300.0, "w": 0.15, "h": 80.0 / 300.0 });
    for (id, fx, fy, name) in [(&a, 200.0, 100.0, "คุณเอ"), (&b, 320.0, 180.0, "คุณบี")] {
        lib.call(
            "create_manual_face",
            json!({ "requestId": new_id(), "photoId": id, "bbox": face_box(fx, fy), "newPersonName": name }),
        );
    }
    let pixel = |kind: &str, id: &str, x: u32, y: u32| {
        let a = puri_core::api::asset(&lib.app, &format!("{kind}/{id}")).unwrap();
        image::load_from_memory(&a.bytes).unwrap().to_rgb8().get_pixel(x, y).0
    };
    let same = |p: [u8; 3], q: [u8; 3]| p.iter().zip(q).all(|(a, b)| a.abs_diff(b) <= 3);
    let face_a = json!([[0.425, 0.2, 0.15, 80.0 / 300.0]]);
    let mask = |amount: f64| json!({ "id": "m1", "area": { "kind": "faces", "boxes": face_a, "skin": true }, "adjust": { "exposure": 1.0 }, "amount": amount });

    // ความแรงเกินช่วงถูกปฏิเสธ
    let err =
        lib.try_call("save_photo_edit", json!({ "photoId": a, "settings": { "masks": [mask(150.0)] } })).unwrap_err();
    assert_eq!(err.code, "INVALID_INPUT");

    // หน้าสว่างขึ้น · จีวร ฉากหลังข้างหน้า (อยู่ในวงรีแต่ไม่ใช่สีผิว) และฉากไกล ๆ เท่าเดิม
    let (face, beside, robe, far) = ((200, 100), (233, 100), (80, 250), (370, 30));
    let original = |id: &str, (x, y): (u32, u32)| pixel("original", id, x, y);
    lib.call("save_photo_edit", json!({ "photoId": a, "settings": { "masks": [mask(100.0)] } }));
    let shown = pixel("photo", &a, face.0, face.1);
    assert!(shown[1] > original(&a, face)[1] + 30, "หน้าสว่างขึ้น {shown:?}");
    for spot in [beside, robe, far] {
        assert!(same(pixel("photo", &a, spot.0, spot.1), original(&a, spot)), "ไม่ใช่ผิวต้องเท่าเดิมที่ {spot:?}");
    }
    let settings = lib.call("get_photo_details", json!({ "photoId": a }))["edit"]["settings"].clone();
    assert_eq!(settings["masks"][0]["area"]["boxes"], face_a);

    // สำเนาที่ส่งออกได้หน้าที่สว่างแบบเดียวกัน
    let dest = lib.tmp.path().join("ส่งออกปรับเฉพาะส่วน");
    std::fs::create_dir_all(&dest).unwrap();
    let plan = lib
        .call("preview_export", json!({ "selection": { "kind": "explicit", "photoIds": [a] }, "destination": dest }));
    lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    let out = image::load_from_memory(&std::fs::read(dest.join("a.jpg")).unwrap()).unwrap().to_rgb8();
    let px = out.get_pixel(face.0, face.1).0;
    assert!(px.iter().zip(shown).all(|(p, s)| p.abs_diff(s) <= 4), "ส่งออก {px:?} ตรงกับที่แสดง {shown:?}");

    // วางเฉพาะแสง: ไม่แตะการปรับเฉพาะส่วนของรูปปลายทาง (b ยังไม่มี)
    let only = |light: bool, masks: bool| json!({ "geometry": false, "light": light, "color": false, "masks": masks });
    let to_b = json!({ "kind": "explicit", "photoIds": [b] });
    lib.call("apply_photo_edits", json!({ "selection": to_b, "settings": settings, "parts": only(true, false) }));
    assert!(lib.call("get_photo_details", json!({ "photoId": b }))["edit"].is_null(), "แสงของ a เป็นค่าเริ่มต้น");

    // วางการปรับเฉพาะส่วน: b ได้ Mask ที่ครอบใบหน้าของ b เอง (ไม่ใช่ตำแหน่งหน้าของ a)
    let r =
        lib.call("apply_photo_edits", json!({ "selection": to_b, "settings": settings, "parts": only(false, true) }));
    assert_eq!(r["updated"].as_i64(), Some(1));
    let eb = lib.call("get_photo_details", json!({ "photoId": b }))["edit"]["settings"].clone();
    let boxes = eb["masks"][0]["area"]["boxes"].as_array().unwrap().clone();
    assert_eq!(boxes.len(), 1);
    assert!((boxes[0][0].as_f64().unwrap() - 290.0 / 400.0).abs() < 1e-6, "{boxes:?}");
    assert!(pixel("photo", &b, 320, 180)[1] > original(&b, (320, 180))[1] + 30, "หน้าของ b สว่างขึ้น");
    assert!(same(pixel("photo", &b, face.0, face.1), original(&b, face)), "ตำแหน่งหน้าของ a บนรูป b ไม่โดน");
    // วางซ้ำ = ไม่มีอะไรเปลี่ยน
    let r =
        lib.call("apply_photo_edits", json!({ "selection": to_b, "settings": settings, "parts": only(false, true) }));
    assert_eq!((r["updated"].as_i64(), r["unchanged"].as_i64()), (Some(0), Some(1)));
    assert_eq!(tree_state(&root), before, "ปรับเฉพาะส่วนไม่แตะไฟล์ต้นฉบับ");
}

#[test]
fn edit_brush_mask_changes_only_what_is_painted_exports_the_same_and_pastes_in_place() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-12-10 แปรง");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.jpg"), face_scene(200, 100)).unwrap();
    std::fs::write(root.join("b.jpg"), face_scene(100, 80)).unwrap();
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let (a, b) = (lib.photo_id("a.jpg"), lib.photo_id("b.jpg"));
    let pixel = |kind: &str, id: &str, (x, y): (u32, u32)| {
        let a = puri_core::api::asset(&lib.app, &format!("{kind}/{id}")).unwrap();
        image::load_from_memory(&a.bytes).unwrap().to_rgb8().get_pixel(x, y).0
    };
    let same = |p: [u8; 3], q: [u8; 3]| p.iter().zip(q).all(|(a, b)| a.abs_diff(b) <= 3);
    // เส้นแนวนอน x 280–360 ที่ y 210 รัศมี 20 px (ด้านยาว 400) · ลบจุดเดียวที่ (320, 210) รัศมี 12 px
    let paint = json!({ "radius": 0.05, "feather": 50, "flow": 100, "points": [[0.7, 0.7], [0.9, 0.7]] });
    let erase = json!({ "erase": true, "radius": 0.03, "feather": 0, "points": [[0.8, 0.7]] });
    let brush = |strokes: Value| json!({ "id": "b1", "area": { "kind": "brush" }, "adjust": { "exposure": 1.0 }, "amount": 100, "strokes": strokes });
    let save = |strokes: Value| {
        lib.try_call("save_photo_edit", json!({ "photoId": a, "settings": { "masks": [brush(strokes)] } }))
    };

    // เส้นที่รัศมีเกิน หรือไม่มีจุด ถูกปฏิเสธ
    for bad in [json!({ "radius": 0.8, "points": [[0.5, 0.5]] }), json!({ "radius": 0.05, "points": [] })] {
        assert_eq!(save(json!([bad])).unwrap_err().code, "INVALID_INPUT");
    }

    // ระบายแล้ว: บนเส้นสว่างขึ้น · นอกเส้น (ใกล้และไกล) เท่าเดิม
    let (on, kept, near, far) = ((320, 210), (290, 210), (320, 240), (40, 40));
    let original = |id: &str, at: (u32, u32)| pixel("original", id, at);
    save(json!([paint])).unwrap();
    for spot in [on, kept] {
        assert!(pixel("photo", &a, spot)[1] > original(&a, spot)[1] + 30, "ที่ระบายสว่างขึ้น {spot:?}");
    }
    for spot in [near, far] {
        assert!(same(pixel("photo", &a, spot), original(&a, spot)), "ที่ไม่ได้ระบายเท่าเดิม {spot:?}");
    }

    // ลบด้วยแปรง: จุดที่ลบกลับเป็นเดิม ส่วนที่เหลือของเส้นยังสว่าง
    save(json!([paint, erase])).unwrap();
    assert!(same(pixel("photo", &a, on), original(&a, on)), "ที่ลบกลับเป็นเดิม");
    let shown = pixel("photo", &a, kept);
    assert!(shown[1] > original(&a, kept)[1] + 30, "ส่วนที่ไม่ได้ลบยังสว่าง {shown:?}");
    let settings = lib.call("get_photo_details", json!({ "photoId": a }))["edit"]["settings"].clone();
    assert_eq!(settings["masks"][0]["strokes"].as_array().map(Vec::len), Some(2));
    assert_eq!(settings["masks"][0]["strokes"][1]["erase"], true);

    // สำเนาที่ส่งออกเหมือนที่แสดง
    let dest = lib.tmp.path().join("ส่งออกแปรง");
    std::fs::create_dir_all(&dest).unwrap();
    let plan = lib
        .call("preview_export", json!({ "selection": { "kind": "explicit", "photoIds": [a] }, "destination": dest }));
    lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    let out = image::load_from_memory(&std::fs::read(dest.join("a.jpg")).unwrap()).unwrap().to_rgb8();
    for spot in [on, kept, near, far] {
        let (p, q) = (out.get_pixel(spot.0, spot.1).0, pixel("photo", &a, spot));
        assert!(p.iter().zip(q).all(|(a, b)| a.abs_diff(b) <= 4), "{spot:?} ส่งออก {p:?} แสดง {q:?}");
    }

    // วางให้อีกรูป: แปรงล้วนตามไปที่เดิมบนภาพ · เส้นที่แก้บริเวณใบหน้า (ของรูปต้นทาง) ไม่ตามไป
    let mut both = settings.clone();
    let on_face = json!({ "id": "f1", "area": { "kind": "faces", "boxes": [[0.425, 0.2, 0.15, 0.2667]], "skin": true }, "adjust": { "exposure": 0.5 }, "amount": 100, "strokes": [erase] });
    both["masks"].as_array_mut().unwrap().push(on_face);
    let parts = json!({ "geometry": false, "light": false, "color": false, "masks": true });
    let to_b = json!({ "kind": "explicit", "photoIds": [b] });
    let r = lib.call("apply_photo_edits", json!({ "selection": to_b, "settings": both, "parts": parts }));
    assert_eq!(r["updated"].as_i64(), Some(1));
    let eb = lib.call("get_photo_details", json!({ "photoId": b }))["edit"]["settings"].clone();
    assert_eq!(eb["masks"][0]["strokes"], settings["masks"][0]["strokes"]);
    assert!(eb["masks"][1].get("strokes").is_none(), "{}", eb["masks"][1]);
    assert!(pixel("photo", &b, kept)[1] > original(&b, kept)[1] + 30, "รูป b สว่างที่เดียวกัน");
    assert!(same(pixel("photo", &b, on), original(&b, on)) && same(pixel("photo", &b, far), original(&b, far)));
    assert_eq!(tree_state(&root), before, "แปรงไม่แตะไฟล์ต้นฉบับ");
}

/// preset .xmp แบบที่ Lightroom Classic ส่งออก (ย่อ) — สมดุลแสงขาวแบบเพิ่ม/ลด HSL เส้นโค้ง และส่วนที่เรายังทำไม่ได้
const LIGHTROOM_XMP: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 7.0-c000">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
   crs:Version="17.0" crs:ProcessVersion="15.4" crs:WhiteBalance="Custom"
   crs:IncrementalTemperature="+12" crs:IncrementalTint="-6"
   crs:Exposure2012="+0.40" crs:Contrast2012="+10" crs:Shadows2012="+25"
   crs:Texture="+15" crs:Vibrance="+20"
   crs:LuminanceAdjustmentOrange="+30" crs:SaturationAdjustmentBlue="-25">
   <crs:Name><rdf:Alt><rdf:li xml:lang="x-default">PuriBright เทสต์</rdf:li></rdf:Alt></crs:Name>
   <crs:Look><rdf:Description crs:Name="Adobe Vivid" crs:Amount="1"/></crs:Look>
   <crs:ToneCurvePV2012><rdf:Seq><rdf:li>0, 12</rdf:li><rdf:li>128, 136</rdf:li><rdf:li>255, 250</rdf:li></rdf:Seq></crs:ToneCurvePV2012>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

#[test]
fn edit_presets_save_import_rename_delete_and_survive_restart() {
    let lib = Lib::new();
    assert_eq!(lib.call("list_edit_presets", json!({})), json!([]));

    // บันทึก: ต้องมีชื่อ และต้องปรับอะไรสักอย่าง
    let adjust = json!({ "exposure": 0.5, "lum": [0.0, 40.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], "parametric": [0.0, 10.0, 0.0, 0.0] });
    let err = lib.try_call("save_edit_preset", json!({ "name": "  ", "adjust": adjust })).unwrap_err();
    assert_eq!(err.code, "INVALID_INPUT");
    let err = lib.try_call("save_edit_preset", json!({ "name": "เปล่า", "adjust": {} })).unwrap_err();
    assert_eq!(err.code, "INVALID_INPUT");
    let mine = lib.call("save_edit_preset", json!({ "name": " ในอาคาร ไฟเหลือง ", "adjust": adjust }));
    assert_eq!((mine["name"].as_str(), mine["source"].as_str()), (Some("ในอาคาร ไฟเหลือง"), Some("user")));
    assert_eq!(mine["adjust"]["lum"][1].as_f64(), Some(40.0));

    // นำเข้า .xmp: ได้ค่าที่ทำได้ · ที่ทำไม่ได้แสดงตามจริง · ไฟล์ต้นทางไม่ถูกแตะ
    let dir = lib.photos().join("presets");
    std::fs::create_dir_all(&dir).unwrap();
    let xmp = dir.join("PuriBright.xmp");
    std::fs::write(&xmp, LIGHTROOM_XMP).unwrap();
    let imported = lib.call("import_lightroom_preset", json!({ "path": xmp.to_string_lossy() }));
    let a = &imported["adjust"];
    assert_eq!((imported["name"].as_str(), imported["source"].as_str()), (Some("PuriBright เทสต์"), Some("lightroom")));
    assert_eq!(
        (a["exposure"].as_f64(), a["shadows"].as_f64(), a["temperature"].as_f64()),
        (Some(0.4), Some(25.0), Some(12.0))
    );
    assert_eq!((a["lum"][1].as_f64(), a["sat"][5].as_f64()), (Some(30.0), Some(-25.0)));
    assert_eq!(a["curve"], json!([[0.0, 12.0], [128.0, 136.0], [255.0, 250.0]]));
    assert_eq!(imported["unsupported"], json!(["Profile “Adobe Vivid”"]), "Texture ทำตามได้แล้ว (ข้อ 27)");
    assert_eq!(a["texture"].as_f64(), Some(15.0));
    assert_eq!(std::fs::read_to_string(&xmp).unwrap(), LIGHTROOM_XMP);
    // ไฟล์ที่ไม่ใช่ preset หรือไม่มีอยู่ → ปฏิเสธพร้อมเหตุผล
    let photo = dir.join("not-a-preset.jpg");
    std::fs::write(&photo, jpeg_with_exif(64, 48, 1, "2026:11:21 10:00:00")).unwrap();
    let err = lib.try_call("import_lightroom_preset", json!({ "path": photo.to_string_lossy() })).unwrap_err();
    assert_eq!(err.code, "UNSUPPORTED_FORMAT");
    let err =
        lib.try_call("import_lightroom_preset", json!({ "path": dir.join("gone.xmp").to_string_lossy() })).unwrap_err();
    assert_eq!(err.code, "SOURCE_UNAVAILABLE");

    // ใช้ preset กับรูป แล้วลบ preset: รูปยังเก็บค่าที่แต่งไว้
    let root = lib.photos().join("2026-11-21 preset");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.jpg"), jpeg_with_exif(400, 300, 1, "2026:11:21 10:00:00")).unwrap();
    std::fs::write(root.join("b.jpg"), jpeg_with_exif(400, 300, 1, "2026:11:21 10:01:00")).unwrap();
    lib.import(&root, "single_event", |_| true);
    let photo_id = lib.photo_id("a.jpg");
    lib.call("save_photo_edit", json!({ "photoId": photo_id, "settings": { "adjust": imported["adjust"] } }));
    // ใช้ preset กับหลายรูปจากแถบเลือกรูป (แสง + สี): กรอบตัดของแต่ละรูปคงเดิม ได้ HSL และเส้นโค้งครบ
    let b = lib.photo_id("b.jpg");
    let crop = json!({ "x": 0.1, "y": 0.1, "w": 0.5, "h": 0.5 });
    lib.call(
        "save_photo_edit",
        json!({ "photoId": b, "settings": { "crop": crop, "adjust": { "saturation": -40.0 } } }),
    );
    let r = lib.call(
        "apply_photo_edits",
        json!({ "selection": { "kind": "explicit", "photoIds": [b] }, "settings": { "adjust": mine["adjust"] }, "parts": { "geometry": false, "light": true, "color": true } }),
    );
    assert_eq!(r["updated"].as_i64(), Some(1));
    let eb = lib.call("get_photo_details", json!({ "photoId": b }))["edit"]["settings"].clone();
    assert_eq!(eb["crop"], crop);
    assert_eq!(eb["adjust"], mine["adjust"], "แสงและสีเท่ากับ preset ทุกค่า รวม HSL และเส้นโค้ง");

    // ลำดับที่แสดงเรียงแบบพจนานุกรมไทยที่ UI · ที่นี่ตรวจแค่ว่ามีชื่อไหนบ้าง
    let names = |list: &Value| {
        let mut v =
            list.as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        v.sort();
        v
    };
    let list = lib.call("rename_edit_preset", json!({ "id": imported["id"], "name": "สว่างใส" }));
    assert_eq!(names(&list), ["สว่างใส", "ในอาคาร ไฟเหลือง"]);
    let err = lib.try_call("rename_edit_preset", json!({ "id": "missing", "name": "x" })).unwrap_err();
    assert_eq!(err.code, "NOT_FOUND");
    let list = lib.call("delete_edit_preset", json!({ "id": imported["id"] }));
    assert_eq!(names(&list), ["ในอาคาร ไฟเหลือง"]);
    let edit = lib.call("get_photo_details", json!({ "photoId": photo_id }))["edit"]["settings"].clone();
    assert_eq!(edit["adjust"]["lum"][1].as_f64(), Some(30.0), "ลบ preset แล้วรูปที่ใช้ไปไม่เปลี่ยน");

    // ปิดแล้วเปิดคลังใหม่: preset ยังอยู่ครบ
    let lib = lib.reopen();
    let list = lib.call("list_edit_presets", json!({}));
    assert_eq!(names(&list), ["ในอาคาร ไฟเหลือง"]);
    assert_eq!(list[0]["adjust"]["parametric"][1].as_f64(), Some(10.0));
}

#[test]
fn ai_tools_find_view_edit_apply_presets_and_undo_without_touching_files() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-21 งานบุญ AI");
    std::fs::create_dir_all(&root).unwrap();
    for (name, t) in [("a.jpg", "10:00"), ("b.jpg", "10:01"), ("c.jpg", "10:02")] {
        std::fs::write(root.join(name), jpeg_with_exif(400, 300, 1, &format!("2026:11:21 {t}:00"))).unwrap();
    }
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let (a, b, c) = (lib.photo_id("a.jpg"), lib.photo_id("b.jpg"), lib.photo_id("c.jpg"));
    let crop = json!({ "x": 0.1, "y": 0.1, "w": 0.5, "h": 0.5 });
    lib.call("save_photo_edit", json!({ "photoId": c, "settings": { "crop": crop } }));
    let (tools, turn) = puri_core::assistant::test_tools(&lib.app).unwrap();
    let text = |out: &puri_core::assistant::mcp::ToolOutput| {
        out.content.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n")
    };

    // ค้นรูปตามกิจกรรม/ชื่อไฟล์ และรายการกิจกรรม
    let found = tools.call("search_photos", json!({ "event": "งานบุญ" }));
    assert!(!found.is_error && text(&found).starts_with("3 photos match"), "{}", text(&found));
    assert!(text(&tools.call("search_photos", json!({ "text": "b.jpg" }))).contains(&b));
    assert!(text(&tools.call("list_events", json!({}))).contains("งานบุญ AI"));
    assert!(text(&tools.call("search_photos", json!({ "people": ["ไม่มีคนนี้"] }))).starts_with("No person named"));

    // ดูรูป: ได้ภาพ JPEG จริง (base64) ขนาดไม่เกินที่ขอ
    let seen = tools.call("view_photo", json!({ "photo_id": a, "size": 256 }));
    assert_eq!(seen.content[0]["type"], "image");
    assert_eq!(seen.content[0]["mimeType"], "image/jpeg");
    assert!(seen.content[0]["data"].as_str().unwrap().starts_with("/9j/"), "JPEG เริ่มด้วย FF D8 FF");
    assert!(tools.call("view_photo", json!({ "photo_id": "missing" })).is_error);

    // แต่งรูปเดียว (รวมค่าเข้ากับของเดิม) แล้วหลายรูป
    let out =
        tools.call("edit_photo", json!({ "photo_id": a, "adjust": { "exposure": 0.4, "levels": { "gamma": 1.2 } } }));
    assert!(!out.is_error, "{}", text(&out));
    let out = tools.call("edit_photo", json!({ "photo_id": a, "adjust": { "lum": [0, 30, 0, 0, 0, 0, 0, 0] } }));
    assert!(!out.is_error);
    let edit_of = |id: &str| lib.call("get_photo_details", json!({ "photoId": id }))["edit"]["settings"].clone();
    let ea = edit_of(&a);
    assert_eq!(
        (ea["adjust"]["exposure"].as_f64(), ea["adjust"]["levels"]["gamma"].as_f64(), ea["adjust"]["lum"][1].as_f64()),
        (Some(0.4), Some(1.2), Some(30.0))
    );
    assert_eq!(ea["adjust"]["levels"]["inWhite"].as_f64(), Some(255.0), "ค่าที่ไม่ได้ให้มาคงเดิม");
    let bad = tools.call("edit_photo", json!({ "photo_id": a, "adjust": { "exposure": 9 } }));
    assert!(bad.is_error, "ค่าเกินช่วงถูกปฏิเสธ");
    let out = tools.call("edit_photos", json!({ "photo_ids": [b, c], "adjust": { "temperature": 20 } }));
    assert_eq!(text(&out), "Edited 2 photos.");
    assert_eq!(edit_of(&c)["crop"], crop, "แต่งแสงสีไม่แตะกรอบตัดเดิม");

    // preset: บันทึกจากรูปที่แต่ง แล้วใช้กับรูปอื่น (แทนแสงสีทั้งชุด คงกรอบตัด)
    assert!(!tools.call("save_preset", json!({ "name": "AI สว่างใส", "photo_id": a })).is_error);
    assert!(text(&tools.call("list_presets", json!({}))).contains("AI สว่างใส"));
    let out = tools.call("apply_preset", json!({ "preset": "AI สว่างใส", "photo_ids": [c] }));
    assert_eq!(text(&out), "Applied “AI สว่างใส” to 1 photos.");
    let ec = edit_of(&c);
    assert_eq!(
        (ec["crop"].clone(), ec["adjust"]["temperature"].as_f64(), ec["adjust"]["exposure"].as_f64()),
        (crop.clone(), Some(0.0), Some(0.4))
    );

    // แสดงรูปในแชต และเหตุการณ์ของรอบ
    assert!(!tools.call("show_photos", json!({ "photo_ids": [a, b], "title": "ที่แต่ง" })).is_error);
    let events = lib.call("ai_events", json!({ "turnId": turn, "after": 0 }));
    let kinds: Vec<&str> = events["events"].as_array().unwrap().iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert!(
        kinds.contains(&"tool")
            && kinds.contains(&"toolDone")
            && kinds.contains(&"changed")
            && kinds.contains(&"photos")
    );
    let photos = events["events"].as_array().unwrap().iter().find(|e| e["kind"] == "photos").unwrap().clone();
    assert_eq!(photos["photoIds"], json!([a, b]));

    // ย้อนทุกการแก้ของรอบ: a, b กลับเป็นไม่แต่ง · c กลับเป็นแค่กรอบตัดเดิม · preset ที่บันทึกยังอยู่ (ผู้ใช้ลบเองได้)
    assert_eq!(lib.call("ai_undo", json!({ "turnId": turn })), json!(3));
    assert!(lib.call("get_photo_details", json!({ "photoId": a }))["edit"].is_null());
    assert!(lib.call("get_photo_details", json!({ "photoId": b }))["edit"].is_null());
    assert_eq!(edit_of(&c), json!({ "rotate": 0, "straighten": 0.0, "crop": crop, "adjust": edit_of(&c)["adjust"] }));
    assert_eq!(edit_of(&c)["adjust"]["temperature"].as_f64(), Some(0.0));
    assert_eq!(edit_of(&c)["adjust"]["exposure"].as_f64(), Some(0.0));
    assert_eq!(tree_state(&root), before, "AI ไม่แตะไฟล์ต้นฉบับ");
}

#[test]
fn ai_generated_images_are_saved_tidily_and_remember_where_they_came_from() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-21 งาน/กฐิน");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("IMG_1.jpg"), jpeg_with_exif(400, 300, 1, "2026:11:21 10:00:00")).unwrap();
    lib.import(&root, "single_event", |_| true);
    let before = tree_state(&root);
    let source = lib.photo_id("IMG_1.jpg");

    // ภาพที่ "AI สร้าง" (PNG แบบที่ Codex ให้มา) → JPEG ในโฟลเดอร์ของกิจกรรม ชื่อไม่ชนกัน
    let out = lib.photos().join("ภาพจาก AI").join("งาน กฐิน");
    let png = |blue: u8| {
        let img = image::RgbImage::from_fn(96, 64, |x, y| image::Rgb([x as u8 * 2, y as u8 * 3, blue]));
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut buf, image::ImageFormat::Png).unwrap();
        buf.into_inner()
    };
    let first = puri_core::assistant::generate::test_save(&lib.app, &source, &png(120), &out, "ภาพวาดสีน้ำ").unwrap();
    let second =
        puri_core::assistant::generate::test_save(&lib.app, &source, &png(30), &out, "ภาพวาดสีน้ำ อีกแบบ").unwrap();
    assert_eq!(first.file_name().unwrap(), "IMG_1-ai-1.jpg");
    assert_eq!(second.file_name().unwrap(), "IMG_1-ai-2.jpg");
    assert_eq!(&std::fs::read(&first).unwrap()[..3], &[0xFF, 0xD8, 0xFF], "เป็น JPEG");
    assert!(std::fs::read_dir(&out).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".part")));

    // เข้าคลังแล้วรู้ที่มา: รูปต้นทาง prompt แม่แบบ AI ที่ใช้
    lib.import(&out, "single_event", |_| true);
    let made = lib.photo_id("IMG_1-ai-1.jpg");
    let origin = lib.call("get_photo_details", json!({ "photoId": made }))["aiOrigin"].clone();
    assert_eq!(origin["sourcePhotoId"], json!(source));
    assert_eq!(
        (origin["sourceFilename"].as_str(), origin["prompt"].as_str(), origin["template"].as_str()),
        (Some("IMG_1.jpg"), Some("ภาพวาดสีน้ำ"), Some("สีน้ำ"))
    );
    assert!(lib.call("get_photo_details", json!({ "photoId": source }))["aiOrigin"].is_null(), "รูปต้นทางไม่ใช่ภาพจาก AI");
    // ภาพที่สองมีที่มาของตัวเอง (ผูกด้วย SHA-256 ของไฟล์ ไม่ใช่ path — ย้ายโฟลเดอร์แล้วยังรู้ที่มา)
    let moved = lib.call("get_photo_details", json!({ "photoId": lib.photo_id("IMG_1-ai-2.jpg") }))["aiOrigin"].clone();
    assert_eq!(moved["prompt"], "ภาพวาดสีน้ำ อีกแบบ");
    assert_eq!(tree_state(&root), before, "ไฟล์ต้นฉบับไม่ถูกแตะ");
}

#[test]
fn ai_matches_photos_to_a_reference_look() {
    use puri_core::assistant::{look, Reference};
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-21 ภาพตัวอย่าง");
    std::fs::create_dir_all(&root).unwrap();
    // ภาพคล้ายภาพถ่าย: ส่วนบนสีต่าง ๆ (ต่างกันเล็กน้อยแต่ละภาพ) ส่วนล่างเป็นสีเทาไล่ความสว่าง (เหมือนผนัง/เสื้อขาว)
    let photo = |shift: u8| {
        let img = image::RgbImage::from_fn(320, 240, |x, y| {
            let (t, s) = (x as f64 / 319.0, y as f64 / 239.0);
            if y >= 150 {
                let g = (20.0 + 225.0 * t) as u8;
                return image::Rgb([g, g, g]);
            }
            image::Rgb([
                (30.0 + 190.0 * t) as u8,
                ((40.0 + 150.0 * s) as u8).wrapping_add(shift),
                (60.0 + 120.0 * (1.0 - t) * s) as u8,
            ])
        });
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode_image(&img).unwrap();
        out
    };
    for (name, shift) in [("ref.jpg", 0u8), ("a.jpg", 20), ("b.jpg", 35)] {
        std::fs::write(root.join(name), photo(shift)).unwrap();
    }
    lib.import(&root, "single_event", |_| true);
    let (r, a) = (lib.photo_id("ref.jpg"), lib.photo_id("a.jpg"));
    // ภาพตัวอย่าง: สว่าง อุ่น สีจาง เงาออกฟ้า (แต่งในแอป)
    let film = json!({ "exposure": 0.6, "temperature": 35, "saturation": -25, "grading": { "shadows": { "hue": 200, "sat": 35, "lum": 0 } } });
    lib.call("save_photo_edit", json!({ "photoId": r, "settings": { "adjust": film } }));
    let measure = |id: &str| {
        let asset = puri_core::api::asset(&lib.app, &format!("photo/{id}")).unwrap();
        look::measure(&image::load_from_memory(&asset.bytes).unwrap().thumbnail(256, 256).to_rgb8())
    };
    let reference = measure(&r);
    let warmth = |l: &look::Look| l.cast.map(|c| c.1).unwrap_or(0.0);
    let gap = |l: &look::Look| {
        (l.l[2] - reference.l[2]).abs() + (warmth(l) - warmth(&reference)).abs() + (l.chroma - reference.chroma).abs()
    };
    let before = gap(&measure(&a));

    let (tools, turn) =
        puri_core::assistant::test_tools_with(&lib.app, Some(Reference::Photo { photo_id: r.clone() })).unwrap();
    let text = |out: &puri_core::assistant::mcp::ToolOutput| {
        out.content.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n")
    };
    let names: Vec<&str> = tools.tools().iter().map(|t| t.name).collect();
    assert!(names.contains(&"view_reference") && names.contains(&"compare_to_reference"));
    let seen = tools.call("view_reference", json!({ "size": 256 }));
    assert_eq!(seen.content[0]["type"], "image");
    assert!(
        text(&seen).contains("Reference image “ref.jpg”") && text(&seen).contains("Measured look"),
        "{}",
        text(&seen)
    );

    // ค่าที่เสนอ (เป็น JSON ท้ายข้อความ) ใช้กับ edit_photo ได้ตรง ๆ และทำให้ลุคใกล้ภาพตัวอย่างมาก
    let suggested = |id: &str| {
        let compared = text(&tools.call("compare_to_reference", json!({ "photo_id": id })));
        assert!(compared.contains("Distance to the reference"), "{compared}");
        serde_json::from_str::<serde_json::Value>(&compared[compared.rfind("): ").unwrap() + 3..]).unwrap()
    };
    let patch = suggested(&a);
    assert!(patch["exposure"].as_f64().unwrap() > 0.2 && patch["temperature"].as_f64().unwrap() > 5.0, "{patch}");
    let out = tools.call("edit_photo", json!({ "photo_id": a, "adjust": patch }));
    assert!(!out.is_error, "{}", text(&out));
    let after = gap(&measure(&a));
    assert!(after < before / 3.0, "ห่างจากภาพตัวอย่าง ก่อน {before:.1} หลัง {after:.1}");
    // ถามซ้ำหลังใส่ค่าแล้วได้ค่าเดิม (เดิมเสนอส่วนเพิ่มบนภาพที่แต่งแล้ว จึงสะสมแรงขึ้นทุกรอบ)
    assert_eq!(suggested(&a), patch);
    // ย้อนได้เหมือนการแก้อื่นของ AI
    assert_eq!(lib.call("ai_undo", json!({ "turnId": turn })), json!(1));
    assert!(lib.call("get_photo_details", json!({ "photoId": a }))["edit"].is_null());

    // ภาพตัวอย่างเป็นไฟล์จากที่อื่นได้ (PNG) · ไฟล์ที่ไม่ใช่ภาพ/ไม่มีอยู่ ถูกปฏิเสธพร้อมเหตุผล
    let png = lib.photos().join("look.png");
    image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(64, 48, |x, _| image::Rgb([200, 120 + x as u8, 60])))
        .save(&png)
        .unwrap();
    let (tools, _) =
        puri_core::assistant::test_tools_with(&lib.app, Some(Reference::File { path: png.to_string_lossy().into() }))
            .unwrap();
    assert!(text(&tools.call("view_reference", json!({}))).contains("“look.png”"));
    // ไม่รู้ค่าที่แต่งของภาพตัวอย่าง: ค้นหาจากตัวเลขของภาพ และบอกว่าคอนทราสต์/ความอิ่มสีขึ้นกับเนื้อหา
    let measured = text(&tools.call("compare_to_reference", json!({ "photo_id": a })));
    assert!(measured.contains("depend on the subject") && !measured.contains("was edited in the app"), "{measured}");
    let (tools, _) = puri_core::assistant::test_tools_with(
        &lib.app,
        Some(Reference::File { path: lib.photos().join("gone.png").to_string_lossy().into() }),
    )
    .unwrap();
    assert!(tools.call("view_reference", json!({})).is_error);
    let err = lib
        .try_call("ai_start", json!({ "provider": "claude", "messages": [{ "role": "user", "text": "แต่งตามนี้" }], "reference": { "kind": "file", "path": "/nope/x.gif" } }))
        .unwrap_err();
    assert_eq!(err.code, "UNSUPPORTED_FORMAT");

    // รูปที่เลือก → รหัสและชื่อไฟล์ (ให้หน้าต่างแสดงให้เลือกภาพตัวอย่าง)
    let sel = lib.call("selection_photos", json!({ "selection": { "kind": "explicit", "photoIds": [r, a] } }));
    assert_eq!(sel["total"], 2);
    assert_eq!(sel["items"][0]["filename"], "ref.jpg");
}

#[test]
fn t27b_export_refuses_source_changed_since_import_and_cancel_keeps_finished_copies() {
    let lib = Lib::new();
    let (root, dest) = export_fixture(&lib);
    let ids: Vec<Value> = arr(&lib.query(json!({}))["items"]).iter().map(|i| i["id"].clone()).collect();
    // ไฟล์ถูกแก้หลังเพิ่มเข้าคลังและยังไม่ได้ตรวจรูปใหม่: ไม่อ้างว่าเป็นสำเนาของรุ่นที่รู้จัก
    std::fs::write(root.join("2026-11-18 งานเช้า/IMG_0002.jpg"), jpeg_bytes(20, 20, 250)).unwrap();
    let (_, report) = run_export(&lib, json!({ "kind": "explicit", "photoIds": ids.clone() }), &dest);
    assert_eq!((report["copied"].as_i64(), report["failed"].as_i64()), (Some(2), Some(1)));
    let failed = arr(&report["items"]).iter().find(|i| i["status"] == "failed").unwrap();
    assert_eq!(failed["filename"], "IMG_0002.jpg");
    assert!(!dest.join("IMG_0002.jpg").exists());

    // ยกเลิกงานที่ยังรอคิว: ทุกรายการถูกรายงานว่ายกเลิก ไม่มีไฟล์ถูกสร้าง
    let dest2 = lib.tmp.path().join("ยกเลิก");
    std::fs::create_dir_all(&dest2).unwrap();
    let plan = lib
        .call("preview_export", json!({ "selection": { "kind": "explicit", "photoIds": ids }, "destination": dest2 }));
    let job = lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    assert_eq!(lib.call("cancel_job", json!({ "jobId": job["id"] }))["state"], "cancelled");
    lib.run_jobs();
    let report = lib.call("get_export_report", json!({ "jobId": job["id"] }));
    assert_eq!(report["cancelled"], 3);
    assert_eq!(std::fs::read_dir(&dest2).unwrap().count(), 0);
}

#[test]
fn t26_select_all_results_is_a_frozen_snapshot_beyond_the_loaded_page() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-18 งานใหญ่");
    for i in 0..7 {
        write_jpeg(&root.join(format!("IMG_{i:04}.jpg")), i as u8);
    }
    let result = lib.import(&root, "single_event", |_| true);

    // UI โหลดหน้าแรกแค่ 3 รูป
    let page = lib.query(json!({ "limit": 3 }));
    assert_eq!(arr(&page["items"]).len(), 3);
    assert_eq!(page["total"], 7);
    let page2 = lib.query(json!({ "limit": 3, "cursor": page["nextCursor"] }));
    assert_eq!(names(&page2), ["IMG_0003.jpg", "IMG_0004.jpg", "IMG_0005.jpg"], "หน้าถัดไปไม่วนผลเดิม");

    let snapshot = lib.call("create_selection", json!({ "personIds": [], "personMode": "all", "eventIds": [], "faceFilter": "any", "sort": "filename", "limit": 3 }));
    assert_eq!(snapshot["count"], 7, "เลือกผลค้นหาทั้งหมด ไม่ใช่แค่หน้าที่โหลด");

    // มีรูปใหม่เข้ามาหลังเลือก: ต้องไม่เข้าชุดส่งออกเอง
    write_jpeg(&root.join("IMG_9999.jpg"), 99);
    lib.call("rescan_event", json!({ "eventId": result["eventIds"][0] }));
    lib.run_jobs();
    assert_eq!(lib.query(json!({}))["total"], 8);

    let dest = lib.tmp.path().join("out");
    std::fs::create_dir_all(&dest).unwrap();
    let excluded = lib.photo_id("IMG_0000.jpg");
    let (plan, report) = run_export(
        &lib,
        json!({ "kind": "snapshot", "selectionToken": snapshot["selectionToken"], "excludedPhotoIds": [excluded] }),
        &dest,
    );
    assert_eq!(plan["inputCount"], 6);
    assert_eq!(report["copied"], 6);
    assert!(
        !dest.join("IMG_9999.jpg").exists()
            && !dest.join("IMG_0000.jpg").exists()
            && dest.join("IMG_0006.jpg").exists()
    );
    let stale = lib.try_call("preview_export", json!({ "selection": { "kind": "snapshot", "selectionToken": "nope", "excludedPhotoIds": [] }, "destination": dest }));
    assert_eq!(stale.unwrap_err().code, "PREVIEW_STALE");
}

#[test]
fn t30_thai_and_special_character_search_is_literal() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-18 งานค้นหา");
    // Windows ไม่ยอมให้ชื่อไฟล์มีเครื่องหมาย " จึงทดสอบชื่อนั้นเฉพาะระบบที่สร้างไฟล์ได้
    let quoted = (!cfg!(windows)).then_some("it's \"quoted\".jpg");
    let names: Vec<&str> =
        ["ภูริ.jpg", "100%_done.jpg", "100x_done.jpg", "น้ำ.jpg", "นำ.jpg", "😀 emoji.jpg", "'; DROP TABLE photos;--.jpg"]
            .into_iter()
            .chain(quoted)
            .collect();
    for name in &names {
        write_jpeg(&root.join(name), name.len() as u8);
    }
    lib.import(&root, "single_event", |_| true);
    assert_eq!(lib.query(json!({}))["total"], names.len());

    assert_eq!(lib.filenames(json!({ "text": "ภู" })), ["ภูริ.jpg"], "คำไทยสั้นสองตัวอักษรค้นแบบ substring ได้");
    assert_eq!(lib.filenames(json!({ "text": "100%" })), ["100%_done.jpg"], "% เป็นตัวอักษรธรรมดา ไม่ใช่ wildcard");
    assert_eq!(lib.filenames(json!({ "text": "0%_d" })), ["100%_done.jpg"], "_ เป็นตัวอักษรธรรมดา");
    if let Some(quoted) = quoted {
        assert_eq!(lib.filenames(json!({ "text": "\"quoted\"" })), [quoted]);
    }
    assert_eq!(lib.filenames(json!({ "text": "น้ำ" })), ["น้ำ.jpg"], "ไม่ตัดวรรณยุกต์เพื่อให้ตรงมากขึ้น");
    assert_eq!(lib.filenames(json!({ "text": "นำ" })), ["นำ.jpg"]);
    assert_eq!(lib.filenames(json!({ "text": "😀" })), ["😀 emoji.jpg"]);
    assert_eq!(
        lib.filenames(json!({ "text": "DROP TABLE" })),
        ["'; DROP TABLE photos;--.jpg"],
        "ข้อความไม่ถูกตีความเป็นคำสั่ง"
    );
    assert_eq!(lib.query(json!({}))["total"], names.len());
    assert_eq!(lib.query(json!({ "text": "งานค้นหา" }))["total"], names.len(), "ค้นจากชื่อกิจกรรมได้");
    assert_eq!(lib.query(json!({ "text": "ไม่มีคำนี้" }))["total"], 0);

    // ชื่อบุคคล ชื่อเล่น และชื่ออื่น
    let person = lib.label("ภูริ.jpg", 0.1, ("name", "พระมหาอนวัช"))["createdPerson"].clone();
    let detail = lib.call("get_person", json!({ "personId": person["id"] }));
    lib.call(
        "save_person",
        json!({ "requestId": new_id(), "personId": person["id"], "expectedVersion": detail["recordVersion"],
                "displayName": "พระมหาอนวัช", "nickname": "หลวงพี่วัช", "aliases": ["Anawat", "ท่านวัช"] }),
    );
    for q in ["มหาอน", "หลวงพี่วัช", "anawat", "ท่านวัช"] {
        assert_eq!(lib.filenames(json!({ "text": q })), ["ภูริ.jpg"], "ค้นด้วย {q}");
        assert_eq!(arr(&lib.call("list_people", json!({ "text": q }))).len(), 1, "รายชื่อค้นด้วย {q}");
    }
    let s = lib.call("search_suggestions", json!({ "text": "ภู" }));
    assert_eq!((arr(&s["people"]).len(), arr(&s["events"]).len(), arr(&s["files"]).len()), (0, 0, 1));
    let s = lib.call("search_suggestions", json!({ "text": "อนวัช" }));
    assert_eq!(s["people"][0]["displayName"], "พระมหาอนวัช");
}

#[test]
fn t34_original_files_are_never_modified_by_any_workflow() {
    let lib = Lib::new();
    let root = year_folder(&lib);
    std::fs::write(root.join("691116 ต้อนรับคณะญาติโยม/rotated.jpg"), jpeg_with_exif(90, 60, 8, "2026:11:16 07:00:00"))
        .unwrap();
    std::fs::write(root.join("691116 ต้อนรับคณะญาติโยม/broken.jpg"), b"junk").unwrap();
    let before = tree_state(&root);
    let dirs_before: Vec<_> = walkdir::WalkDir::new(&root).into_iter().map(|e| e.unwrap().into_path()).collect();

    let result = lib.import(&root, "child_events", |_| true);
    let event_id = result["eventIds"][0].clone();
    let detail = lib.call("get_event", json!({ "eventId": event_id.clone() }));
    lib.call("update_event", json!({ "eventId": event_id.clone(), "expectedVersion": detail["recordVersion"], "title": "ชื่อใหม่ในแอป", "eventDate": "2026-01-02", "notes": "หมายเหตุ" }));
    lib.label("IMG_0001.jpg", 0.1, ("name", "คุณกานต์"));
    lib.label("rotated.jpg", 0.1, ("name", "คุณเมย์"));
    for item in arr(&lib.query(json!({}))["items"]) {
        let id = item["id"].as_str().unwrap();
        let _ = puri_core::api::asset(&lib.app, &format!("thumb/{id}"));
        let _ = puri_core::api::asset(&lib.app, &format!("photo/{id}"));
        lib.call("get_photo_details", json!({ "photoId": id }));
        lib.call("reveal_photo", json!({ "photoId": id }));
    }
    for face in 0..lib.count("SELECT COUNT(*) FROM faces") {
        let conn = rusqlite::Connection::open(lib.tmp.path().join("data/library.sqlite")).unwrap();
        let id: String =
            conn.query_row("SELECT id FROM faces ORDER BY id LIMIT 1 OFFSET ?1", [face], |r| r.get(0)).unwrap();
        puri_core::api::asset(&lib.app, &format!("face/{id}")).unwrap();
    }
    lib.call("rescan_event", json!({ "eventId": event_id }));
    lib.run_jobs();
    let dest = lib.tmp.path().join("out");
    std::fs::create_dir_all(&dest).unwrap();
    let ids: Vec<Value> = arr(&lib.query(json!({}))["items"]).iter().map(|i| i["id"].clone()).collect();
    run_export(&lib, json!({ "kind": "explicit", "photoIds": ids }), &dest);
    let lib = lib.reopen();
    lib.run_jobs();

    assert_eq!(tree_state(&root), before, "ไม่มี byte หรือเวลาแก้ไขของต้นฉบับเปลี่ยน");
    let dirs_after: Vec<_> = walkdir::WalkDir::new(&root).into_iter().map(|e| e.unwrap().into_path()).collect();
    assert_eq!(dirs_after, dirs_before, "ไม่มีไฟล์หรือโฟลเดอร์ถูกเพิ่ม ลบ หรือเปลี่ยนชื่อในโฟลเดอร์ต้นทาง");
    // ชื่อกิจกรรมที่แก้ในแอปไม่เปลี่ยนชื่อโฟลเดอร์จริง
    assert!(arr(&lib.call("list_events", json!({ "text": "ชื่อใหม่ในแอป" }))).len() == 1);
}

#[test]
fn t36_t37_pins_recents_and_coappearance_survive_restart() {
    let lib = Lib::new();
    let (a, b) = people_fixture(&lib);
    let c = lib.call("save_person", json!({ "requestId": new_id(), "displayName": "คนไม่มีรูป" }))["id"]
        .as_str()
        .unwrap()
        .to_string();

    // ยังไม่มี pin: ค่าเริ่มต้นคือเปิดล่าสุด และไม่มีคนตัวอย่าง
    let home = lib.call("list_home_people", json!({}));
    assert_eq!(home["tab"], "recent");
    assert_eq!((arr(&home["pinned"]).len(), arr(&home["recent"]).len()), (0, 0));
    // อ่านข้อมูล/ดูเร็วโดยไม่ได้เรียก record_person_view ไม่แก้ "เปิดล่าสุด"
    lib.call("get_person", json!({ "personId": a.clone() }));
    lib.call("get_person_quick_view", json!({ "personId": a.clone() }));
    assert_eq!(arr(&lib.call("list_home_people", json!({}))["recent"]).len(), 0);

    lib.call("set_person_pinned", json!({ "personId": b.clone(), "pinned": true }));
    lib.call("set_person_pinned", json!({ "personId": a.clone(), "pinned": true }));
    lib.call("set_person_pinned", json!({ "personId": a.clone(), "pinned": true })); // กดซ้ำไม่ซ้ำแถว
    lib.call("record_person_view", json!({ "personId": c.clone() }));
    lib.call("record_person_view", json!({ "personId": a.clone() }));
    lib.call("record_person_view", json!({ "personId": c.clone() }));
    let counts_before = lib.call("get_person", json!({ "personId": a.clone() }))["confirmedPhotoCount"].clone();

    let lib = lib.reopen();
    let home = lib.call("list_home_people", json!({}));
    assert_eq!(home["tab"], "pinned", "มี pin แล้วและยังไม่เคยเลือกแท็บ → ปักหมุด");
    let ids = |v: &Value| arr(v).iter().map(|p| p["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(ids(&home["pinned"]), [b.clone(), a.clone()], "เรียงตามเวลาที่ปักหมุด");
    assert_eq!(ids(&home["recent"]), [c.clone(), a.clone()], "เปิดล่าสุดอยู่หน้า ไม่ซ้ำคน");
    assert_eq!(
        lib.call("get_person", json!({ "personId": a.clone() }))["confirmedPhotoCount"],
        counts_before,
        "pin ไม่เพิ่มจำนวนรูป"
    );
    lib.call("set_home_people_tab", json!({ "tab": "recent" }));
    let lib = lib.reopen();
    assert_eq!(lib.call("list_home_people", json!({}))["tab"], "recent", "จำแท็บที่ผู้ใช้เลือก");

    // เก็บบุคคล: หายจากแถวปกติแต่ pin ยังอยู่เพื่อคืนกลับ
    lib.call("set_person_archived", json!({ "personId": b.clone(), "archived": true }));
    assert_eq!(ids(&lib.call("list_home_people", json!({}))["pinned"]), std::slice::from_ref(&a));
    assert_eq!(arr(&lib.call("list_people", json!({}))).len(), 2);
    assert_eq!(arr(&lib.call("list_people", json!({ "includeArchived": true }))).len(), 3);
    // ปรากฏร่วมในภาพไม่เสนอคนที่เก็บไว้
    assert_eq!(arr(&lib.call("get_person_quick_view", json!({ "personId": a.clone() }))["coappearances"]).len(), 0);
    lib.call("set_person_archived", json!({ "personId": b.clone(), "archived": false }));
    assert_eq!(ids(&lib.call("list_home_people", json!({}))["pinned"]), [b.clone(), a.clone()]);

    // T37: ปรากฏร่วมในภาพ — นับรูปไม่ซ้ำจากคำยืนยัน ไม่รวมตัวเอง และจำนวนตรงกับผล AND
    let quick = lib.call("get_person_quick_view", json!({ "personId": a.clone() }));
    assert_eq!(quick["person"]["confirmedPhotoCount"], 2);
    assert_eq!(quick["confirmedEventCount"], 1);
    assert_eq!(quick["hasConfirmedFaces"], true);
    assert_eq!(quick["scope"], "all_events");
    assert_eq!(arr(&quick["recentPhotos"]).len(), 2);
    let co = arr(&quick["coappearances"]);
    assert_eq!(co.len(), 1);
    assert_eq!(co[0]["person"]["id"], b.as_str());
    let shared = co[0]["sharedPhotoCount"].as_i64().unwrap();
    let and = lib.query(json!({ "personIds": [a.clone(), b.clone()], "personMode": "all" }));
    assert_eq!(and["total"], shared, "กดคนร่วม → ผล AND ต้องเท่ากับจำนวนที่แสดง");
    // เพิ่มหน้าที่สองของ B ในรูปเดียวกัน: จำนวนร่วมไม่เพิ่ม
    lib.label("both.jpg", 0.3, ("id", &b));
    assert_eq!(
        lib.call("get_person_quick_view", json!({ "personId": a }))["coappearances"][0]["sharedPhotoCount"],
        shared
    );
    let empty = lib.call("get_person_quick_view", json!({ "personId": c }));
    assert_eq!(empty["hasConfirmedFaces"], false, "ระเบียนคนเปล่าไม่ได้ป้ายยืนยัน");
}

#[test]
fn library_open_rules() {
    // ไฟล์ SQLite อื่น (เช่นฐานของรุ่น Python) ต้องไม่ถูกเปิดเป็นคลังและไม่ถูกแก้
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::create_dir_all(tmp.path().join("data")).unwrap();
    let foreign = tmp.path().join("data/library.sqlite");
    {
        let conn = rusqlite::Connection::open(&foreign).unwrap();
        conn.execute_batch(
            "CREATE TABLE persons (id INTEGER PRIMARY KEY, name TEXT); INSERT INTO persons(name) VALUES ('x');",
        )
        .unwrap();
    }
    let bytes_before = std::fs::read(&foreign).unwrap();
    let open = |dir: &Path| {
        puri_core::App::open(puri_core::Options {
            data_dir: dir.join("data"),
            cache_dir: dir.join("cache"),
            sink: std::sync::Arc::new(puri_core::NoopSink),
            folder_picker: "native",
            start_worker: false,
            face_engine: None,
            face_engine_unavailable: "",
            subject_engine: None,
        })
    };
    assert_eq!(open(tmp.path()).err().unwrap().code, "DATABASE_CORRUPT");
    assert_eq!(std::fs::read(&foreign).unwrap(), bytes_before, "ไฟล์ที่ไม่ใช่คลังของเราไม่ถูกแตะ");

    // คลังที่สร้างด้วยแอปรุ่นใหม่กว่า: ปฏิเสธ ไม่ downgrade
    let lib = Lib::new();
    let dir = lib.tmp.path().to_path_buf();
    // คลังเดียวกันเปิดซ้อนไม่ได้
    assert_eq!(open(&dir).err().unwrap().code, "LIBRARY_LOCKED");
    lib.app.shutdown();
    let Lib { tmp: keep, app, .. } = lib;
    drop(app);
    rusqlite::Connection::open(dir.join("data/library.sqlite"))
        .unwrap()
        .pragma_update(None, "user_version", 999)
        .unwrap();
    // เทสต์อื่นที่รันพร้อมกันอาจ fork process ลูกตอนคลังเดิมกำลังปิด (ลูกถือตัวล็อกไว้ชั่วครู่จนถึง exec): รอล็อกคลายก่อน
    let mut result = open(&dir);
    for _ in 0..100 {
        if !matches!(&result, Err(e) if e.code == "LIBRARY_LOCKED") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        result = open(&dir);
    }
    assert_eq!(result.err().unwrap().code, "LIBRARY_TOO_NEW");
    drop(keep);
}

#[test]
fn ipc_contract_matches_typescript_command_table() {
    let ts = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/lib/ipc/types.ts")).unwrap();
    let table = ts.split("export interface Commands {").nth(1).unwrap().split("\n}\n").next().unwrap();
    let mut ts_names: Vec<&str> = table
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("/**") && !l.starts_with('*') && !l.starts_with("//"))
        .filter_map(|l| l.split_once(": [").map(|(name, _)| name))
        .collect();
    let mut rust_names = puri_core::api::COMMAND_NAMES.to_vec();
    ts_names.sort();
    rust_names.sort();
    assert_eq!(ts_names, rust_names, "ตารางคำสั่งใน types.ts ต้องตรงกับ COMMAND_NAMES");

    // ทุกชื่อใน COMMAND_NAMES ต้องรู้จักจริง (ผิดที่ argument ได้ แต่ต้องไม่ใช่ "ไม่รู้จักคำสั่ง")
    let lib = Lib::new();
    for name in puri_core::api::COMMAND_NAMES {
        if let Err(e) = lib.try_call(name, json!({})) {
            assert!(!e.message.contains("unknown variant"), "{name}: {e}");
        }
    }
    let unknown = lib.try_call("run_sql", json!({ "sql": "DROP TABLE photos" })).unwrap_err();
    assert_eq!(unknown.code, "INVALID_INPUT", "ไม่มีคำสั่ง SQL/shell อิสระ");
    let caps = lib.call("get_capabilities", json!({}));
    assert_eq!(caps["imageFormats"], json!(["jpg", "jpeg", "png", "heic", "heif", "hif"]));
    assert_eq!(caps["faceAnalysis"]["available"], false, "build ที่ไม่มีตัววิเคราะห์ต้องบอกตามจริง");
    assert_eq!(caps["faceAnalysis"]["state"], "unsupported");
    // asset รับเฉพาะ ID ทึบ: path traversal ไม่ถูกตีความเป็นตำแหน่งไฟล์
    assert!(puri_core::api::asset(&lib.app, "photo/../../etc/passwd").is_err());
    assert!(puri_core::api::asset(&lib.app, "photo//etc/passwd").is_err());
}

/// สีที่ล้างจาก RAW เปลี่ยนในรุ่นใหม่ (DECISIONS ข้อ 77): ภาพใน cache ที่สร้างด้วยสีเดิมถูกสร้างใหม่ตอนขอดู · ไดรฟ์ไม่ได้ต่อ = ยังเห็น
/// ภาพเดิม · ภาพของ JPEG ไม่ถูกแตะ · ส่วนที่เติมไว้ของรูป RAW ถูกลบ (ปะลงบนสีใหม่แล้วเห็นรอยต่อ)
#[test]
fn raw_pictures_made_with_the_old_colors_are_made_again() {
    fn files_in(dir: &Path) -> Vec<std::path::PathBuf> {
        let entries = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
        entries.flat_map(|p| if p.is_dir() { files_in(&p) } else { vec![p] }).collect()
    }
    let lib = Lib::new();
    let root = lib.photos().join("2026-12-27 สีใหม่");
    std::fs::create_dir_all(&root).unwrap();
    write_jpeg(&root.join("J001.jpg"), 60);
    let scene = |shade: f32| {
        puri_core::raw::Linear::from_fn(96, 64, move |x, _| image::Rgb([0.3 * shade, 0.12, 0.3 * x as f32 / 95.0]))
    };
    for (name, shade) in [("R001.dng", 1.0), ("R002.dng", 0.5)] {
        std::fs::write(root.join(name), puri_core::raw::test_dng(&scene(shade), 1, "2026:12:27 10:20:30")).unwrap();
    }
    let preview = lib.preview(&root);
    let drafts = drafts_of(&preview, "single_event", |_| true);
    lib.call(
        "commit_import",
        json!({ "previewId": preview["previewId"], "requestId": new_id(), "mode": "single_event", "drafts": drafts,
                "analyzeFaces": false, "watch": false, "includeRaw": true }),
    );
    lib.run_jobs();
    // รูป RAW ที่แต่งแล้ว รูป RAW ที่ยังไม่แต่ง และ JPEG ที่แต่งแล้ว
    let [edited, plain, jpg] = ["R001.dng", "R002.dng", "J001.jpg"].map(|n| lib.photo_id(n));
    for id in [&edited, &jpg] {
        lib.call("save_photo_edit", json!({ "photoId": id, "settings": { "adjust": { "exposure": 0.5 } } }));
    }
    let shown = |lib: &Lib, id: &str| -> Vec<Vec<u8>> {
        let kinds = ["thumb", "photo", "original"].iter();
        kinds.map(|k| puri_core::api::asset(&lib.app, &format!("{k}/{id}")).unwrap().bytes).collect()
    };
    let [real_edited, real_plain, real_jpg] = [&edited, &plain, &jpg].map(|id| shown(&lib, id));
    let cache = lib.app.cache_dir.clone();
    let revision = |id: &str| -> String {
        let conn = rusqlite::Connection::open(&lib.app.db_path).unwrap();
        conn.query_row("SELECT current_revision_id FROM photos WHERE id = ?1", [id], |r| r.get(0)).unwrap()
    };
    let fill = |id: &str, from_raw: bool| puri_core::subject::fill_path(&cache, &revision(id), from_raw);
    let fills = [fill(&edited, false), fill(&jpg, false), fill(&jpg, true)];
    let marker = files_in(&cache).into_iter().find(|p| p.to_string_lossy().contains("raw-colors")).unwrap();
    let old = {
        let mut out = std::io::Cursor::new(Vec::new());
        let green = image::RgbImage::from_pixel(8, 8, image::Rgb([9, 200, 9]));
        green.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        out.into_inner()
    };

    // เปิดด้วยรุ่นใหม่ โดย cache เป็นของรุ่นก่อน: ไม่มีไฟล์บอกรุ่นของสี ทุกภาพเป็นภาพเก่า (แทนด้วยภาพสีเดียว)
    let lib = lib.reopen_after(|_| {
        std::fs::remove_file(&marker).unwrap();
        for f in &fills {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b"old").unwrap();
        }
        for path in files_in(&cache).iter().filter(|p| p.extension().is_some_and(|e| e == "jpg")) {
            std::fs::write(path, &old).unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    });
    assert!(marker.exists());
    assert_eq!(fills.map(|f| f.exists()), [false, true, false], "ลบเฉพาะส่วนที่เติมบนภาพจาก RAW");

    // ไดรฟ์ไม่ได้ต่อ: รูป RAW ยังแสดงภาพเดิม
    let away = root.with_file_name("ไดรฟ์ไม่ได้ต่อ");
    std::fs::rename(&root, &away).unwrap();
    for id in [&edited, &plain] {
        assert!(shown(&lib, id).iter().all(|b| *b == old), "ต้นฉบับไม่พร้อม ต้องได้ภาพเดิม");
    }
    // ต่อไดรฟ์แล้ว: ได้ภาพสีใหม่ และเก็บไว้ (ขอซ้ำไม่สร้างใหม่) · JPEG ใช้ภาพที่เก็บไว้ต่อ
    std::fs::rename(&away, &root).unwrap();
    let renewed = [shown(&lib, &edited), shown(&lib, &plain)];
    for (real, now) in [&real_edited, &real_plain].into_iter().zip(&renewed) {
        for (i, (real, now)) in real.iter().zip(now).enumerate() {
            let [real, now] = [real, now].map(|b| image::load_from_memory(b).unwrap().to_rgb8());
            let diff = patch_diff(&now, &real, (0, 0));
            assert!(now.dimensions() == real.dimensions() && diff < 1.5, "ภาพที่ {i}: ต่างจากสีปัจจุบัน {diff:.2}");
        }
    }
    let times = || files_in(&cache).iter().map(|p| std::fs::metadata(p).unwrap().modified().unwrap()).max();
    let made = times();
    assert!([shown(&lib, &edited), shown(&lib, &plain)] == renewed);
    assert_eq!(times(), made, "ไม่สร้างซ้ำ");
    let jpg_now = shown(&lib, &jpg);
    assert!(jpg_now[0] == old && jpg_now[1] == old && jpg_now[2] == real_jpg[2], "ภาพของ JPEG ไม่เกี่ยวกับสีของ RAW");
}

/// วิธีคิดค่าเริ่มต้นของรูปคู่ RAW เปลี่ยนรุ่น (DECISIONS ข้อ 77): ค่าแสงและสมดุลแสงขาวที่แต่งไว้เลื่อนตามค่าเริ่มต้นใหม่ครั้งเดียว
/// ไม่ว่าสิ่งแรกที่ขอคือภาพย่อ การส่งออก หรือเปิดหน้าแต่งภาพ · ค่าอื่นที่แต่งไว้คงเดิม · การแต่งที่ทำกับ JPEG ไม่ถูกแตะ
#[test]
fn saved_raw_edits_follow_the_start_when_its_method_changes() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-12-27 คู่ RAW");
    std::fs::create_dir_all(&root).unwrap();
    let scene = puri_core::raw::Linear::from_fn(96, 64, |x, _| image::Rgb([0.3, 0.12, 0.3 * x as f32 / 95.0]));
    let names = ["P001", "P002", "P003", "P004"];
    for (i, name) in names.iter().enumerate() {
        let dng = puri_core::raw::test_dng(&scene, 1, &format!("2026:12:27 10:0{i}:00"));
        let jpeg = exported_jpeg(&dng, puri_core::pair::Frame::FULL, 0.0, None);
        std::fs::write(root.join(format!("{name}.JPG")), jpeg).unwrap();
        std::fs::write(root.join(format!("{name}.DNG")), dng).unwrap();
    }
    lib.import(&root, "single_event", |_| true);
    let ids = names.map(|n| lib.photo_id(&format!("{n}.JPG")));
    let details = |id: &str| lib.call("get_photo_details", json!({ "photoId": id }));
    let db = || rusqlite::Connection::open(&lib.app.db_path).unwrap();
    let stored = |id: &str| -> Value {
        let text: String =
            db().query_row("SELECT settings FROM photo_edits WHERE photo_id = ?1", [id], |r| r.get(0)).unwrap();
        serde_json::from_str(&text).unwrap()
    };
    let mut settings = details(&ids[0])["rawPairInfo"]["start"].clone();
    settings["adjust"]["exposure"] = json!(settings["adjust"]["exposure"].as_f64().unwrap() + 0.4);
    settings["adjust"]["contrast"] = json!(20.0);
    for id in &ids {
        lib.call("save_photo_edit", json!({ "photoId": id, "settings": settings }));
    }
    let real = ids.clone().map(|id| stored(&id));
    let thumb = |id: &str| puri_core::api::asset(&lib.app, &format!("thumb/{id}")).unwrap().bytes;
    let picture = thumb(&ids[0]);

    // แบบที่รุ่นก่อนเก็บไว้: ค่าเริ่มต้นมืดกว่า 0.5 และเย็นกว่า 30 — ค่าที่แต่งไว้คิดต่อจากค่านั้น · รูปสุดท้ายแต่งจาก JPEG
    let sliders = |v: &mut Value, by: f64| {
        for (key, step) in [("exposure", 0.5), ("temperature", 30.0)] {
            v["adjust"][key] = json!(v["adjust"][key].as_f64().unwrap() + by * step);
        }
    };
    for (id, real) in ids.iter().zip(&real) {
        let conn = db();
        let text: String =
            conn.query_row("SELECT start FROM photo_raw_pairs WHERE photo_id = ?1", [id], |r| r.get(0)).unwrap();
        let mut start: Value = serde_json::from_str(&text).unwrap();
        start["version"] = json!(start["version"].as_i64().unwrap() - 1);
        sliders(&mut start["settings"], -1.0);
        let mut edit = real.clone();
        sliders(&mut edit, -1.0);
        if id == &ids[3] {
            edit["fromRaw"] = json!(false);
        }
        conn.execute("UPDATE photo_raw_pairs SET start = ?2 WHERE photo_id = ?1", [id, &start.to_string()]).unwrap();
        conn.execute("UPDATE photo_edits SET settings = ?2 WHERE photo_id = ?1", [id, &edit.to_string()]).unwrap();
    }
    std::fs::remove_dir_all(lib.app.cache_dir.join("edits")).unwrap();
    let jpeg_edit = stored(&ids[3]);

    // สิ่งแรกที่ขอ: ภาพย่อ · ส่งออก · เปิดรูป
    assert!(thumb(&ids[0]) == picture, "ภาพย่อต้องวาดด้วยค่าที่เลื่อนตามแล้ว");
    let out = lib.photos().join("ส่งออก");
    std::fs::create_dir_all(&out).unwrap();
    let export = |id: &str| -> Vec<u8> {
        let selection = json!({ "kind": "explicit", "photoIds": [id] });
        let plan = lib.call("preview_export", json!({ "selection": selection, "destination": out }));
        lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
        lib.run_jobs();
        let file = std::fs::read_dir(&out).unwrap().next().unwrap().unwrap().path();
        let img = image::open(&file).unwrap().to_rgb8().into_raw();
        std::fs::remove_file(file).unwrap();
        img
    };
    assert!(export(&ids[1]) == export(&ids[0]), "ไฟล์ที่ส่งออกต้องได้ค่าที่เลื่อนตามแล้ว");
    details(&ids[2]);
    details(&ids[3]);
    for _ in 0..2 {
        for (id, real) in ids.iter().zip(&real).take(3) {
            let now = stored(id);
            for key in ["exposure", "temperature", "tint", "contrast"] {
                let [now, real] = [&now, real].map(|v| v["adjust"][key].as_f64().unwrap());
                assert!((now - real).abs() < 1e-6, "{key}: {now} ต้องเป็น {real}");
            }
        }
        assert_eq!(stored(&ids[3]), jpeg_edit, "แต่งจาก JPEG: ไม่เกี่ยวกับ RAW");
        ids.iter().for_each(|id| drop((details(id), thumb(id)))); // ขอซ้ำไม่เลื่อนซ้ำ
    }
}

/// ไฟล์ RAW (DECISIONS ข้อ 25): โฟลเดอร์แบบที่ช่างภาพใช้ — JPEG ที่ export ไว้ในโฟลเดอร์งาน + RAW ในโฟลเดอร์ย่อย
/// นำเข้าเฉพาะเมื่อเลือกรวม RAW · ภาพย่อ ตัวดูภาพ ใบหน้า แต่ง และส่งออกเป็น JPEG ได้ครบ · ไฟล์ RAW ไม่ถูกแตะ
#[test]
fn raw_files_are_imported_on_request_developed_edited_and_exported_as_jpeg() {
    let lib = Lib::with_ai();
    assert_eq!(lib.install_model()["state"], "completed");
    let root = lib.photos().join("2026-11-21 งานถ่าย RAW");
    std::fs::create_dir_all(root.join("raw")).unwrap();
    write_jpeg(&root.join("A001.jpg"), 60);
    // ฉากในแสงเชิงเส้น: สีส้มกลางภาพ (ตัววิเคราะห์จำลองอ่านสีแดงกลางภาพเป็น "บุคคล")
    let scene = |shade: f32| {
        puri_core::raw::Linear::from_fn(96, 64, move |x, _| {
            image::Rgb([0.30 * shade, 0.12 * shade, (0.02 + 0.3 * x as f32 / 95.0) * shade])
        })
    };
    std::fs::write(root.join("raw/A001.dng"), puri_core::raw::test_dng(&scene(1.0), 6, "2026:11:21 10:20:30")).unwrap();
    std::fs::write(root.join("raw/A002.dng"), puri_core::raw::test_dng(&scene(0.5), 1, "2026:11:21 10:21:00")).unwrap();
    let before = tree_state(&root);

    // ตรวจรายการ: RAW นับแยก ไม่รวมใน photoCount · ไม่เลือกรวม RAW = นำเข้าเฉพาะ JPEG
    let preview = lib.preview(&root);
    assert_eq!((preview["single"]["photoCount"].as_i64(), preview["single"]["rawCount"].as_i64()), (Some(1), Some(2)));
    lib.import(&root, "single_event", |_| true);
    assert_eq!(lib.filenames(json!({})), vec!["A001.jpg"]);

    // เพิ่มโฟลเดอร์เดิมอีกครั้งพร้อมเลือกรวม RAW → กิจกรรมเดิมได้ RAW เพิ่ม (ตรวจรูปใหม่ครั้งต่อไปก็ยังรวม)
    let preview = lib.preview(&root);
    assert_eq!(preview["single"]["rawNewCount"].as_i64(), Some(2));
    let drafts = drafts_of(&preview, "single_event", |_| true);
    let result = lib.call(
        "commit_import",
        json!({ "previewId": preview["previewId"], "requestId": new_id(), "mode": "single_event", "drafts": drafts,
                "analyzeFaces": true, "watch": true, "includeRaw": true }),
    );
    assert_eq!(result["reusedEvents"], 1);
    lib.run_jobs();
    assert_eq!(lib.filenames(json!({})), vec!["A001.dng", "A001.jpg", "A002.dng"]);
    let event = result["eventIds"][0].as_str().unwrap().to_string();
    lib.call("rescan_event", json!({ "eventId": event }));
    lib.run_jobs();
    assert_eq!(lib.filenames(json!({})).len(), 3, "ตรวจรูปใหม่ไม่ซ้ำ ไม่หาย");

    // ข้อมูลรูป: ขนาดหลังหมุนตามไฟล์ (orientation 6) · วันถ่ายจาก RAW · เป็น RAW
    let raw_id = lib.photo_id("A001.dng");
    let details = lib.call("get_photo_details", json!({ "photoId": raw_id }));
    assert_eq!((details["width"].as_i64(), details["height"].as_i64()), (Some(64), Some(96)), "{details}");
    assert_eq!(details["takenAt"], "2026-11-21T10:20:30");
    assert_eq!((details["raw"].as_bool(), details["thumbStatus"].as_str()), (Some(true), Some("ready")));
    assert_eq!(lib.call("get_photo_details", json!({ "photoId": lib.photo_id("A001.jpg") }))["raw"], false);
    assert!(!arr(&details["faces"]).is_empty(), "วิเคราะห์ใบหน้าจากภาพที่ล้างแล้ว: {details}");
    // ช่องขยาย 100% ของไฟล์ RAW: ภาพที่ล้างแล้วเต็มขนาด ตั้งตรง ตรงกับภาพที่แสดง
    let ask = json!({ "photoId": raw_id, "source": "original", "settings": {}, "x": 0.5, "y": 0.5, "width": 400, "height": 400 });
    let (patch, at, full) = loupe_of(&lib, ask).unwrap();
    assert_eq!((patch.dimensions(), at, full), ((64, 96), (0, 0), (64, 96)));
    let shown = image::load_from_memory(&puri_core::api::asset(&lib.app, &format!("original/{raw_id}")).unwrap().bytes)
        .unwrap()
        .to_rgb8();
    let same = patch_diff(&patch, &shown, (0, 0));
    assert!(same < 2.0, "ช่องขยายของ RAW ต่างจากภาพที่แสดงเฉลี่ย {same:.2}");

    // UI เปิดไฟล์ RAW ไม่ได้: ภาพย่อ "ต้นฉบับ" และครอปใบหน้าเป็น JPEG ที่ล้างแล้ว ตั้งตรง
    let asset = |path: String| puri_core::api::asset(&lib.app, &path).unwrap();
    for kind in ["thumb", "original", "photo"] {
        let a = asset(format!("{kind}/{raw_id}"));
        assert_eq!(a.mime, "image/jpeg", "{kind}");
        let img = image::load_from_memory(&a.bytes).unwrap();
        assert_eq!((img.width(), img.height()), (64, 96), "{kind}");
    }
    let face = arr(&details["faces"])[0]["id"].as_str().unwrap().to_string();
    assert!(asset(format!("face/{face}")).bytes.starts_with(&[0xFF, 0xD8]));

    // แต่ง RAW: ค่าแสง +1 ทำในแสงของฉาก (ส่วนสว่างไม่ขาดเหมือนภาพทั่วไป) + ตัดครึ่งบน
    let mean = |bytes: &[u8]| {
        let img = image::load_from_memory(bytes).unwrap().to_rgb8();
        img.pixels().map(|p| p.0[1] as f64).sum::<f64>() / (img.width() * img.height()) as f64
    };
    let plain = mean(&asset(format!("original/{raw_id}")).bytes);
    lib.call(
        "save_photo_edit",
        json!({ "photoId": raw_id, "settings": { "crop": { "x": 0.0, "y": 0.0, "w": 1.0, "h": 0.5 }, "adjust": { "exposure": 1.0 } } }),
    );
    let edited = asset(format!("photo/{raw_id}")).bytes;
    let img = image::load_from_memory(&edited).unwrap();
    assert_eq!((img.width(), img.height()), (64, 48));
    assert!(mean(&edited) > plain + 20.0, "สว่างขึ้น: {plain} → {}", mean(&edited));

    // ส่งออก "ขนาดเดิม": RAW เป็น JPEG เสมอ (ชื่อ .jpg) ตามที่แต่ง พร้อมวันถ่าย · ไม่ชนกับ A001.jpg ที่มีอยู่
    let dest = lib.tmp.path().join("ส่งออก RAW");
    std::fs::create_dir_all(&dest).unwrap();
    let selection = json!({ "kind": "explicit", "photoIds": [raw_id, lib.photo_id("A002.dng")] });
    let plan = lib.call(
        "preview_export",
        json!({ "selection": selection, "destination": dest, "resize": { "mode": "original" } }),
    );
    let names: Vec<&str> = arr(&plan["sampleNames"]).iter().map(|s| s["output"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["A001.jpg", "A002.jpg"], "{plan}");
    let job = lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    let report = lib.call("get_export_report", json!({ "jobId": job["id"] }));
    assert_eq!((report["copied"].as_i64(), report["failed"].as_i64()), (Some(2), Some(0)), "{report}");
    let out = std::fs::read(dest.join("A001.jpg")).unwrap();
    let img = image::load_from_memory(&out).unwrap();
    assert_eq!((img.width(), img.height()), (64, 48), "ตามที่แต่ง");
    let exif = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(&out)).unwrap();
    assert_eq!(
        exif.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY).unwrap().display_value().to_string(),
        "2026-11-21 10:20:30"
    );
    assert_eq!(exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY).unwrap().value.get_uint(0), Some(1));
    let other = image::load_from_memory(&std::fs::read(dest.join("A002.jpg")).unwrap()).unwrap();
    assert_eq!((other.width(), other.height()), (96, 64));

    // ย่อไฟล์ต้นฉบับ: RAW ไม่อยู่ในแผน (เฉพาะ JPEG)
    let shrink =
        lib.call("preview_shrink", json!({ "selection": selection, "resize": { "mode": "long_edge", "px": 2048 } }));
    assert_eq!((shrink["plannedCount"].as_i64(), shrink["notJpeg"].as_i64()), (Some(0), Some(2)), "{shrink}");

    assert_eq!(tree_state(&root), before, "ไฟล์ RAW และ JPEG ต้นฉบับไม่ถูกแตะ");
}

/// ค่าตั้งต้นของ RAW แบบ Lightroom (DECISIONS ข้อ 50): ไฟล์ RAW ที่ไม่มี JPEG คู่เริ่มที่ความคม 40 / 1.0 / 25 / 0
/// และลดนอยส์สี 25 — เป็นค่าที่นับว่า "ไม่ได้แต่ง" · ไฟล์ส่งออกของรูปที่ยังไม่แต่งได้ค่านี้ · ปิดได้ (เป็นการแต่งอย่างหนึ่ง)
/// · การแต่งครั้งแรกทางอื่น (วางการแต่ง) ไม่ทำให้ค่าตั้งต้นหาย · JPEG ไม่เกี่ยว
#[test]
fn a_raw_file_starts_from_lightroom_like_sharpening_and_colour_noise_reduction() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-12-10 ค่าตั้งต้นของ RAW");
    std::fs::create_dir_all(&root).unwrap();
    write_jpeg(&root.join("J001.jpg"), 60);
    // ครึ่งซ้าย: เทาเรียบมีจุดสีเป็นหย่อม 3 พิกเซล (นอยส์สีแบบ ISO สูง) · ครึ่งขวา: แถบขอบคมทุก 16 พิกเซล
    const W: u32 = 2400;
    const H: u32 = 1600;
    let noise = |x: u32, y: u32, salt: u32| {
        let h = ((x / 3).wrapping_mul(7919) ^ (y / 3).wrapping_mul(104_729) ^ salt).wrapping_mul(2_654_435_761);
        ((h >> 16) & 0xff) as f32 / 255.0 - 0.5
    };
    let scene = puri_core::raw::Linear::from_fn(W, H, |x, y| {
        if x < W / 2 {
            image::Rgb([0.18 + 0.03 * noise(x, y, 1), 0.18, 0.18 + 0.03 * noise(x, y, 2)])
        } else {
            let v = if (x / 16) % 2 == 0 { 0.08 } else { 0.35 };
            image::Rgb([v, v, v])
        }
    });
    std::fs::write(root.join("R001.dng"), puri_core::raw::test_dng(&scene, 1, "2026:12:10 09:00:00")).unwrap();
    let before = tree_state(&root);
    let preview = lib.preview(&root);
    let drafts = drafts_of(&preview, "single_event", |_| true);
    lib.call(
        "commit_import",
        json!({ "previewId": preview["previewId"], "requestId": new_id(), "mode": "single_event", "drafts": drafts,
                "analyzeFaces": false, "watch": false, "includeRaw": true }),
    );
    lib.run_jobs();
    let raw_id = lib.photo_id("R001.dng");
    let details = |id: &str| lib.call("get_photo_details", json!({ "photoId": id }));

    // ค่าตั้งต้น: ตรงกับที่ Lightroom ใส่ให้ RAW · รูปยังนับว่าไม่ได้แต่ง · JPEG ไม่มีค่าตั้งต้น
    let d = details(&raw_id);
    let start = d["rawStart"].clone();
    assert_eq!(
        start["adjust"]["sharpen"],
        json!({ "amount": 40.0, "radius": 1.0, "detail": 25.0, "masking": 0.0 }),
        "{d}"
    );
    assert_eq!(start["adjust"]["denoise"], json!({ "luminance": 0.0, "detail": 50.0, "color": 25.0 }));
    assert!(d["edit"].is_null() && d["editId"].is_null(), "ค่าตั้งต้นไม่ใช่การแต่ง: {d}");
    assert!(details(&lib.photo_id("J001.jpg"))["rawStart"].is_null());

    // วัดจากไฟล์ส่งออกเต็มขนาด: จุดสีของบริเวณเรียบ (ส่วนเบี่ยงเบนของ แดง−เขียว) และความชันที่ขอบของแถบ
    let export = |name: &str| {
        let dest = lib.tmp.path().join(name);
        std::fs::create_dir_all(&dest).unwrap();
        let plan = lib.call(
            "preview_export",
            json!({ "selection": { "kind": "explicit", "photoIds": [raw_id] }, "destination": dest, "resize": { "mode": "original" } }),
        );
        let job = lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
        lib.run_jobs();
        assert_eq!(lib.call("get_export_report", json!({ "jobId": job["id"] }))["copied"], 1);
        let img = image::load_from_memory(&std::fs::read(dest.join("R001.jpg")).unwrap()).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (W, H));
        img
    };
    let chroma = |img: &image::RgbImage| {
        let v: Vec<f64> = (200..1400)
            .flat_map(|y| (100..1100).map(move |x| (x, y)))
            .map(|(x, y)| {
                let p = img.get_pixel(x, y).0;
                p[0] as f64 - p[1] as f64
            })
            .collect();
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        (v.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
    };
    let edges = |img: &image::RgbImage| {
        let mut sum = 0.0;
        for y in 200..1400 {
            for x in 1300..2300 {
                sum += (img.get_pixel(x + 1, y).0[1] as f64 - img.get_pixel(x, y).0[1] as f64).abs();
            }
        }
        sum / (1200.0 * 1000.0)
    };
    let unedited = export("ยังไม่แต่ง");

    // ช่องขยาย 100% ที่ค่าตั้งต้น = พิกเซลของไฟล์ส่งออกของรูปที่ยังไม่แต่ง
    let ask = |settings: &Value, x: f64| json!({ "photoId": raw_id, "source": "original", "settings": settings, "x": x, "y": 0.5, "width": 400, "height": 300 });
    for x in [0.25, 0.75] {
        let (patch, at, full) = loupe_of(&lib, ask(&start, x)).unwrap();
        assert_eq!(full, (W, H));
        let same = patch_diff(&patch, &unedited, at);
        assert!(same < 1.0, "ช่องขยายที่ค่าตั้งต้นต่างจากไฟล์ส่งออกเฉลี่ย {same:.2} (x = {x})");
        // ครึ่งที่มีจุดสี: ช่องขยายที่ปิดค่าตั้งต้นต้องต่างจากไฟล์ชัดเจน — เกณฑ์ข้างบนจึงแยกสองแบบออกจากกันได้จริง
        // (ครึ่งที่เป็นแถบ ความคมต่างกันน้อยเกินจะใช้แยก)
        if x < 0.5 {
            let (plain, at, _) = loupe_of(&lib, ask(&json!({}), x)).unwrap();
            let other = patch_diff(&plain, &unedited, at);
            assert!(other > same * 1.5, "ช่องขยายที่ปิดค่าตั้งต้น {other:.2} ควรต่างจากไฟล์มากกว่าที่ค่าตั้งต้น {same:.2}");
        }
    }

    // ตัวดูภาพของรูปที่ยังไม่แต่ง = ภาพที่ค่าตั้งต้น (ใกล้ไฟล์ส่งออก) · "ต้นฉบับ" ซึ่งเป็นต้นทางของหน้าแต่งภาพยังเป็นภาพที่ไม่ปรับ
    // และไม่เปลี่ยนเมื่อขอภาพของตัวดูภาพ (ล้างไฟล์ครั้งเดียวได้ทั้งสองภาพ ไม่เขียนทับของเดิม)
    let asset = |kind: &str| puri_core::api::asset(&lib.app, &format!("{kind}/{raw_id}")).unwrap().bytes;
    let decoded = |bytes: &[u8]| image::load_from_memory(bytes).unwrap().to_rgb8();
    let base_before = asset("original");
    let shown = decoded(&asset("photo"));
    assert_eq!(shown.dimensions(), (W, H), "ภาพเล็กกว่าขนาดของตัวดูภาพ จึงได้เต็มขนาด");
    assert!(asset("original") == base_before, "ภาพต้นทางของหน้าแต่งภาพไม่ถูกเขียนทับ");
    let (near, far) = (patch_diff(&shown, &unedited, (0, 0)), patch_diff(&decoded(&base_before), &unedited, (0, 0)));
    assert!(near < 1.0 && far > near * 1.3, "ตัวดูภาพต่างจากไฟล์ส่งออก {near:.2} · ภาพที่ไม่ปรับต่าง {far:.2}");
    // รูปที่เคยเปิดดูก่อนมีค่าตั้งต้น (cache มีแต่ภาพตั้งต้น) แล้วไดรฟ์ไม่ได้ต่ออยู่: ตัวดูภาพยังแสดงภาพจาก cache ได้เหมือนเดิม
    // ไม่ขึ้นว่าไม่พบต้นฉบับ และไม่เก็บภาพนั้นเป็นภาพที่ค่าตั้งต้น — ต่อไดรฟ์แล้วได้ภาพจริง
    let start_file = || {
        std::fs::read_dir(lib.app.cache_dir.join("raw"))
            .unwrap()
            .filter_map(|e| Some(e.ok()?.path()))
            .find(|p| p.to_string_lossy().ends_with("-start.jpg"))
    };
    let start_bytes = asset("photo");
    std::fs::remove_file(start_file().expect("มีภาพที่ค่าตั้งต้นใน cache")).unwrap();
    let away = root.with_file_name("ไดรฟ์ไม่ได้ต่อ.dng");
    std::fs::rename(root.join("R001.dng"), &away).unwrap();
    assert!(asset("photo") == base_before, "ต้นฉบับไม่พร้อม: แสดงภาพตั้งต้นที่เก็บไว้");
    assert!(start_file().is_none(), "ไม่เก็บภาพตั้งต้นเป็นภาพที่ค่าตั้งต้น");
    std::fs::rename(&away, root.join("R001.dng")).unwrap();
    assert!(asset("photo") == start_bytes, "ต่อไดรฟ์แล้วได้ภาพที่ค่าตั้งต้นเหมือนเดิมทุก byte");
    assert!(asset("original") == base_before);

    // ปิดค่าตั้งต้น (ไม่ปรับอะไรเลย) = การแต่งอย่างหนึ่ง: ถูกเก็บ เปิดใหม่ยังปิดอยู่ และไฟล์ส่งออกไม่คม ไม่ลดจุดสี
    let off = lib.call("save_photo_edit", json!({ "photoId": raw_id, "settings": {} }));
    assert_eq!(off["edit"]["settings"]["adjust"]["sharpen"]["amount"], 0.0, "{off}");
    assert_eq!(off["edit"]["settings"]["adjust"]["denoise"]["color"], 0.0);
    assert_eq!(details(&raw_id)["edit"]["settings"], off["edit"]["settings"], "เปิดใหม่ได้ค่าที่ปิดไว้");
    let plain = export("ปิดค่าตั้งต้น");
    let (c_start, c_plain) = (chroma(&unedited), chroma(&plain));
    assert!(c_start < c_plain * 0.6, "ลดนอยส์สีตั้งต้นลดจุดสี: {c_plain:.2} → {c_start:.2}");
    let (e_start, e_plain) = (edges(&unedited), edges(&plain));
    assert!(e_start > e_plain * 1.02, "ความคมตั้งต้นทำให้ขอบชันขึ้น: {e_plain:.3} → {e_start:.3}");

    // การแต่งที่เก็บไว้โดยไม่มีค่าความคม/ลดนอยส์ (การแต่งก่อนมีค่าตั้งต้น) คงความหมายเดิม: ไม่คม ไม่ลดนอยส์
    let old = lib.call("save_photo_edit", json!({ "photoId": raw_id, "settings": { "adjust": { "exposure": 0.5 } } }));
    assert_eq!(old["edit"]["settings"]["adjust"]["sharpen"]["amount"], 0.0);
    assert_eq!(old["edit"]["settings"]["adjust"]["denoise"]["color"], 0.0);

    // บันทึกค่าตั้งต้น = ไม่ได้แต่ง (ลบการแต่ง) · ไฟล์ส่งออกกลับเป็นแบบแรกทุกพิกเซล
    let back = lib.call("save_photo_edit", json!({ "photoId": raw_id, "settings": start }));
    assert!(back["edit"].is_null() && back["editId"].is_null(), "{back}");
    assert!(export("กลับค่าตั้งต้น").as_raw() == unedited.as_raw());

    // วางการแต่งเฉพาะ "สี" ให้ RAW ที่ยังไม่แต่ง: เริ่มจากค่าตั้งต้น ความคมและลดนอยส์สีจึงยังอยู่
    let pasted = lib.call(
        "apply_photo_edits",
        json!({ "selection": { "kind": "explicit", "photoIds": [raw_id] }, "settings": { "adjust": { "saturation": 20.0 } },
                "parts": { "geometry": false, "light": false, "color": true } }),
    );
    assert_eq!(pasted["updated"], 1, "{pasted}");
    let d = details(&raw_id);
    assert_eq!(d["edit"]["settings"]["adjust"]["saturation"], 20.0, "{d}");
    assert_eq!(d["edit"]["settings"]["adjust"]["sharpen"], start["adjust"]["sharpen"]);
    assert_eq!(d["edit"]["settings"]["adjust"]["denoise"], start["adjust"]["denoise"]);

    // กลับเป็นต้นฉบับ = กลับไปค่าตั้งต้น
    let reset = lib.call("reset_photo_edit", json!({ "photoId": raw_id }));
    assert!(reset["edit"].is_null());

    // ผู้ช่วย AI แต่ง RAW ที่ยังไม่แต่ง: ต่อจากค่าตั้งต้น (ความคมไม่หาย) · สั่งปิดความคมและลดนอยส์ = การแต่ง ไม่ถูกมองว่าไม่ได้ทำอะไร
    let (tools, _turn) = puri_core::assistant::test_tools(&lib.app).unwrap();
    assert!(!tools.call("edit_photo", json!({ "photo_id": raw_id, "adjust": { "exposure": 0.3 } })).is_error);
    let d = details(&raw_id);
    assert_eq!(d["edit"]["settings"]["adjust"]["exposure"], 0.3, "{d}");
    assert_eq!(d["edit"]["settings"]["adjust"]["sharpen"], start["adjust"]["sharpen"]);
    assert_eq!(d["edit"]["settings"]["adjust"]["denoise"], start["adjust"]["denoise"]);
    assert!(lib.call("reset_photo_edit", json!({ "photoId": raw_id }))["edit"].is_null());
    let off = json!({ "photo_id": raw_id, "adjust": { "sharpen": { "amount": 0 }, "denoise": { "color": 0 } } });
    assert!(!tools.call("edit_photo", off).is_error);
    let d = details(&raw_id);
    assert_eq!(d["edit"]["settings"]["adjust"]["sharpen"]["amount"], 0.0, "ปิดค่าตั้งต้นแล้วต้องถูกเก็บ: {d}");
    assert_eq!(d["edit"]["settings"]["adjust"]["denoise"]["color"], 0.0);
    // สั่ง reset ผ่านผู้ช่วย = กลับไปค่าตั้งต้น (ไม่มีการแต่งเหลือ)
    assert!(!tools.call("edit_photo", json!({ "photo_id": raw_id, "reset": true })).is_error);
    assert!(details(&raw_id)["edit"].is_null());
    assert_eq!(tree_state(&root), before, "ไฟล์ RAW ไม่ถูกแตะ");
}

/// ไฟล์ RAW เสียหรือกล้องที่ตัวถอดรหัสไม่รู้จัก: ล้มเฉพาะไฟล์นั้นพร้อมเหตุผล ไม่ขวางไฟล์อื่น (เหมือน JPEG เสีย — T07)
#[test]
fn a_broken_raw_file_fails_alone_with_a_reason() {
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-21 RAW ปน");
    std::fs::create_dir_all(&root).unwrap();
    let scene = puri_core::raw::Linear::from_fn(64, 48, |x, _| image::Rgb([0.2, 0.15, 0.02 + x as f32 / 200.0]));
    std::fs::write(root.join("good.dng"), puri_core::raw::test_dng(&scene, 1, "2026:11:21 09:00:00")).unwrap();
    std::fs::write(root.join("broken.ARW"), b"II*\0 not really a raw file").unwrap();
    let before = tree_state(&root);
    let preview = lib.preview(&root);
    assert_eq!(preview["single"]["rawCount"], 2);
    let drafts = drafts_of(&preview, "single_event", |_| true);
    let result = lib.call(
        "commit_import",
        json!({ "previewId": preview["previewId"], "requestId": new_id(), "mode": "single_event", "drafts": drafts,
                "analyzeFaces": true, "watch": true, "includeRaw": true }),
    );
    lib.run_jobs();
    let job = lib.call("get_job", json!({ "jobId": result["jobIds"][0] }));
    assert_eq!((job["counts"]["done"].as_i64(), job["counts"]["failed"].as_i64()), (Some(1), Some(1)), "{job}");
    let errors = lib.call("list_job_errors", json!({ "jobId": job["id"] }));
    assert_eq!(errors[0]["filename"], "broken.ARW");
    assert_eq!(errors[0]["code"], "DECODE_FAILED");
    assert!(errors[0]["message"].as_str().unwrap().contains("RAW"), "{errors}");
    let good = lib.call("get_photo_details", json!({ "photoId": lib.photo_id("good.dng") }));
    assert_eq!(good["thumbStatus"], "ready");
    assert_eq!(tree_state(&root), before);
}

/// JPEG ที่ "Lightroom ส่งออก" จาก DNG สังเคราะห์: ภาพจาก RAW ในกรอบที่ตัด/เอียง ค่าแสง `exposure`
/// พร้อม EXIF ของกล้อง และ XMP แบบที่ Lightroom เขียน (`xmp` = None → JPEG จากกล้อง ไม่มี XMP)
fn exported_jpeg(dng: &[u8], frame: puri_core::pair::Frame, exposure: f64, xmp: Option<&str>) -> Vec<u8> {
    let info = puri_core::raw::info(dng).unwrap();
    let (fw, fh) = frame.output_size((info.width, info.height), info.exif.orientation);
    let base = puri_core::pair::RawBase {
        raw_path: Default::default(),
        frame,
        jpeg: (fw.round() as u32, fh.round() as u32),
        start: Default::default(),
        lens: true,
        unsupported: vec![],
    };
    let settings = puri_core::edit::EditSettings {
        adjust: puri_core::adjust::Adjust { exposure, ..Default::default() },
        from_raw: true,
        ..Default::default()
    };
    let img = puri_core::pair::render(dng, &base, &settings, u32::MAX).unwrap();
    let mut encoded = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, 95).encode_image(&img).unwrap();
    let mut out = encoded[..2].to_vec();
    out.extend(info.exif_app1());
    if let Some(xmp) = xmp {
        let payload = [b"http://ns.adobe.com/xap/1.0/\0".as_slice(), xmp.as_bytes()].concat();
        out.extend([0xFF, 0xE1]);
        out.extend(((payload.len() + 2) as u16).to_be_bytes());
        out.extend(payload);
    }
    out.extend(&encoded[2..]);
    out
}

#[test]
fn raw_and_jpeg_of_one_shot_become_one_photo_edited_from_the_raw() {
    use puri_core::pair::Frame;
    let lib = Lib::new();
    let root = lib.photos().join("2026-11-21 ส่งออกจาก Lightroom");
    std::fs::create_dir_all(root.join("sony_raw")).unwrap();
    // ฉากในแสงเชิงเส้น: ครึ่งซ้ายส้ม ครึ่งขวาฟ้า แถบบนไล่สีเทา (ตัด/เอียงแล้วเนื้อหาเลื่อนให้เห็น)
    let scene = puri_core::raw::Linear::from_fn(150, 100, |x, y| {
        if y < 30 {
            let v = 0.05 + 0.5 * x as f32 / 149.0;
            image::Rgb([v, v, v])
        } else if x < 75 {
            image::Rgb([0.40, 0.12, 0.04])
        } else {
            image::Rgb([0.05, 0.18, 0.36])
        }
    });
    // ภาพแนวตั้ง (Orientation 6): กรอบของ Lightroom เป็นพิกัดบนภาพตามแนวที่เก็บในไฟล์
    let shot = puri_core::raw::test_dng(&scene, 6, "2026:11:21 09:00:00");
    let frame = Frame { left: 0.04, top: 0.02, right: 0.97, bottom: 0.95, angle: 1.5 };
    let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
      <rdf:Description rdf:about="" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
       crs:RawFileName="SHOT001.DNG" crs:WhiteBalance="As Shot" crs:Exposure2012="+0.50" crs:Texture="-10"
       crs:HasCrop="True" crs:CropLeft="0.04" crs:CropTop="0.02" crs:CropRight="0.97" crs:CropBottom="0.95"
       crs:CropAngle="1.5" crs:LensProfileEnable="1">
       <crs:Look><rdf:Description crs:Name="Adobe Portrait"/></crs:Look>
      </rdf:Description></rdf:RDF></x:xmpmeta>"#;
    std::fs::write(root.join("SHOT001.jpg"), exported_jpeg(&shot, frame, 0.5, Some(xmp))).unwrap();
    std::fs::write(root.join("sony_raw/SHOT001.DNG"), &shot).unwrap();
    // RAW+JPEG จากกล้อง: ชื่อเดียวกันในโฟลเดอร์เดียวกัน ไม่มี XMP
    let camera = puri_core::raw::test_dng(&scene, 1, "2026:11:21 09:01:00");
    std::fs::write(root.join("DSC0002.JPG"), exported_jpeg(&camera, Frame::FULL, 0.0, None)).unwrap();
    std::fs::write(root.join("DSC0002.DNG"), &camera).unwrap();
    // RAW ที่ไม่ได้ส่งออก และ JPEG ที่ไฟล์ RAW ไม่ได้อยู่ในโฟลเดอร์นี้
    std::fs::write(root.join("sony_raw/SHOT009.DNG"), puri_core::raw::test_dng(&scene, 1, "2026:11:21 09:09:00"))
        .unwrap();
    std::fs::write(
        root.join("SHOT003.jpg"),
        exported_jpeg(&camera, Frame::FULL, 0.0, Some(&xmp.replace("SHOT001.DNG", "SHOT003.DNG"))),
    )
    .unwrap();
    let before = tree_state(&root);

    // ตรวจรายการ: RAW ที่เป็นคู่ไม่นับเป็นรูป · สวิตช์รวม RAW มีผลกับ RAW ที่ไม่มีคู่เท่านั้น
    let preview = lib.preview(&root);
    let single = &preview["single"];
    assert_eq!(
        (single["photoCount"].as_i64(), single["rawPairedCount"].as_i64(), single["rawCount"].as_i64()),
        (Some(3), Some(2), Some(1)),
        "{single}"
    );
    assert_eq!(preview["suggestedMode"], "single_event", "โฟลเดอร์ RAW ของ JPEG ไม่ใช่งานแยก");
    lib.import(&root, "single_event", |_| true);
    assert_eq!(lib.filenames(json!({})), vec!["DSC0002.JPG", "SHOT001.jpg", "SHOT003.jpg"], "รูปละหนึ่ง ไม่มี RAW ซ้ำ");
    let page = lib.query(json!({}));
    let pairs: Vec<&Value> = arr(&page["items"]).iter().map(|i| &i["rawPair"]).collect();
    assert_eq!(pairs, vec![&json!("DSC0002.DNG"), &json!("SHOT001.DNG"), &Value::Null]);

    // ข้อมูลรูป: ขนาด ใบหน้า วันที่ ยังเป็นของ JPEG · แต่งจาก RAW ได้ ค่าเริ่มต้นจาก Lightroom (ค่าแสงใกล้ +0.5)
    let id = lib.photo_id("SHOT001.jpg");
    let details = lib.call("get_photo_details", json!({ "photoId": id }));
    let jpeg_dims = (details["width"].as_u64().unwrap() as u32, details["height"].as_u64().unwrap() as u32);
    assert!(jpeg_dims.1 > jpeg_dims.0, "แนวตั้ง: {jpeg_dims:?}");
    let info = &details["rawPairInfo"];
    assert_eq!((info["lightroom"].as_bool(), info["editFromRaw"].as_bool()), (Some(true), Some(true)), "{info}");
    assert!(info["problem"].is_null(), "{info}");
    let start = info["start"].clone();
    assert_eq!(start["fromRaw"], true);
    let exposure = start["adjust"]["exposure"].as_f64().unwrap();
    assert!((exposure - 0.5).abs() < 0.15, "ค่าแสงที่ทำให้ภาพเท่ากับ JPEG: {exposure}");
    let unsupported: Vec<&str> = arr(&info["unsupported"]).iter().filter_map(Value::as_str).collect();
    assert_eq!(
        unsupported,
        vec!["Profile “Adobe Portrait”", "แก้เลนส์ (Lens Corrections)"],
        "Texture ทำตามได้ (ข้อ 27) · กล้องนี้ไม่มีหน้าตา Adobe Portrait และไม่มีข้อมูลเลนส์ (ข้อ 34–35)"
    );
    assert_eq!(start["adjust"]["texture"], -10.0);
    let camera_info =
        lib.call("get_photo_details", json!({ "photoId": lib.photo_id("DSC0002.JPG") }))["rawPairInfo"].clone();
    assert_eq!((camera_info["lightroom"].as_bool(), camera_info["editFromRaw"].as_bool()), (Some(false), Some(true)));
    assert!(camera_info["start"]["adjust"]["exposure"].as_f64().unwrap().abs() < 0.15, "{camera_info}");
    // คู่ที่จับจากชื่อ: ความคม/ลดนอยส์ตั้งต้นของ RAW แบบไฟล์ RAW เดี่ยว (ข้อ 51) · คู่จาก Lightroom: ค่าใน XMP เท่านั้น (ไม่มี = ไม่คม)
    let raw_start = serde_json::to_value(puri_core::raw::start_settings().adjust).unwrap();
    for key in ["sharpen", "denoise"] {
        assert_eq!(camera_info["start"]["adjust"][key], raw_start[key], "{key}: {camera_info}");
    }
    assert_eq!(start["adjust"]["sharpen"]["amount"], 0.0, "{start}");
    assert_eq!(start["adjust"]["denoise"]["color"], 0.0, "{start}");
    assert!(lib.call("get_photo_details", json!({ "photoId": lib.photo_id("SHOT003.jpg") }))["rawPairInfo"].is_null());

    // ต้นทางของหน้าแต่งภาพ: ภาพจาก RAW ในกรอบเดียวกับ JPEG
    let asset = |path: String| puri_core::api::asset(&lib.app, &path).unwrap().bytes;
    let rgb = |bytes: &[u8]| image::load_from_memory(bytes).unwrap().to_rgb8();
    let frame_img = rgb(&asset(format!("rawframe/{id}")));
    assert_eq!(frame_img.dimensions(), jpeg_dims);
    // ช่องขยาย 100% ของรูปคู่: ภาพจาก RAW ในกรอบของ JPEG เต็มขนาด (ภาพเล็กกว่าช่อง = ได้ทั้งภาพ) ตรงกับภาพต้นทางของหน้าแต่งภาพ
    let ask =
        json!({ "photoId": id, "source": "rawframe", "settings": {}, "x": 0.5, "y": 0.5, "width": 400, "height": 400 });
    let (patch, at, full) = loupe_of(&lib, ask).unwrap();
    assert_eq!((patch.dimensions(), at, full), (jpeg_dims, (0, 0), jpeg_dims));
    let same = patch_diff(&patch, &frame_img, (0, 0));
    assert!(same < 2.0, "ช่องขยายของรูปคู่ต่างจากภาพต้นทางเฉลี่ย {same:.2}");

    // แต่ง: ค่าที่ไม่ได้แต่งของรูปคู่คือค่าเริ่มต้น — แต่งต่อจากนั้นได้ภาพจาก RAW ที่แทบเท่ากับ JPEG (+ ที่ปรับ)
    let original = rgb(&asset(format!("original/{id}")));
    let mut settings = start.clone();
    settings["adjust"]["contrast"] = json!(1.0);
    let saved = lib.call("save_photo_edit", json!({ "photoId": id, "settings": settings }));
    assert_eq!(saved["edit"]["settings"]["fromRaw"], true, "{saved}");
    let edited = rgb(&asset(format!("photo/{id}")));
    assert_eq!(edited.dimensions(), original.dimensions());
    let diff = edited.pixels().zip(original.pixels()).map(|(a, b)| (a[1] as f64 - b[1] as f64).abs()).sum::<f64>()
        / (edited.width() * edited.height()) as f64;
    assert!(diff < 6.0, "กรอบและโทนตรงกับ JPEG: ต่างเฉลี่ย {diff}");
    // บันทึกค่าเริ่มต้นกลับไป = ไม่ได้แต่ง (แสดง JPEG ตามเดิม) · กลับเป็นต้นฉบับ = ลบการแต่ง ไม่ใช่ RAW ที่ไม่ได้แต่ง
    assert!(lib.call("save_photo_edit", json!({ "photoId": id, "settings": start }))["edit"].is_null());
    settings["adjust"]["exposure"] = json!(1.5);
    lib.call("save_photo_edit", json!({ "photoId": id, "settings": settings }));
    assert!(lib.call("reset_photo_edit", json!({ "photoId": id }))["edit"].is_null());
    let brighter = lib.call("save_photo_edit", json!({ "photoId": id, "settings": settings }));
    assert_eq!(brighter["edit"]["settings"]["fromRaw"], true);

    // ผู้ช่วย AI: แต่งต่อจากค่าของ Lightroom (ไม่ใช่ RAW ที่ไม่ได้แต่ง) · ย้อนแล้วกลับเป็น JPEG ตามเดิม
    lib.call("reset_photo_edit", json!({ "photoId": id }));
    let (tools, turn) = puri_core::assistant::test_tools(&lib.app).unwrap();
    let out = tools.call("edit_photo", json!({ "photo_id": id, "adjust": { "contrast": 12 } }));
    assert!(!out.is_error, "{:?}", out.content);
    let by_ai = lib.call("get_photo_details", json!({ "photoId": id }))["edit"]["settings"].clone();
    assert_eq!((by_ai["fromRaw"].as_bool(), by_ai["adjust"]["contrast"].as_f64()), (Some(true), Some(12.0)));
    assert_eq!(by_ai["adjust"]["exposure"], start["adjust"]["exposure"], "คงค่าแสงที่ตรงกับ JPEG");
    assert_eq!(lib.call("ai_undo", json!({ "turnId": turn })), json!(1));
    assert!(lib.call("get_photo_details", json!({ "photoId": id }))["edit"].is_null());
    lib.call("save_photo_edit", json!({ "photoId": id, "settings": settings }));

    // ส่งออก: ภาพจาก RAW ตามที่แต่ง ขนาดเท่า JPEG · EXIF (วันถ่าย) จาก JPEG
    let dest = lib.tmp.path().join("ส่งออกรูปคู่");
    std::fs::create_dir_all(&dest).unwrap();
    let (_, report) = run_export(&lib, json!({ "kind": "explicit", "photoIds": [id] }), &dest);
    assert_eq!((report["copied"].as_i64(), report["failed"].as_i64()), (Some(1), Some(0)), "{report}");
    let out = std::fs::read(dest.join("SHOT001.jpg")).unwrap();
    let exported = rgb(&out);
    assert_eq!(exported.dimensions(), jpeg_dims);
    let mean =
        |img: &image::RgbImage| img.pixels().map(|p| p[1] as f64).sum::<f64>() / (img.width() * img.height()) as f64;
    assert!(mean(&exported) > mean(&original) + 15.0, "สว่างขึ้นตามที่แต่ง");
    let exif = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(&out)).unwrap();
    assert_eq!(
        exif.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY).unwrap().display_value().to_string(),
        "2026-11-21 09:00:00"
    );
    assert_eq!(tree_state(&root), before, "ไฟล์ JPEG และ RAW ไม่ถูกแตะ");

    // เลือกรวม RAW: เฉพาะ RAW ที่ไม่มีคู่เป็นรูปเพิ่ม · ตรวจรูปใหม่ไม่ซ้ำ
    let preview = lib.preview(&root);
    let drafts = drafts_of(&preview, "single_event", |_| true);
    let result = lib.call(
        "commit_import",
        json!({ "previewId": preview["previewId"], "requestId": new_id(), "mode": "single_event", "drafts": drafts,
                "analyzeFaces": true, "watch": true, "includeRaw": true }),
    );
    lib.run_jobs();
    let names = vec!["DSC0002.JPG", "SHOT001.jpg", "SHOT003.jpg", "SHOT009.DNG"];
    assert_eq!(lib.filenames(json!({})), names);
    let event = result["eventIds"][0].as_str().unwrap().to_string();
    lib.call("rescan_event", json!({ "eventId": event }));
    lib.run_jobs();
    assert_eq!(lib.filenames(json!({})), names);

    // ไฟล์ RAW หาย: ยังเป็นรูปเดิม บอกเหตุ · ภาพที่แต่งจาก RAW แสดง JPEG ตามเดิมแทน (ไม่ล้ม) · ส่งออกบอกเหตุรายไฟล์
    std::fs::rename(root.join("sony_raw/SHOT001.DNG"), lib.tmp.path().join("SHOT001.DNG")).unwrap();
    lib.call("rescan_event", json!({ "eventId": event }));
    lib.run_jobs();
    let details = lib.call("get_photo_details", json!({ "photoId": id }));
    assert!(details["rawPairInfo"]["problem"].as_str().unwrap().contains("SHOT001.DNG"), "{details}");
    assert_eq!(details["rawPairInfo"]["editFromRaw"], true, "ยังแต่งจาก RAW ไว้");
    assert_eq!(rgb(&asset(format!("photo/{id}"))).dimensions(), jpeg_dims);
    let (_, report) = run_export(&lib, json!({ "kind": "explicit", "photoIds": [id] }), &dest);
    assert_eq!(report["failed"].as_i64(), Some(1), "{report}");
}

/// เปลี่ยนไฟล์คลังให้เป็นแบบที่ 2.0.0-alpha.12 เขียน (schema v5): สร้างฐานใหม่ด้วย migration 1–5 แล้วย้ายทุกแถวของตารางที่รุ่นนั้นมี
fn as_alpha12_library(base: &Path) {
    let (current, old) = (base.join("data/library.sqlite"), base.join("data/v5.sqlite"));
    {
        let conn = rusqlite::Connection::open(&old).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = OFF;").unwrap();
        for sql in [
            include_str!("../migrations/0001_init.sql"),
            include_str!("../migrations/0002_faces.sql"),
            include_str!("../migrations/0003_export_resize.sql"),
            include_str!("../migrations/0004_shrink_originals.sql"),
            include_str!("../migrations/0005_watermarks.sql"),
        ] {
            conn.execute_batch(sql).unwrap();
        }
        conn.execute("ATTACH DATABASE ?1 AS cur", [current.to_str().unwrap()]).unwrap();
        let names = |sql: &str| -> Vec<String> {
            conn.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
        };
        let tables = names("SELECT name FROM main.sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'");
        assert!(tables.len() > 10, "{tables:?}");
        for t in tables {
            let cols = names(&format!("SELECT name FROM main.pragma_table_info('{t}')")).join(", ");
            conn.execute_batch(&format!(
                "DELETE FROM main.{t}; INSERT INTO main.{t} ({cols}) SELECT {cols} FROM cur.{t};"
            ))
            .unwrap_or_else(|e| panic!("ย้ายตาราง {t}: {e}"));
        }
        conn.execute_batch("DETACH DATABASE cur; PRAGMA application_id = 1347768905; PRAGMA user_version = 5;")
            .unwrap();
    }
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(base.join(format!("data/library.sqlite{suffix}")));
    }
    std::fs::rename(old, current).unwrap();
}

#[test]
fn library_from_alpha12_with_photos_people_and_jobs_upgrades_in_place() {
    // คลังที่มีข้อมูลจริง (กิจกรรม รูป ใบหน้า บุคคล งานนำเข้าและส่งออก) ในรูปของ schema v5 = รุ่นที่เผยแพร่ล่าสุด
    let lib = Lib::new();
    let (root, dest) = export_fixture(&lib);
    let before_files = tree_state(&root);
    let photo = lib.query(json!({}))["items"][0]["id"].as_str().unwrap().to_string();
    lib.call(
        "create_manual_face",
        json!({ "requestId": new_id(), "photoId": photo, "bbox": { "x": 0.2, "y": 0.2, "w": 0.3, "h": 0.4 }, "newPersonName": "คุณเดิม" }),
    );
    let ids: Vec<Value> = arr(&lib.query(json!({}))["items"]).iter().map(|i| i["id"].clone()).collect();
    let (_, report) = run_export(&lib, json!({ "kind": "explicit", "photoIds": ids }), &dest);
    let export_job = report["jobId"].clone();
    let names = lib.filenames(json!({}));
    let person = lib.call("list_people", json!({}))[0]["id"].clone();
    let of_person = lib.filenames(json!({ "personIds": [person] }));
    assert_eq!((names.len(), of_person.len()), (3, 1));
    let events = arr(&lib.call("list_events", json!({}))).len();

    let lib = lib.reopen_after(as_alpha12_library);

    // เปิดได้ เป็น schema ล่าสุด ข้อมูลเดิมครบ
    assert_eq!(lib.call("get_capabilities", json!({}))["schemaVersion"], 15);
    assert_eq!(lib.filenames(json!({})), names);
    assert_eq!(arr(&lib.call("list_events", json!({}))).len(), events);
    assert_eq!(lib.call("list_people", json!({}))[0]["displayName"], "คุณเดิม");
    assert_eq!(lib.filenames(json!({ "personIds": [person] })), of_person);
    let details = lib.call("get_photo_details", json!({ "photoId": photo }));
    assert_eq!(arr(&details["faces"]).len(), 1, "{details}");
    let old_report = lib.call("get_export_report", json!({ "jobId": export_job }));
    assert_eq!((old_report["copied"].as_i64(), old_report["failed"].as_i64()), (report["copied"].as_i64(), Some(0)));

    // ก่อนเปลี่ยน schema คลังเดิมถูกสำรองไว้เป็นรุ่น 5 พร้อมข้อมูล
    let kept = lib.call("get_backup_status", json!({}));
    let safety = &kept["automatic"][0];
    assert_eq!(
        (safety["kind"].as_str(), safety["schemaVersion"].as_i64()),
        (Some("before_upgrade"), Some(5)),
        "{kept}"
    );
    assert_eq!(
        (safety["counts"]["persons"].as_i64(), safety["counts"]["events"].as_i64()),
        (Some(1), Some(events as i64))
    );

    // ของที่เพิ่มหลัง alpha.12 ใช้ได้กับคลังที่อัปเกรด: แต่งภาพ (Mask แปรง) คัดรูป และงานชนิดใหม่ (AI ช่วยคัด)
    let stroke = json!({ "radius": 0.1, "points": [[0.5, 0.5]] });
    let mask = json!({ "id": "b1", "area": { "kind": "brush" }, "adjust": { "exposure": 0.5 }, "amount": 100, "strokes": [stroke] });
    lib.call("save_photo_edit", json!({ "photoId": photo, "settings": { "masks": [mask] } }));
    lib.call("set_photo_flags", json!({ "selection": { "kind": "explicit", "photoIds": [photo] }, "flag": "pick" }));
    let details = lib.call("get_photo_details", json!({ "photoId": photo }));
    assert_eq!(
        (details["flag"].as_str(), details["edit"]["settings"]["masks"][0]["id"].as_str()),
        (Some("pick"), Some("b1"))
    );
    let event = lib.call("list_events", json!({}))[0]["id"].clone();
    let cull = lib.call("start_cull_analysis", json!({ "eventId": event }));
    assert_eq!(cull["kind"], "cull", "{cull}");
    lib.run_jobs();
    assert_eq!(lib.call("get_job", json!({ "jobId": cull["id"] }))["state"], "completed");
    assert_eq!(tree_state(&root), before_files, "อัปเกรดคลังไม่แตะไฟล์ต้นฉบับ");
}
