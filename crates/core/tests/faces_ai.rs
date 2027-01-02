//! วิเคราะห์ใบหน้าอัตโนมัติ: ติดตั้งโมเดล, pipeline, ข้อเสนอของ AI, คิวตรวจสอบ และการนำรายชื่อจากรุ่น Python เข้า
//! ใช้ตัววิเคราะห์จำลอง (`common::FakeAnalyzer`) — เทสต์นี้พิสูจน์กติกาข้อมูลรอบ ๆ AI ไม่ใช่ความแม่นยำของโมเดล
//! "บุคคล" ของรูปทดสอบคือค่า seed ÷ 20 (seed 0 = รูปที่ไม่มีใบหน้า)

mod common;

use common::*;
use serde_json::{json, Value};

fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().expect("array")
}

/// งานเดียว: A ×3 (seed 40), B ×2 (seed 80), C ×1 (seed 120), ไม่มีใบหน้า ×1
fn party(lib: &Lib) -> Value {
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
    lib.import(&root, "single_event", |_| true)
}

fn faces_of(lib: &Lib, filename: &str) -> Vec<Value> {
    arr(&lib.call("get_photo_details", json!({ "photoId": lib.photo_id(filename) }))["faces"]).clone()
}

#[test]
fn model_is_optional_then_one_click_install_analyses_existing_photos() {
    let lib = Lib::with_ai();
    let caps = lib.call("get_capabilities", json!({}));
    assert_eq!(caps["faceAnalysis"]["state"], "not_installed");
    assert_eq!(caps["faceAnalysis"]["available"], false);
    assert!(caps["faceAnalysis"]["licenseNote"].as_str().is_some_and(|s| !s.is_empty()));

    // ไม่มีโมเดล: เพิ่มโฟลเดอร์และดูรูปได้ครบ; รูป "ยังไม่ได้วิเคราะห์" ≠ "ไม่พบใบหน้า" (T09)
    let import = party(&lib);
    let page = lib.query(json!({}));
    assert_eq!(page["total"], 7);
    assert_eq!(page["coverage"]["thumbnailsReady"], 7);
    assert_eq!(
        (page["coverage"]["facesAnalyzed"].as_i64(), page["coverage"]["facesPending"].as_i64()),
        (Some(0), Some(7))
    );
    assert_eq!(lib.try_call("analyze_faces", json!({})).unwrap_err().code, "MODEL_NOT_READY");
    assert_eq!(lib.call("get_review_overview", json!({}))["photosPendingAnalysis"], 7);

    // ติดตั้งด้วยคำสั่งเดียว: ดาวน์โหลด → แตกเฉพาะไฟล์ที่ใช้ → ตรวจ checksum → วิเคราะห์รูปที่มีอยู่ต่อเอง
    let first = lib.call("install_face_model", json!({}));
    assert_eq!(lib.call("install_face_model", json!({}))["id"], first["id"], "กดซ้ำได้งานเดิม");
    assert_eq!(lib.call("get_capabilities", json!({}))["faceAnalysis"]["state"], "installing");
    lib.run_jobs();
    let job = lib.call("get_job", json!({ "jobId": first["id"] }));
    assert_eq!(job["state"], "completed", "{job}");
    assert_eq!(job["kind"], "model");
    let caps = lib.call("get_capabilities", json!({}));
    assert_eq!(
        (caps["faceAnalysis"]["state"].as_str(), caps["faceAnalysis"]["available"].as_bool()),
        (Some("ready"), Some(true))
    );
    let model_dir = std::path::PathBuf::from(caps["faceAnalysis"]["modelPath"].as_str().unwrap());
    let mut files: Vec<String> =
        std::fs::read_dir(&model_dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    files.sort();
    assert_eq!(files, ["det.onnx", "rec.onnx", "verified"], "เก็บเฉพาะไฟล์ที่ใช้ ไม่เหลือไฟล์ดาวน์โหลด");

    let event = lib.call("get_event", json!({ "eventId": import["eventIds"][0] }));
    assert_eq!(event["faceAnalyzedCount"], 7, "รูปเดิมถูกวิเคราะห์ต่อเองหลังติดตั้ง");
    let page = lib.query(json!({}));
    assert_eq!(
        (page["coverage"]["facesAnalyzed"].as_i64(), page["coverage"]["facesPending"].as_i64()),
        (Some(7), Some(0))
    );
    assert_eq!(lib.count("SELECT COUNT(*) FROM faces WHERE origin = 'detector'"), 6);
    assert_eq!(faces_of(&lib, "empty.jpg").len(), 0, "วิเคราะห์แล้ว ไม่พบใบหน้า — ไม่ใช่ข้อผิดพลาด");
    assert_eq!(lib.count("SELECT COUNT(*) FROM job_errors"), 0);
    assert_eq!(lib.call("get_library_summary", json!({}))["unnamedFaceCount"], 6);

    // สแกนซ้ำ/เปิดใหม่: ไม่วิเคราะห์ซ้ำ ไม่เกิดใบหน้าซ้ำ และสถานะโมเดลยังพร้อม
    lib.call("rescan_event", json!({ "eventId": import["eventIds"][0] }));
    lib.run_jobs();
    let lib = lib.reopen();
    lib.run_jobs();
    assert_eq!(lib.count("SELECT COUNT(*) FROM faces"), 6);
    assert_eq!(lib.count("SELECT COUNT(*) FROM face_embeddings"), 6);
    assert_eq!(lib.call("get_capabilities", json!({}))["faceAnalysis"]["state"], "ready");

    // รูปที่เพิ่มหลังติดตั้งถูกวิเคราะห์ในงานเดียวกับการเตรียมข้อมูลรูป
    write_jpeg(&lib.photos().join("2026-11-18 งานเลี้ยง/a4.jpg"), 40);
    lib.call("rescan_event", json!({ "eventId": import["eventIds"][0] }));
    lib.run_jobs();
    assert_eq!(faces_of(&lib, "a4.jpg").len(), 1);
}

#[test]
fn corrupt_download_is_refused_and_can_be_retried() {
    let lib = Lib::with_ai();
    party(&lib);
    publish_fake_model(lib.tmp.path(), true); // ไฟล์ในแหล่งดาวน์โหลดไม่ตรง checksum ที่แอปรู้จัก
    let job = lib.install_model();
    assert_eq!(job["state"], "failed", "{job}");
    assert!(job["blockedReason"].as_str().unwrap().contains("checksum"));
    let caps = lib.call("get_capabilities", json!({}));
    assert_eq!(caps["faceAnalysis"]["state"], "not_installed", "โมเดลที่ตรวจไม่ผ่านต้องไม่ถูกใช้");
    assert_eq!(lib.count("SELECT COUNT(*) FROM faces"), 0);

    publish_fake_model(lib.tmp.path(), false);
    assert_eq!(lib.install_model()["state"], "completed");
    assert_eq!(lib.call("get_capabilities", json!({}))["faceAnalysis"]["state"], "ready");
    assert_eq!(lib.count("SELECT COUNT(*) FROM faces"), 6);
}

#[test]
fn suggestions_are_never_confirmations_and_review_acts_only_on_selected_faces() {
    let lib = Lib::with_ai();
    party(&lib);
    lib.install_model();

    // ยังไม่มีใครมีชื่อ: ไม่มีข้อเสนอ มีแต่กลุ่มใบหน้าที่ยังไม่ทราบชื่อ (กลุ่ม ≥ 2 ใบ) และใบเดี่ยว
    let overview = lib.call("get_review_overview", json!({}));
    assert_eq!(overview["unnamedFaceCount"], 6);
    assert_eq!(arr(&overview["suggested"]).len(), 0);
    let sizes: Vec<i64> = arr(&overview["clusters"]).iter().map(|c| c["faceCount"].as_i64().unwrap()).collect();
    assert_eq!(sizes, [3, 2], "A สามใบ, B สองใบ");
    assert_eq!(overview["singleFaceCount"], 1);
    assert_eq!(lib.count("SELECT COUNT(*) FROM persons"), 0, "กลุ่มใบหน้าไม่ใช่บุคคล");

    // ตั้งชื่อใบเดียวของกลุ่ม A จากตัวดูภาพ (ไม่ต้องลากกรอบเอง)
    let a1 = faces_of(&lib, "a1.jpg");
    assert_eq!(
        (a1[0]["origin"].as_str(), a1[0]["person"].is_null(), a1[0]["suggestion"].is_null()),
        (Some("detector"), true, true)
    );
    let named =
        lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [a1[0]["id"]], "newPersonName": "คุณกานต์" }));
    let kan = named["createdPerson"]["id"].as_str().unwrap().to_string();

    // ใบที่เหลือของ A ได้ "ข้อเสนอ" — ยังไม่นับเป็นรูปของคุณกานต์ และไม่อยู่ในผลค้นแบบยืนยันแล้ว (T18)
    let a2 = faces_of(&lib, "a2.jpg");
    assert!(a2[0]["person"].is_null());
    assert_eq!(a2[0]["suggestion"]["person"]["id"], kan.as_str());
    assert_eq!(a2[0]["suggestion"]["level"], "close");
    assert!(faces_of(&lib, "b1.jpg")[0]["suggestion"].is_null(), "คนอื่นไม่ถูกเสนอเป็นคุณกานต์");
    assert_eq!(lib.filenames(json!({ "personIds": [kan] })), ["a1.jpg"]);
    assert_eq!(lib.call("get_person", json!({ "personId": kan }))["confirmedPhotoCount"], 1);

    let overview = lib.call("get_review_overview", json!({}));
    let group = &overview["suggested"][0];
    assert_eq!((group["person"]["id"].as_str(), group["faceCount"].as_i64()), (Some(kan.as_str()), Some(2)));
    let listed = lib
        .call("get_review_faces", json!({ "kind": "person", "id": kan, "reviewRevision": overview["reviewRevision"] }));
    assert_eq!(listed["total"], 2);
    let mut names: Vec<&str> = arr(&listed["faces"]).iter().map(|f| f["filename"].as_str().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["a2.jpg", "a3.jpg"]);

    // ยืนยันเฉพาะใบที่เลือก (a2): a3 ต้องยังเป็นข้อเสนอ (S16 Acceptance 1)
    let a2_face = arr(&listed["faces"]).iter().find(|f| f["filename"] == "a2.jpg").unwrap()["faceId"].clone();
    let a3_face = arr(&listed["faces"]).iter().find(|f| f["filename"] == "a3.jpg").unwrap()["faceId"].clone();
    lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [a2_face], "personId": kan }));
    assert_eq!(lib.filenames(json!({ "personIds": [kan] })), ["a1.jpg", "a2.jpg"]);
    assert!(faces_of(&lib, "a3.jpg")[0]["person"].is_null());

    // รายการของ revision เก่าใช้ไม่ได้แล้ว: UI ต้องโหลดคิวใหม่ ไม่ทำงานกับรายการที่ผู้ใช้ไม่ได้เห็น
    let stale = lib.try_call(
        "get_review_faces",
        json!({ "kind": "person", "id": kan, "reviewRevision": overview["reviewRevision"] }),
    );
    assert_eq!(stale.unwrap_err().code, "PREVIEW_STALE");

    // "ไม่ใช่บุคคลนี้" ต่อข้อเสนอ: ไม่เสนอคู่นี้อีก แม้เปิดแอปใหม่; ใบหน้า รูป และบุคคลยังอยู่ (T19)
    lib.call("reject_suggestions", json!({ "faceIds": [a3_face], "personId": kan }));
    let lib = lib.reopen();
    let a3 = faces_of(&lib, "a3.jpg");
    assert_eq!(a3.len(), 1);
    assert!(a3[0]["suggestion"].is_null());
    assert_eq!(arr(&lib.call("get_review_overview", json!({}))["suggested"]).len(), 0);
    assert_eq!(lib.query(json!({}))["total"], 7);
    // ยังตั้งชื่อใบนั้นเป็นคนที่ถูกได้
    lib.call(
        "assign_faces",
        json!({ "requestId": new_id(), "faceIds": [a3[0]["id"]], "newPersonName": "คุณกานต์ (อีกคน)" }),
    );
    assert_eq!(arr(&lib.call("list_people", json!({ "text": "กานต์" }))).len(), 2);

    // "ไม่ใช่ใบหน้า" เอาออกจากคิว และไม่ถูกตรวจพบกลับมาเมื่อสแกนซ้ำ
    let c1 = faces_of(&lib, "c1.jpg");
    lib.call("ignore_faces", json!({ "faceIds": [c1[0]["id"]] }));
    let events = lib.call("list_events", json!({}));
    lib.call("rescan_event", json!({ "eventId": events[0]["id"] }));
    lib.run_jobs();
    assert_eq!(faces_of(&lib, "c1.jpg").len(), 0);
    assert_eq!(lib.call("get_library_summary", json!({}))["unnamedFaceCount"], 2, "เหลือ B สองใบ");
}

/// ระหว่างที่งานวิเคราะห์ยังวิ่ง (มีใบหน้าใหม่เข้ามาเรื่อย ๆ) รายการที่ผู้ใช้เปิดดูอยู่ต้องยังใช้ได้
/// มีแต่การตัดสินของผู้ใช้ที่ทำให้รายการนั้นเก่า
#[test]
fn ai_matches_count_as_the_persons_photos_until_the_user_says_no() {
    let lib = Lib::with_ai();
    party(&lib);
    lib.install_model();
    let a1 = faces_of(&lib, "a1.jpg");
    let named =
        lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [a1[0]["id"]], "newPersonName": "คุณกานต์" }));
    let kan = named["createdPerson"]["id"].as_str().unwrap().to_string();

    // หน้าบุคคล: รูปที่ AI จัดให้ถูกนับแยกจากรูปที่ยืนยันแล้ว
    let person = lib.call("get_person", json!({ "personId": kan }));
    assert_eq!((person["confirmedPhotoCount"].as_i64(), person["aiPhotoCount"].as_i64()), (Some(1), Some(2)));
    assert_eq!(arr(&lib.call("list_people", json!({})))[0]["aiPhotoCount"], 2);

    // ค้นหา: ไม่ขอรวม = เฉพาะที่ยืนยันแล้ว; ขอรวม = ได้รูปที่ AI จัดให้ด้วย และบอกว่าใบหน้าไหนเป็นเหตุ
    assert_eq!(lib.filenames(json!({ "personIds": [kan] })), ["a1.jpg"]);
    let with_ai = json!({ "personIds": [kan], "includeSuggested": true, "sort": "filename" });
    let page = lib.query(with_ai.clone());
    assert_eq!(names(&page), ["a1.jpg", "a2.jpg", "a3.jpg"]);
    let items = arr(&page["items"]);
    assert!(arr(&items[0]["suggestedPeople"]).is_empty(), "รูปที่ยืนยันแล้วไม่ถูกบอกว่าเป็นของ AI");
    assert_eq!(items[0]["confirmedPeople"][0]["id"], kan.as_str());
    assert_eq!(items[1]["suggestedPeople"][0]["person"]["id"], kan.as_str());
    let a2_face = items[1]["suggestedPeople"][0]["faceId"].clone();
    assert_eq!(a2_face, faces_of(&lib, "a2.jpg")[0]["id"]);
    // พิมพ์ชื่อในช่องค้นหา และ "เลือกผลทั้งหมด" ใช้กติกาเดียวกัน
    assert_eq!(lib.filenames(json!({ "text": "กานต์" })), ["a1.jpg"]);
    assert_eq!(
        lib.filenames(json!({ "text": "กานต์", "includeSuggested": true, "sort": "filename" })),
        ["a1.jpg", "a2.jpg", "a3.jpg"]
    );
    assert_eq!(lib.call("create_selection", with_ai.clone())["count"], 3);
    // คนอื่นในภาพเดียวกัน: ต้องมีทั้งคู่ (ยืนยันหรือ AI จัดให้) จึงจะเข้าผลแบบ "ทุกคนในภาพเดียวกัน"
    let b1 = faces_of(&lib, "b1.jpg");
    let other =
        lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [b1[0]["id"]], "newPersonName": "คุณเมย์" }));
    let may = other["createdPerson"]["id"].as_str().unwrap().to_string();
    assert_eq!(lib.query(json!({ "personIds": [kan, may], "includeSuggested": true }))["total"], 0);
    assert_eq!(
        lib.query(json!({ "personIds": [kan, may], "personMode": "any", "includeSuggested": true }))["total"],
        5
    );

    // ค้นตามกลุ่ม (ข้อ 61): นับรูปที่ AI จัดให้สมาชิกเมื่อขอรวม เหมือนค้นตามบุคคล
    let team = lib.call("create_group", json!({ "name": "ทีมงาน" }))["id"].clone();
    lib.call("add_group_members", json!({ "groupId": team, "personIds": [kan] }));
    assert_eq!(lib.filenames(json!({ "groupIds": [team] })), ["a1.jpg"]);
    assert_eq!(
        lib.filenames(json!({ "groupIds": [team], "includeSuggested": true, "sort": "filename" })),
        ["a1.jpg", "a2.jpg", "a3.jpg"]
    );
    lib.call("delete_group", json!({ "groupId": team }));

    // หน้ากิจกรรม (แต่งตามคน — DECISIONS ข้อ 32): คนในงานนับรูปที่ AI จัดให้ด้วย บอกว่ายังไม่แต่งกี่รูป คนที่ปักหมุดขึ้นก่อน
    let event_id = lib.call("list_events", json!({}))[0]["id"].clone();
    let people_of = || lib.call("get_event", json!({ "eventId": event_id }))["people"].clone();
    let counts = |p: &Value| {
        (p["photoCount"].as_i64(), p["aiPhotoCount"].as_i64(), p["uneditedPhotoCount"].as_i64(), p["pinned"].as_bool())
    };
    let people = people_of();
    assert_eq!(
        arr(&people).iter().map(|p| p["person"]["displayName"].as_str().unwrap()).collect::<Vec<_>>(),
        ["คุณกานต์", "คุณเมย์"]
    );
    assert_eq!(counts(&people[0]), (Some(3), Some(2), Some(3), Some(false)));
    assert_eq!(counts(&people[1]), (Some(2), Some(1), Some(2), Some(false)));
    lib.call("save_photo_edit", json!({ "photoId": lib.photo_id("a2.jpg"), "settings": { "rotate": 90 } }));
    lib.call("set_person_pinned", json!({ "personId": may, "pinned": true }));
    let people = people_of();
    assert_eq!(people[0]["person"]["id"], may.as_str(), "คนสำคัญ (ปักหมุด) ขึ้นก่อนแม้มีรูปน้อยกว่า");
    // หน้าหลัก: คนที่ปักหมุดบอกว่ายังไม่แต่งกี่รูป (b1 ยืนยัน + b2 AI จัดให้) · รายชื่อหน้าบุคคลไม่คิดตัวเลขนี้
    assert_eq!(lib.call("list_home_people", json!({}))["pinned"][0]["uneditedPhotoCount"], 2);
    assert!(arr(&lib.call("list_people", json!({})))[0].get("uneditedPhotoCount").is_none());
    assert_eq!(counts(&people[1]), (Some(3), Some(2), Some(2), Some(false)), "แต่ง a2 แล้ว เหลือ 2 รูปที่ยังไม่แต่ง");
    assert_eq!(
        names(&lib.query(
            json!({ "personIds": [kan], "includeSuggested": true, "editFilter": "unedited", "sort": "filename" })
        )),
        ["a1.jpg", "a3.jpg"]
    );
    lib.call("reset_photo_edit", json!({ "photoId": lib.photo_id("a2.jpg") }));
    lib.call("set_person_pinned", json!({ "personId": may, "pinned": false }));

    // แจ้งว่าไม่ใช่: รูปนั้นหลุดจากรูปของคุณกานต์ทันทีและไม่กลับมา โดยไม่มีคำยืนยันใดถูกสร้างแทนผู้ใช้
    lib.call("reject_suggestions", json!({ "faceIds": [a2_face], "personId": kan }));
    assert_eq!(names(&lib.query(with_ai)), ["a1.jpg", "a3.jpg"]);
    assert_eq!(lib.call("get_person", json!({ "personId": kan }))["aiPhotoCount"], 1);
    assert_eq!(lib.count("SELECT COUNT(*) FROM face_assignments WHERE revoked_at IS NULL"), 2);

    let overview = lib.call("get_review_overview", json!({}));
    assert_eq!(overview["unexaminedFaceCount"], 0);
    let kan_group = arr(&overview["suggested"]).iter().find(|g| g["person"]["id"] == kan.as_str()).unwrap();
    assert_eq!((kan_group["faceCount"].as_i64(), kan_group["photoCount"].as_i64()), (Some(1), Some(1)));

    // รูปที่แจ้งว่าไม่ใช่ยังดูได้ และคืนได้เมื่อแจ้งผิด: กลับไปเป็นรูปที่ AI จัดให้ตามเดิม (ไม่กลายเป็นคำยืนยัน)
    assert_eq!(lib.call("get_person", json!({ "personId": kan }))["rejectedPhotoCount"], 1);
    let rejected = lib.query(json!({ "rejectedPersonId": kan }));
    assert_eq!(names(&rejected), ["a2.jpg"]);
    assert_eq!(rejected["items"][0]["rejectedFaces"], json!([a2_face]));
    lib.call("restore_suggestions", json!({ "faceIds": [a2_face], "personId": kan }));
    let person = lib.call("get_person", json!({ "personId": kan }));
    assert_eq!((person["rejectedPhotoCount"].as_i64(), person["aiPhotoCount"].as_i64()), (Some(0), Some(2)));
    let back = lib.query(json!({ "personIds": [kan], "includeSuggested": true, "sort": "filename" }));
    assert_eq!(names(&back), ["a1.jpg", "a2.jpg", "a3.jpg"]);
    assert_eq!(lib.query(json!({ "rejectedPersonId": kan }))["total"], 0);
    assert_eq!(lib.count("SELECT COUNT(*) FROM face_assignments WHERE revoked_at IS NULL"), 2);
}

/// ผลจับคู่ของ AI อยู่ในตารางชั่วคราว: คลังที่เพิ่งเปิดยังไม่มี — การค้นตามกลุ่มอย่างเดียว (ไม่เลือกบุคคล) ต้องคิดผลจับคู่ก่อนเอง
#[test]
fn group_only_search_counts_ai_matches_on_a_freshly_opened_library() {
    let lib = Lib::with_ai();
    party(&lib);
    lib.install_model();
    let a1 = faces_of(&lib, "a1.jpg")[0]["id"].clone();
    let named = lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [a1], "newPersonName": "คุณกานต์" }));
    let kan = named["createdPerson"]["id"].clone();
    let team = lib.call("create_group", json!({ "name": "ทีมงาน" }))["id"].clone();
    lib.call("add_group_members", json!({ "groupId": team, "personIds": [kan] }));

    let lib = lib.reopen();
    let found = lib.query(json!({ "groupIds": [team], "includeSuggested": true }));
    assert_eq!(names(&found), ["a1.jpg", "a2.jpg", "a3.jpg"], "คำขอแรกหลังเปิดคลังเป็นการค้นตามกลุ่ม");
    // รูปที่ AI จัดให้บอกว่าใครและเพราะใบหน้าไหน (หน้าจอใช้วาดเครื่องหมายประกาย) · รูปที่ยืนยันแล้วไม่มี
    let ai_people = |i: usize| {
        arr(&found["items"][i]["suggestedPeople"]).iter().map(|s| s["person"]["id"].clone()).collect::<Vec<_>>()
    };
    assert_eq!((ai_people(0), ai_people(1), ai_people(2)), (vec![], vec![kan.clone()], vec![kan.clone()]));

    // เลือกผลทั้งหมดเป็นคำขอแรกก็ได้จำนวนเดียวกัน
    let lib = lib.reopen();
    let all = json!({ "personIds": [], "personMode": "all", "groupIds": [team], "eventIds": [], "faceFilter": "any", "sort": "filename", "limit": 10, "includeSuggested": true });
    assert_eq!(lib.call("create_selection", all)["count"], 3);
}

#[test]
fn review_list_stays_usable_while_analysis_adds_faces() {
    let lib = Lib::with_ai();
    party(&lib);
    lib.install_model();
    let overview = lib.call("get_review_overview", json!({}));
    let cluster = overview["clusters"][0]["clusterId"].clone();
    let args = json!({ "kind": "cluster", "id": cluster, "reviewRevision": overview["reviewRevision"] });
    assert_eq!(lib.call("get_review_faces", args.clone())["total"], 3);

    // รูปใหม่ของคนกลุ่มเดียวกันถูกวิเคราะห์เสร็จหลังจากคิวออกไปแล้ว
    let root = lib.photos().join("2026-11-19 งานที่สอง");
    write_jpeg(&root.join("a4.jpg"), 40);
    write_jpeg(&root.join("d1.jpg"), 160);
    lib.import(&root, "single_event", |_| true);
    assert_eq!(lib.call("get_library_summary", json!({}))["unnamedFaceCount"], 8);

    let listed = lib.call("get_review_faces", args.clone());
    assert_eq!(
        (listed["total"].as_i64(), listed["reviewRevision"].as_i64()),
        (Some(3), overview["reviewRevision"].as_i64())
    );

    // คิวรอบถัดไปเห็นใบหน้าใหม่ และรายการของรอบก่อนใช้ไม่ได้แล้ว (คิวเดียวต่อครั้ง)
    let next = lib.call("get_review_overview", json!({}));
    assert_ne!(next["reviewRevision"], overview["reviewRevision"]);
    assert_eq!((next["unnamedFaceCount"].as_i64(), next["clusters"][0]["faceCount"].as_i64()), (Some(8), Some(4)));
    assert_eq!(lib.try_call("get_review_faces", args).unwrap_err().code, "PREVIEW_STALE");

    // เก็บบุคคลออกจากรายชื่อ = การตัดสิน: ข้อเสนอของคนนั้นหายจากคิว และรายการเดิมเก่า
    let a1 = faces_of(&lib, "a1.jpg");
    let named =
        lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [a1[0]["id"]], "newPersonName": "คุณกานต์" }));
    let kan = named["createdPerson"]["id"].clone();
    let with_kan = lib.call("get_review_overview", json!({}));
    assert_eq!(with_kan["suggested"][0]["faceCount"], 3);
    let args = json!({ "kind": "person", "id": kan, "reviewRevision": with_kan["reviewRevision"] });
    lib.call("get_review_faces", args.clone());
    lib.call("set_person_archived", json!({ "personId": kan, "archived": true }));
    assert_eq!(lib.try_call("get_review_faces", args).unwrap_err().code, "PREVIEW_STALE");
    assert_eq!(arr(&lib.call("get_review_overview", json!({}))["suggested"]).len(), 0);
}

/// ครอปใบหน้าถูกทำตอนวิเคราะห์: คิวตรวจสอบไม่ต้องเปิดต้นฉบับทีละใบ และยังแสดงได้เมื่อไดรฟ์รูปไม่ได้ต่ออยู่
#[test]
fn face_crops_are_ready_after_analysis_without_reopening_originals() {
    let lib = Lib::with_ai();
    party(&lib);
    lib.install_model();
    let crops = std::fs::read_dir(lib.app.cache_dir.join("faces")).unwrap().count();
    assert_eq!(crops, 6, "หนึ่งไฟล์ต่อใบหน้าที่ตรวจพบ ก่อนมีใครขอดู");

    let a1 = faces_of(&lib, "a1.jpg");
    let id = a1[0]["id"].as_str().unwrap();
    assert!(lib.app.face_crop_path(id).is_file());
    std::fs::rename(lib.photos(), lib.photos().with_extension("unplugged")).unwrap();
    let crop = puri_core::api::asset(&lib.app, &format!("face/{id}")).unwrap();
    let img = image::load_from_memory(&crop.bytes).unwrap();
    assert_eq!((img.width(), crop.mime), (img.height(), "image/jpeg"), "ครอปเป็นสี่เหลี่ยมจัตุรัส");
}

/// ใบหน้าที่ตัวตรวจไม่มั่นใจ (คะแนนต่ำกว่า 0.6): AI ไม่เสนอชื่อและไม่จัดกลุ่มให้ แต่ยังเห็นและตั้งชื่อเองได้
#[test]
fn low_confidence_detections_are_not_suggested_or_clustered_but_can_be_named() {
    let lib = Lib::with_ai();
    let root = lib.photos().join("2026-11-18 งานเลี้ยง");
    for (name, seed) in [("a_blur.jpg", 47), ("x_blur1.jpg", 107), ("x_blur2.jpg", 107)] {
        write_jpeg(&root.join(name), seed);
    }
    party(&lib);
    lib.install_model();
    assert_eq!(lib.count("SELECT COUNT(*) FROM faces WHERE score < 0.6"), 3, "ตัววิเคราะห์จำลองให้คะแนนต่ำสามใบ");

    // สองใบเบลอของ "คนเดียวกัน" ไม่ถูกจับเป็นกลุ่ม และทั้งสามใบไม่นับว่ารอตั้งชื่อ (DECISIONS ข้อ 91)
    let overview = lib.call("get_review_overview", json!({}));
    assert_eq!(overview["unnamedFaceCount"], 6);
    assert_eq!(lib.call("get_library_summary", json!({}))["unnamedFaceCount"], 6, "หน้าหลักกับหน้าตรวจสอบบอกเลขเดียวกัน");
    let sizes: Vec<i64> = arr(&overview["clusters"]).iter().map(|c| c["faceCount"].as_i64().unwrap()).collect();
    assert_eq!(sizes, [3, 2], "กลุ่มมีแต่ใบที่ตัวตรวจมั่นใจ");
    assert_eq!(overview["singleFaceCount"], 1, "C หนึ่งใบ");

    // ตั้งชื่อ A แล้ว: ใบคะแนนต่ำของ A ไม่ได้ข้อเสนอ ทั้งในตัวดูภาพและในคิว
    let a1 = faces_of(&lib, "a1.jpg");
    let named =
        lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [a1[0]["id"]], "newPersonName": "คุณกานต์" }));
    let kan = named["createdPerson"]["id"].as_str().unwrap().to_string();
    assert_eq!(faces_of(&lib, "a2.jpg")[0]["suggestion"]["person"]["id"], kan.as_str());
    let blur = faces_of(&lib, "a_blur.jpg");
    assert_eq!(blur.len(), 1, "ใบหน้ายังอยู่ในรูป หน้าจอเป็นคนเลือกว่าจะแสดงไหม");
    assert_eq!((blur[0]["clear"].as_bool(), faces_of(&lib, "a2.jpg")[0]["clear"].as_bool()), (Some(false), Some(true)));
    assert!(blur[0]["suggestion"].is_null() && blur[0]["person"].is_null());
    assert_eq!(lib.call("get_review_overview", json!({}))["suggested"][0]["faceCount"], 2);

    // ผู้ใช้ยังตั้งชื่อใบนั้นเองได้ และค้นเจอทันที
    lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [blur[0]["id"]], "personId": kan }));
    assert_eq!(lib.filenames(json!({ "personIds": [kan] })), ["a1.jpg", "a_blur.jpg"]);
}

/// "เห็นชัด" ตัดสินจากคะแนน ความแคบของกรอบ และขนาด · มีผลแค่กับการชวนตั้งชื่อ ไม่เปลี่ยนการจับคู่ของ AI (DECISIONS ข้อ 91)
#[test]
fn unclear_faces_are_not_queued_for_naming_but_ai_matches_stay() {
    let lib = Lib::with_ai();
    party(&lib);
    lib.install_model();
    let set = |name: &str, w: f64, h: f64, score: Option<f64>| {
        let id = faces_of(&lib, name)[0]["id"].as_str().unwrap().to_string();
        rusqlite::Connection::open(&lib.app.db_path)
            .unwrap()
            .execute(
                "UPDATE faces SET bbox_w = ?2, bbox_h = ?3, score = ?4 WHERE id = ?1",
                rusqlite::params![id, w, h, score],
            )
            .unwrap();
        faces_of(&lib, name)[0]["clear"].as_bool().unwrap()
    };
    let photo = lib.call("get_photo_details", json!({ "photoId": lib.photo_id("a1.jpg") }));
    let (pw, ph) = (photo["width"].as_f64().unwrap(), photo["height"].as_f64().unwrap());
    // กรอบสูง `tall` เท่าของด้านยาว กว้าง `aspect` เท่าของความสูง (วัดเป็นพิกเซล ไม่ใช่สัดส่วนของภาพ)
    let clear = |tall: f64, aspect: f64, score: Option<f64>| {
        let px = tall * pw.max(ph);
        set("b1.jpg", px * aspect / pw, px / ph, score)
    };
    assert!(clear(0.05, 0.77, Some(0.75)), "หน้าเล็ก หันตรง คะแนนพอ");
    assert!(!clear(0.05, 0.77, Some(0.69)), "หน้าเล็กที่เบลอหรือถูกบัง");
    assert!(!clear(0.05, 0.51, Some(0.70)), "กรอบแคบ = เกือบหันหลัง");
    assert!(!clear(0.05, 0.69, Some(0.73)), "หันข้างและเบลอ");
    assert!(clear(0.05, 0.62, Some(0.87)), "หันข้างแต่ชัด");
    assert!(clear(0.10, 0.59, Some(0.70)), "หน้าใหญ่หันข้าง ยังรู้ว่าเป็นใคร");
    assert!(!clear(0.10, 0.61, Some(0.64)), "หน้าใหญ่แต่ตัวตรวจไม่มั่นใจ");
    assert!(clear(0.02, 0.30, None), "กรอบที่ผู้ใช้วาดเอง (ไม่มีคะแนน) ชัดเสมอ");
    clear(0.05, 0.77, Some(0.9));

    // ใบที่ไม่ชัดแต่ AI จับคู่ได้: ยังเป็นรูปของคนนั้น และยังอยู่ในคิวให้กด ใช่/ไม่ใช่
    let a1 = faces_of(&lib, "a1.jpg")[0]["id"].clone();
    let named = lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [a1], "newPersonName": "คุณกานต์" }));
    let kan = named["createdPerson"]["id"].clone();
    let found = || names(&lib.query(json!({ "personIds": [kan], "includeSuggested": true })));
    assert_eq!(found(), ["a1.jpg", "a2.jpg", "a3.jpg"]);
    let before = lib.call("get_review_overview", json!({}));
    assert_eq!(
        (
            before["unnamedFaceCount"].as_i64(),
            before["suggested"][0]["faceCount"].as_i64(),
            before["singleFaceCount"].as_i64()
        ),
        (Some(5), Some(2), Some(1))
    );
    assert!(!set("a2.jpg", 0.02, 0.05, Some(0.66)));
    assert!(!set("c1.jpg", 0.02, 0.05, Some(0.66)));
    let lib = lib.reopen();
    assert_eq!(
        names(&lib.query(json!({ "personIds": [kan], "includeSuggested": true }))),
        ["a1.jpg", "a2.jpg", "a3.jpg"]
    );
    let after = lib.call("get_review_overview", json!({}));
    assert_eq!(
        (
            after["unnamedFaceCount"].as_i64(),
            after["suggested"][0]["faceCount"].as_i64(),
            after["singleFaceCount"].as_i64()
        ),
        (Some(3), Some(2), Some(0)),
        "a2 กับ c1 ไม่นับว่ารอตั้งชื่อ แต่ข้อเสนอของ a2 ยังอยู่"
    );
    assert_eq!(lib.call("get_library_summary", json!({}))["unnamedFaceCount"], 3);
}

/// วาดกรอบทับใบหน้าที่ตัวตรวจพบไว้แล้ว (ใบที่ไม่ชัดไม่มีกรอบบนจอ) = ตั้งชื่อใบนั้น ไม่เกิดกรอบซ้อน
#[test]
fn drawing_over_a_detected_face_names_it_instead_of_adding_another() {
    let lib = Lib::with_ai();
    party(&lib);
    lib.install_model();
    let found = faces_of(&lib, "b1.jpg")[0].clone();
    let b = &found["bbox"];
    let near = json!({ "x": b["x"].as_f64().unwrap() + 0.01, "y": b["y"], "w": b["w"], "h": b["h"] });
    let draw = |bbox: Value, name: &str| {
        lib.call(
            "create_manual_face",
            json!({ "requestId": new_id(), "photoId": lib.photo_id("b1.jpg"), "bbox": bbox, "newPersonName": name }),
        )
    };
    draw(near.clone(), "คุณบี");
    let faces = faces_of(&lib, "b1.jpg");
    assert_eq!(
        (faces.len(), &faces[0]["id"], faces[0]["person"]["displayName"].as_str()),
        (1, &found["id"], Some("คุณบี"))
    );
    // ใบที่มีชื่อแล้วไม่ถูกแย่ง และกรอบที่อื่นยังเป็นใบใหม่
    draw(near, "คุณซี");
    draw(json!({ "x": 0.7, "y": 0.1, "w": 0.1, "h": 0.1 }), "คุณดี");
    assert_eq!(faces_of(&lib, "b1.jpg").len(), 3);
    assert_eq!(faces_of(&lib, "b1.jpg").iter().filter(|f| f["person"]["displayName"] == "คุณบี").count(), 1);
}

#[test]
fn manual_labels_survive_analysis_and_gain_an_embedding() {
    let lib = Lib::with_ai();
    party(&lib);
    // ผู้ใช้ลากกรอบและตั้งชื่อเองก่อนมีโมเดล (กรอบทับตำแหน่งที่ตัววิเคราะห์จะพบ)
    let manual = lib.call(
        "create_manual_face",
        json!({ "requestId": new_id(), "photoId": lib.photo_id("b1.jpg"), "bbox": { "x": 0.32, "y": 0.22, "w": 0.24, "h": 0.38 }, "newPersonName": "คุณเมย์" }),
    );
    let may = manual["createdPerson"]["id"].as_str().unwrap().to_string();
    lib.install_model();

    let b1 = faces_of(&lib, "b1.jpg");
    assert_eq!(b1.len(), 1, "ไม่มีกรอบซ้ำบนใบหน้าเดียวกัน");
    assert_eq!(
        (b1[0]["origin"].as_str(), b1[0]["person"]["id"].as_str()),
        (Some("manual"), Some(may.as_str())),
        "คำยืนยันของผู้ใช้ไม่ถูกทับ"
    );
    assert_eq!(
        lib.count(
            "SELECT COUNT(*) FROM face_embeddings fe JOIN faces f ON f.id = fe.face_id WHERE f.origin = 'manual'"
        ),
        1
    );
    // กรอบที่วาดเองกลายเป็นตัวอย่างให้ AI เสนอใบอื่นของคนเดียวกัน
    assert_eq!(faces_of(&lib, "b2.jpg")[0]["suggestion"]["person"]["id"], may.as_str());
    assert_eq!(lib.filenames(json!({ "personIds": [may] })), ["b1.jpg"]);
}

/// ฐานข้อมูลแบบเดียวกับ PuriPhotoSearch รุ่น Python (เฉพาะตารางที่ตัวนำเข้าอ่าน)
fn legacy_db(path: &std::path::Path) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(
        "CREATE TABLE persons (id INTEGER PRIMARY KEY, name TEXT NOT NULL, created_at TEXT, group_name TEXT);
         CREATE TABLE person_embeddings (id INTEGER PRIMARY KEY, person_id INTEGER, photo_path TEXT, embedding BLOB, thumbnail BLOB, is_primary INTEGER);
         CREATE TABLE event_folders (id INTEGER PRIMARY KEY, folder_path TEXT);
         CREATE TABLE photos (id INTEGER PRIMARY KEY, file_path TEXT);
         CREATE TABLE faces (id INTEGER PRIMARY KEY, photo_id INTEGER, embedding BLOB);
         INSERT INTO persons VALUES (1, 'คุณกานต์', '2026-03-09 10:00:00', 'ทีมงาน'), (2, 'สมชาย', '2026-03-09 10:01:00', NULL),
                                    (3, 'สมชาย', '2026-03-10 09:00:00', 'ทีมงาน');",
    )
    .unwrap();
    let old_vector = vec![7u8; 2048]; // เวกเตอร์ของโมเดลเดิม: ต้องไม่ถูกนำมาใช้
    for (person, seed, primary) in [(1, 40u8, 1), (1, 40, 0), (2, 80, 1), (3, 200, 1)] {
        conn.execute(
            "INSERT INTO person_embeddings(person_id, photo_path, embedding, thumbnail, is_primary) VALUES (?1, '/gone.jpg', ?2, ?3, ?4)",
            rusqlite::params![person, old_vector, jpeg_bytes(48, 48, seed), primary],
        )
        .unwrap();
    }
}

#[test]
fn legacy_people_import_is_read_only_idempotent_and_only_suggests() {
    let lib = Lib::with_ai();
    party(&lib);
    lib.install_model();
    let legacy = lib.tmp.path().join("photosearch.db");
    legacy_db(&legacy);
    let before = std::fs::read(&legacy).unwrap();

    // ข้อเสนอตอนเปิดแอปครั้งแรก: นับคนที่ยังไม่ได้นำเข้า และจำว่าผู้ใช้ปิดข้อเสนอแล้ว
    let pending = |lib: &Lib| puri_core::legacy::pending_people(&lib.app, legacy.to_str()).unwrap();
    assert_eq!(pending(&lib), 3);
    assert_eq!(lib.call("get_setup_state", json!({}))["dismissed"], false);
    lib.call("dismiss_setup", json!({}));
    lib.call("dismiss_setup", json!({}));
    assert_eq!(lib.call("get_setup_state", json!({}))["dismissed"], true);

    let req = new_id();
    let args = json!({ "path": legacy, "requestId": req });
    let result = lib.call("import_legacy_people", args.clone());
    assert_eq!(pending(&lib), 0, "นำเข้าแล้วไม่เหลือให้เสนอ");
    assert_eq!(
        (result["personsCreated"].as_i64(), result["groupsCreated"].as_i64(), result["samplesImported"].as_i64()),
        (Some(3), Some(1), Some(4))
    );
    assert_eq!(lib.call("import_legacy_people", args), result, "retry คำขอเดิมได้ผลเดิม");
    let again = lib.call("import_legacy_people", json!({ "path": legacy, "requestId": new_id() }));
    assert_eq!(
        (again["personsCreated"].as_i64(), again["personsSkipped"].as_i64(), again["samplesImported"].as_i64()),
        (Some(0), Some(3), Some(0)),
        "รันซ้ำไม่สร้างคนซ้ำ"
    );
    assert_eq!(std::fs::read(&legacy).unwrap(), before, "ฐานเดิมไม่ถูกแก้แม้ byte เดียว");
    assert!(!legacy.with_extension("db-wal").exists() && !lib.tmp.path().join("photosearch.db-shm").exists());

    // ชื่อซ้ำยังเป็นคนละคน, กลุ่มถูกสร้างครั้งเดียว, ภาพตัวแทนมาจากใบหน้าตัวอย่าง และยังไม่มีรูปยืนยัน
    let people = lib.call("list_people", json!({}));
    assert_eq!(arr(&people).len(), 3);
    assert_eq!(arr(&lib.call("list_people", json!({ "text": "สมชาย" }))).len(), 2);
    assert_eq!(lib.call("list_groups", json!({}))[0]["memberCount"], 2);
    let kan = arr(&people).iter().find(|p| p["displayName"] == "คุณกานต์").unwrap().clone();
    assert_eq!(kan["confirmedPhotoCount"], 0);
    assert!(kan["coverFaceId"].is_null());
    let cover = kan["coverAsset"].as_str().unwrap();
    assert!(cover.starts_with("sample/"));
    assert_eq!(puri_core::api::asset(&lib.app, cover).unwrap().mime, "image/jpeg");

    // worker สร้างเวกเตอร์ของภาพตัวอย่างด้วยโมเดลปัจจุบัน (ไม่ใช้เวกเตอร์เดิม) แล้วจึงมีข้อเสนอ
    assert_eq!(result["samplesPendingEmbedding"], 4);
    lib.run_jobs();
    assert_eq!(
        lib.count("SELECT COUNT(*) FROM person_reference_samples WHERE vector IS NOT NULL AND space = 'fake-space-v1'"),
        4
    );
    assert_eq!(
        lib.count(
            "SELECT COUNT(*) FROM person_reference_samples WHERE length(vector) = 2048 AND vector = zeroblob(2048)"
        ),
        0
    );
    let overview = lib.call("get_review_overview", json!({}));
    let by_name: Vec<(String, i64)> = arr(&overview["suggested"])
        .iter()
        .map(|g| (g["person"]["displayName"].as_str().unwrap().to_string(), g["faceCount"].as_i64().unwrap()))
        .collect();
    assert_eq!(by_name, [("คุณกานต์".to_string(), 3), ("สมชาย".to_string(), 2)], "เสนอจากใบหน้าตัวอย่างที่นำเข้า");
    let kan_id = kan["id"].as_str().unwrap();
    assert_eq!(lib.query(json!({ "personIds": [kan_id] }))["total"], 0, "ข้อเสนอจากข้อมูลเดิมไม่นับเป็นยืนยันแล้ว");

    // ผู้ใช้ยืนยันทั้งกลุ่มที่เห็น → ค้นเจอ และจำนวนรูปนับจากคำยืนยัน
    let listed = lib.call(
        "get_review_faces",
        json!({ "kind": "person", "id": kan_id, "reviewRevision": overview["reviewRevision"] }),
    );
    let ids: Vec<Value> = arr(&listed["faces"]).iter().map(|f| f["faceId"].clone()).collect();
    lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": ids, "personId": kan_id }));
    assert_eq!(lib.filenames(json!({ "personIds": [kan_id] })), ["a1.jpg", "a2.jpg", "a3.jpg"]);
    let kan = lib.call("get_person", json!({ "personId": kan_id }));
    assert_eq!(kan["confirmedPhotoCount"], 3);
    assert!(kan["coverAsset"].as_str().unwrap().starts_with("face/"), "มีใบหน้ายืนยันแล้ว ใช้เป็นภาพตัวแทนแทนภาพที่นำเข้า");

    // เลือกรูปหลักเอง (ข้อ 92): รายการให้เลือกมีเฉพาะใบที่ยืนยันแล้ว หน้าที่เห็นชัดมาก่อน
    let blurred = faces_of(&lib, "a1.jpg")[0]["id"].as_str().unwrap().to_string();
    let conn = rusqlite::Connection::open(&lib.app.db_path).unwrap();
    conn.execute("UPDATE faces SET score = 0.61 WHERE id = ?1", [&blurred]).unwrap();
    let choices = lib.call("list_person_faces", json!({ "personId": kan_id }));
    assert_eq!(arr(&choices).len(), 3);
    assert_eq!(choices[2]["faceId"], blurred.as_str(), "ใบที่เห็นไม่ชัดอยู่ท้าย");
    let wanted = choices[0]["faceId"].as_str().unwrap();
    lib.call("set_person_cover", json!({ "personId": kan_id, "faceId": wanted }));
    assert_eq!(lib.call("get_person", json!({ "personId": kan_id }))["coverFaceId"], wanted);
}

#[test]
fn person_cover_is_the_first_confirmed_face_still_in_the_library() {
    // ภาพตัวแทน (เมื่อผู้ใช้ไม่ได้เลือกเอง) = ใบหน้ายืนยันรหัสแรกที่ยังนับอยู่ ตรงกับ v_confirmed ทุกหน้าที่แสดงบุคคล
    let lib = Lib::with_ai();
    party(&lib);
    let root = lib.photos().join("2026-11-20 งานที่สอง");
    write_jpeg(&root.join("x1.jpg"), 40);
    write_jpeg(&root.join("x2.jpg"), 40);
    lib.import(&root, "single_event", |_| true);
    lib.install_model();
    let events = lib.call("list_events", json!({}));
    let event = |title: &str| arr(&events).iter().find(|e| e["title"] == title).expect("มีกิจกรรม")["id"].clone();
    let (party_id, second_id) = (event("งานเลี้ยง"), event("งานที่สอง"));
    // a3 ไม่ได้ยืนยัน: AI จัดให้ — ป้ายชื่อของรูปนั้นต้องใช้ภาพตัวแทนเดียวกัน
    let files = ["a1.jpg", "a2.jpg", "x1.jpg", "x2.jpg"];
    let ids: Vec<Value> = files.iter().map(|f| faces_of(&lib, f)[0]["id"].clone()).collect();
    let named = lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": ids, "newPersonName": "คุณกานต์" }));
    let kan = named["createdPerson"]["id"].as_str().unwrap().to_string();

    let cover = || lib.call("get_person", json!({ "personId": kan }))["coverAsset"].as_str().map(str::to_string);
    let is_first_confirmed = |asset: &str| {
        let first = format!("SELECT MIN(face_id) FROM v_confirmed WHERE person_id = '{kan}'");
        lib.count(&format!("SELECT COALESCE('face/' || ({first}) = '{asset}', 0)")) == 1
    };
    let check = |when: &str| {
        let asset = cover().unwrap_or_else(|| panic!("{when}: ต้องมีภาพตัวแทน"));
        assert!(is_first_confirmed(&asset), "{when}: {asset}");
        let page = lib.query(json!({ "personIds": [kan], "includeSuggested": true }));
        for photo in arr(&page["items"]) {
            let shown = photo["confirmedPeople"].get(0).unwrap_or(&photo["suggestedPeople"][0]["person"]);
            assert_eq!(shown["coverAsset"], asset.as_str(), "{when}: ในตารางรูปต้องเป็นภาพเดียวกัน");
        }
        (asset, names(&page).len())
    };
    let archive = |event: &Value, archived: bool| {
        lib.call("set_event_archived", json!({ "eventId": event, "archived": archived }))
    };

    let (all, photos) = check("ทุกใบอยู่ในคลัง");
    assert_eq!(photos, 5, "ยืนยันแล้ว 4 + AI จัดให้ 1");
    // กิจกรรมที่นำออกแล้วไม่ให้ภาพตัวแทน ไม่ว่าใบหน้ารหัสแรกจะอยู่กิจกรรมไหน
    archive(&party_id, true);
    let (only_second, _) = check("เหลือกิจกรรมที่สอง");
    archive(&party_id, false);
    archive(&second_id, true);
    let (only_first, _) = check("เหลือกิจกรรมแรก");
    assert_ne!(only_first, only_second);
    archive(&party_id, true);
    assert_eq!(cover(), None, "ไม่เหลือใบหน้าที่นับอยู่");
    archive(&party_id, false);
    archive(&second_id, false);
    assert_eq!(check("นำกลับครบ").0, all);
    // เอาชื่อออกจากใบที่เป็นภาพตัวแทน: ใบถัดไปขึ้นมาแทน
    lib.call("unassign_faces", json!({ "faceIds": [all.strip_prefix("face/").unwrap()] }));
    assert_ne!(check("เอาชื่อใบแรกออก").0, all);
}

#[test]
fn library_from_v1_upgrades_in_place() {
    // คลังของรุ่น 2.0.0-alpha.1 (schema v1) ที่มีข้อมูลอยู่ ต้องเปิดได้และข้อมูลครบหลังอัปเกรด
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::create_dir_all(tmp.path().join("data")).unwrap();
    {
        let conn = rusqlite::Connection::open(tmp.path().join("data/library.sqlite")).unwrap();
        conn.execute_batch(include_str!("../migrations/0001_init.sql")).unwrap();
        conn.execute_batch(
            "PRAGMA user_version = 1; PRAGMA application_id = 1347768905;
             INSERT INTO meta VALUES ('library_id', 'lib-1'), ('name', 'คลังเดิม'), ('created_at', 'x'), ('data_revision', '9');
             INSERT INTO events(id, title, title_key, created_at) VALUES ('e1', 'งานเดิม', 'งานเดิม', 'x');
             INSERT INTO jobs(id, kind, state, stage, title, event_id, dedup_key, total, done, created_at, updated_at)
               VALUES ('j1', 'catalog', 'completed', 'done', 'งานเดิม', 'e1', 'catalog:e1', 5, 5, 'x', 'x');
             INSERT INTO job_errors(job_id, filename, code, message, created_at) VALUES ('j1', 'bad.jpg', 'DECODE_FAILED', 'm', 'x');
             INSERT INTO persons(id, display_name, name_key, created_at) VALUES ('p1', 'คุณกานต์', 'คุณกานต์', 'x');",
        )
        .unwrap();
    }
    let app = puri_core::App::open(puri_core::Options {
        data_dir: tmp.path().join("data"),
        cache_dir: tmp.path().join("cache"),
        sink: std::sync::Arc::new(puri_core::NoopSink),
        folder_picker: "native",
        start_worker: false,
        face_engine: None,
        face_engine_unavailable: "",
        subject_engine: None,
    })
    .unwrap();
    let call = |cmd: &str, args: Value| puri_core::api::dispatch(&app, cmd, args).unwrap();
    assert_eq!(call("get_capabilities", json!({}))["schemaVersion"], 14);
    assert_eq!(call("get_library_summary", json!({}))["name"], "คลังเดิม");
    let job = call("get_job", json!({ "jobId": "j1" }));
    assert_eq!((job["state"].as_str(), job["counts"]["done"].as_i64()), (Some("completed"), Some(5)));
    assert_eq!(call("list_job_errors", json!({ "jobId": "j1" }))[0]["filename"], "bad.jpg");
    assert_eq!(call("list_people", json!({}))[0]["displayName"], "คุณกานต์");
    assert!(call("list_people", json!({}))[0]["coverAsset"].is_null());

    // คลังเดิมถูกเก็บไว้ก่อนเปลี่ยน schema: ชุดสำรองยังเป็นรุ่น 1 และกู้กลับได้
    let kept = call("get_backup_status", json!({}));
    let before = &kept["automatic"][0];
    assert_eq!((before["kind"].as_str(), before["schemaVersion"].as_i64()), (Some("before_upgrade"), Some(1)));
    assert_eq!(before["counts"]["persons"], 1);
    let preview = call("preview_restore", json!({ "path": before["path"] }));
    assert_eq!(preview["needsUpgrade"], true);
}

#[test]
fn merging_duplicate_people_keeps_samples_confirmations_groups_and_pins() {
    let lib = Lib::with_ai();
    party(&lib);
    lib.install_model();
    let legacy = lib.tmp.path().join("photosearch.db");
    legacy_db(&legacy);
    let import = json!({ "path": legacy, "requestId": new_id() });
    lib.call("import_legacy_people", import);
    lib.run_jobs();

    // รุ่นเดิมมี "สมชาย" สองคน: คนแรกไม่มีกลุ่ม, คนที่สองอยู่ในกลุ่มทีมงาน
    let somchai = arr(&lib.call("list_people", json!({ "text": "สมชาย" }))).clone();
    assert_eq!(somchai.len(), 2);
    let in_group = |p: &Value| !arr(&p["groups"]).is_empty();
    let keep = somchai.iter().find(|p| !in_group(p)).unwrap()["id"].as_str().unwrap().to_string();
    let dup = somchai.iter().find(|p| in_group(p)).unwrap()["id"].as_str().unwrap().to_string();
    let b1 = faces_of(&lib, "b1.jpg")[0]["id"].clone();
    lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [b1], "personId": dup }));
    lib.call("set_person_pinned", json!({ "personId": dup, "pinned": true }));
    let version = lib.call("get_person", json!({ "personId": dup }))["recordVersion"].clone();
    lib.call(
        "save_person",
        json!({ "personId": dup, "expectedVersion": version, "requestId": new_id(), "displayName": "สมชาย", "aliases": ["ชาย"] }),
    );

    let req = new_id();
    let args = json!({ "targetId": keep, "sourceIds": [dup, keep], "requestId": req });
    let merged = lib.call("merge_persons", args.clone());
    assert_eq!(
        (merged["personId"].as_str(), merged["merged"].as_i64()),
        (Some(keep.as_str()), Some(1)),
        "ไม่รวมคนเข้ากับตัวเอง"
    );
    assert_eq!(lib.call("merge_persons", args), merged, "ส่งคำขอเดิมซ้ำได้ผลเดิม");

    let people = arr(&lib.call("list_people", json!({ "text": "สมชาย", "includeArchived": true }))).clone();
    assert_eq!(people.len(), 1, "เหลือสมชายคนเดียว");
    let person = lib.call("get_person", json!({ "personId": keep }));
    assert_eq!(person["pinned"], true, "หมุดของคนที่ถูกรวมย้ายมา");
    assert_eq!(arr(&person["groups"]).len(), 1, "กลุ่มของคนที่ถูกรวมย้ายมา");
    assert_eq!(person["aliases"], json!(["ชาย"]), "ชื่ออื่นย้ายมา (ชื่อเดียวกันไม่ซ้ำเป็นชื่ออื่น)");
    assert_eq!(lib.filenames(json!({ "personIds": [keep] })), ["b1.jpg"], "คำยืนยันใบหน้าย้ายมา");
    assert_eq!(lib.count(&format!("SELECT COUNT(*) FROM person_reference_samples WHERE person_id = '{keep}'")), 2);
    assert_eq!(lib.count(&format!("SELECT COUNT(*) FROM persons WHERE id = '{dup}'")), 0);

    // นำเข้ารุ่นเดิมอีกครั้งไม่สร้างคนที่รวมไปแล้วกลับมา
    let again = lib.call("import_legacy_people", json!({ "path": legacy, "requestId": new_id() }));
    assert_eq!((again["personsCreated"].as_i64(), again["personsSkipped"].as_i64()), (Some(0), Some(3)));

    let gone = lib.try_call("merge_persons", json!({ "targetId": keep, "sourceIds": [dup], "requestId": new_id() }));
    assert_eq!(gone.unwrap_err().code, "NOT_FOUND");
    let alone = lib.try_call("merge_persons", json!({ "targetId": keep, "sourceIds": [keep], "requestId": new_id() }));
    assert_eq!(alone.unwrap_err().code, "INVALID_INPUT");
}

/// ทุกตารางที่การรวมบุคคลแตะ เรียงแล้ว (ไม่รวม `record_version` ของบุคคลที่เก็บไว้ ซึ่งนับขึ้นทุกครั้งที่ข้อมูลเปลี่ยน)
fn people_state(lib: &Lib, skip_version_of: &str) -> Vec<String> {
    let conn = rusqlite::Connection::open(lib.tmp.path().join("data/library.sqlite")).unwrap();
    let mut out = vec![];
    for (table, sql) in [
        (
            "persons",
            format!(
                "SELECT id || '|' || display_name || '|' || name_key || '|' || ifnull(nickname, '-') || '|' || notes || '|' ||
                        ifnull(cover_face_id, '-') || '|' || catalog_state || '|' || created_at || '|' ||
                        CASE WHEN id = '{skip_version_of}' THEN 0 ELSE record_version END FROM persons"
            ),
        ),
        ("aliases", "SELECT person_id || '|' || alias || '|' || alias_key FROM person_aliases".to_string()),
        (
            "assignments",
            "SELECT id || '|' || face_id || '|' || person_id || '|' || decision_origin || '|' || operation_id || '|' ||
                    ifnull(revoked_at, '-') || '|' || ifnull(revoked_operation_id, '-') FROM face_assignments"
                .to_string(),
        ),
        ("groups", "SELECT person_id || '|' || group_id FROM person_groups".to_string()),
        ("pins", "SELECT person_id || '|' || position || '|' || created_at FROM pinned_persons".to_string()),
        ("recent", "SELECT person_id || '|' || last_viewed_at FROM recent_person_views".to_string()),
        ("samples", "SELECT id || '|' || person_id FROM person_reference_samples".to_string()),
        ("rejections", "SELECT face_id || '|' || person_id || '|' || created_at FROM face_rejections".to_string()),
        ("legacy", "SELECT kind || '|' || legacy_id || '|' || new_id FROM legacy_id_map".to_string()),
    ] {
        let mut stmt = conn.prepare(&sql).unwrap();
        let mut rows: Vec<String> = stmt.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
        rows.sort();
        out.extend(rows.into_iter().map(|row| format!("{table}: {row}")));
    }
    out
}

#[test]
fn s17_merge_can_be_undone_and_gives_each_person_their_own_back() {
    let lib = Lib::with_ai();
    party(&lib);
    lib.install_model();
    let sql = |q: &str| {
        let conn = rusqlite::Connection::open(lib.tmp.path().join("data/library.sqlite")).unwrap();
        conn.execute(q, []).unwrap();
    };
    let face = |name: &str| faces_of(&lib, name)[0]["id"].as_str().unwrap().to_string();
    let created = |r: Value| r["createdPerson"]["id"].as_str().unwrap().to_string();
    let named = |file: &str, name: &str| {
        created(
            lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [face(file)], "newPersonName": name })),
        )
    };
    let undo = |op: &Value| lib.try_call("undo_operation", json!({ "operationId": op }));
    let (a1, a2, b1, b2, c1) = (face("a1.jpg"), face("a2.jpg"), face("b1.jpg"), face("b2.jpg"), face("c1.jpg"));

    // คุณกานต์ถูกเพิ่มไว้สามครั้ง: คนที่เก็บไว้ (a1) · ซ้ำ ๑ (a2) · ซ้ำ ๒ (a3) — และคุณเมย์ (b1) ที่ไม่เกี่ยว
    //   คำแจ้ง "ไม่ใช่" ครบทุกแบบ: ของคนที่ซ้ำอย่างเดียว (b1) · มีทั้งสองฝั่ง (b2) · ของคนที่เก็บไว้ต่อใบที่คนซ้ำยืนยัน (a2) ·
    //   ของคนซ้ำต่อใบที่คนที่เก็บไว้ยืนยัน (a1)
    let kan = named("a1.jpg", "คุณกานต์");
    lib.call("reject_suggestions", json!({ "faceIds": [a2, b2], "personId": kan }));
    let dup1 = named("a2.jpg", "คุณกานต์ (ซ้ำ)");
    let dup2 = named("a3.jpg", "กานต์");
    let may = named("b1.jpg", "คุณเมย์");
    lib.call("reject_suggestions", json!({ "faceIds": [b1, b2, a1], "personId": dup1 }));
    // คำยืนยันที่ถอนไปแล้วของคนซ้ำ (c1) ต้องกลับไปอยู่กับคนซ้ำด้วย ไม่ค้างที่คนที่เก็บไว้
    lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [c1], "personId": dup1 }));
    lib.call("unassign_faces", json!({ "faceIds": [c1] }));
    lib.call("set_person_cover", json!({ "personId": dup1, "faceId": a2 }));
    let team = lib.call("create_group", json!({ "name": "ทีมงาน" }))["id"].clone();
    let family = lib.call("create_group", json!({ "name": "ครอบครัว" }))["id"].clone();
    let save = |id: &str, name: &str, extra: Value| {
        let version = lib.call("get_person", json!({ "personId": id }))["recordVersion"].clone();
        let mut args =
            json!({ "personId": id, "expectedVersion": version, "requestId": new_id(), "displayName": name });
        for (k, v) in extra.as_object().unwrap() {
            args[k] = v.clone();
        }
        lib.call("save_person", args);
    };
    save(&kan, "คุณกานต์", json!({ "notes": "เดิม", "aliases": ["พี่กานต์"], "groupIds": [team] }));
    save(
        &dup1,
        "คุณกานต์ (ซ้ำ)",
        json!({ "nickname": "กาน", "notes": "จากงานเลี้ยง", "aliases": ["พี่กานต์", "K"], "groupIds": [team, family] }),
    );
    lib.call("set_person_pinned", json!({ "personId": dup1, "pinned": true }));
    lib.call("set_person_pinned", json!({ "personId": dup2, "pinned": true }));
    lib.call("record_person_view", json!({ "personId": dup1 }));
    sql(&format!(
        "INSERT INTO person_reference_samples(id, person_id, thumbnail, source, created_at)
         VALUES ('sample-1', '{dup1}', x'00', 'legacy', '2026-12-01T00:00:00Z')"
    ));
    sql(&format!("INSERT INTO legacy_id_map(kind, legacy_id, new_id) VALUES ('person', 'old-7', '{dup1}')"));

    let start = people_state(&lib, &kan);
    let merge_args = json!({ "targetId": kan, "sourceIds": [dup1, dup2], "requestId": new_id() });
    let merged = lib.call("merge_persons", merge_args.clone());
    assert_eq!(merged["merged"], 2);
    assert_eq!(lib.call("merge_persons", merge_args)["operationId"], merged["operationId"], "ส่งซ้ำได้รหัสรายการเดิม");
    let person = lib.call("get_person", json!({ "personId": kan }));
    assert_eq!((person["confirmedPhotoCount"].as_i64(), person["pinned"].as_bool()), (Some(3), Some(true)));
    assert_eq!(arr(&person["aliases"]).len(), 4, "พี่กานต์ · K · คุณกานต์ (ซ้ำ) · กานต์");
    assert_ne!(people_state(&lib, &kan), start);

    // ย้อน: ทุกตารางกลับเป็นอย่างก่อนรวม ทุกแถว · ย้อนซ้ำได้ผลเดิม
    let undone = undo(&merged["operationId"]).unwrap();
    assert_eq!((undone["restoredPeople"].as_i64(), undone["removedPerson"].as_bool()), (Some(2), Some(false)));
    assert_eq!(people_state(&lib, &kan), start);
    assert_eq!(undo(&merged["operationId"]).unwrap(), undone);
    assert_eq!(people_state(&lib, &kan), start);
    assert_eq!(lib.filenames(json!({ "personIds": [dup1] })), ["a2.jpg"]);
    assert_eq!(lib.call("get_person", json!({ "personId": dup2 }))["pinned"], true);

    // คนที่เก็บไว้ถูกรวมเข้าคนอื่นต่อ: ย้อนรายการแรกไม่ได้และไม่มีอะไรเปลี่ยน · ย้อนรายการหลังก่อนแล้วย้อนได้ กลับถึงจุดเริ่ม
    let first = lib.call("merge_persons", json!({ "targetId": kan, "sourceIds": [dup1, dup2], "requestId": new_id() }));
    let second = lib.call("merge_persons", json!({ "targetId": may, "sourceIds": [kan], "requestId": new_id() }));
    let stuck = people_state(&lib, &may);
    let refused = undo(&first["operationId"]).unwrap_err();
    assert_eq!(refused.code, "VERSION_CONFLICT");
    assert_eq!(people_state(&lib, &may), stuck, "ไม่ย้อนครึ่งชุด");
    undo(&second["operationId"]).unwrap();
    undo(&first["operationId"]).unwrap();
    let back = people_state(&lib, &kan);
    let without_may_version = |rows: &[String]| -> Vec<String> {
        rows.iter().filter(|row| !(row.starts_with("persons: ") && row.contains(may.as_str()))).cloned().collect()
    };
    assert_eq!(without_may_version(&back), without_may_version(&start));

    // แก้ต่อหลังรวม: ย้อนแล้วสิ่งที่แก้ทีหลังอยู่ตามที่แก้ ไม่ถูกเขียนทับ — หมายเหตุที่แก้ใหม่ · ชื่ออื่นที่ลบ ·
    // ใบที่เอาชื่อออกแล้วใส่ชื่อคนที่เก็บไว้ใหม่ (คำยืนยันใหม่หลังรวม: อยู่กับคนที่เก็บไว้ ไม่กลับไปหาคนที่แยกออก)
    let third = lib.call("merge_persons", json!({ "targetId": kan, "sourceIds": [dup1], "requestId": new_id() }));
    save(&kan, "คุณกานต์", json!({ "notes": "แก้หลังรวม", "aliases": ["พี่กานต์"] }));
    lib.call("unassign_faces", json!({ "faceIds": [a2] }));
    lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [a2], "personId": kan }));
    let undone = undo(&third["operationId"]).unwrap();
    assert_eq!(undone["restoredPeople"], 1);
    assert_eq!(lib.filenames(json!({ "personIds": [kan] })), ["a1.jpg", "a2.jpg"]);
    let after = lib.call("get_person", json!({ "personId": kan }));
    assert_eq!((after["notes"].as_str(), &after["aliases"]), (Some("แก้หลังรวม"), &json!(["พี่กานต์"])));
    assert_eq!(after["nickname"], Value::Null, "ชื่อเล่นที่ได้จากการรวมและไม่ได้แก้ กลับเป็นค่าเดิม");
    let dup = lib.call("get_person", json!({ "personId": dup1 }));
    assert_eq!((dup["confirmedPhotoCount"].as_i64(), dup["nickname"].as_str()), (Some(0), Some("กาน")));
    assert_eq!(arr(&dup["aliases"]).len(), 2, "ชื่ออื่นของคนที่แยกกลับครบ");
    let covers_wrong = "SELECT COUNT(*) FROM persons p WHERE p.cover_face_id IS NOT NULL AND NOT EXISTS(
        SELECT 1 FROM face_assignments a WHERE a.face_id = p.cover_face_id AND a.person_id = p.id AND a.revoked_at IS NULL)";
    assert_eq!(lib.count(covers_wrong), 0, "ภาพตัวแทนไม่ชี้ใบหน้าที่ไม่ใช่ของคนนั้น");
    let both = "SELECT COUNT(*) FROM face_rejections r JOIN face_assignments a
                ON a.face_id = r.face_id AND a.person_id = r.person_id AND a.revoked_at IS NULL";
    assert_eq!(lib.count(both), 0, "ไม่มีใบหน้าที่ทั้งยืนยันและแจ้งว่าไม่ใช่ของคนเดียวกัน");

    // ย้ายใบหน้าไปคนใหม่ → รวมคนใหม่กลับ → ย้อนการรวม → ย้อนการย้าย: กลับถึงก่อนย้าย คนใหม่ไม่ค้าง
    let before_split = people_state(&lib, &kan);
    let split = lib.call(
        "split_faces",
        json!({ "requestId": new_id(), "personId": kan, "faceIds": [a1], "destination": { "kind": "newPerson", "name": "คนใหม่" } }),
    );
    let fourth = lib.call(
        "merge_persons",
        json!({ "targetId": kan, "sourceIds": [split["destination"]["id"]], "requestId": new_id() }),
    );
    undo(&fourth["operationId"]).unwrap();
    assert_eq!(undo(&split["operationId"]).unwrap()["removedPerson"], true);
    assert_eq!(people_state(&lib, &kan), before_split);

    // การรวมที่ทำก่อนรุ่นนี้ไม่มีข้อมูลสำหรับย้อน: บอกตรง ๆ ไม่ใช่ข้อผิดพลาดภายใน
    sql(&format!(
        "INSERT INTO operations(id, kind, summary, created_at)
         VALUES ('old-merge', 'merge_persons', '{{\"target\":\"{kan}\",\"sources\":[\"gone\"]}}', '2026-11-20T00:00:00Z')"
    ));
    let old = undo(&json!("old-merge")).unwrap_err();
    assert_eq!(old.code, "INVALID_INPUT");
    assert!(old.message.contains("ย้อนไม่ได้"), "{}", old.message);
}

#[test]
fn s19_edit_history_lists_what_changed_and_says_what_can_be_undone() {
    let lib = Lib::with_ai();
    party(&lib);
    lib.install_model();
    let sql = |q: &str| {
        let conn = rusqlite::Connection::open(lib.tmp.path().join("data/library.sqlite")).unwrap();
        conn.execute(q, []).unwrap();
    };
    let face = |name: &str| faces_of(&lib, name)[0]["id"].as_str().unwrap().to_string();
    let named = |file: &str, name: &str| {
        lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [face(file)], "newPersonName": name }))
            ["createdPerson"]["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let history = |args: Value| lib.call("list_operations", args);
    let kinds = |page: &Value| -> Vec<String> {
        arr(&page["items"]).iter().map(|e| e["kind"].as_str().unwrap().to_string()).collect()
    };
    let undo = |op: &Value| lib.try_call("undo_operation", json!({ "operationId": op }));
    let merge = |target: &str, source: &str| {
        lib.call("merge_persons", json!({ "targetId": target, "sourceIds": [source], "requestId": new_id() }))
    };
    assert_eq!(history(json!({}))["items"], json!([]), "คลังใหม่ยังไม่มีการแก้ข้อมูล");

    let kan = named("a1.jpg", "คุณกานต์");
    lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [face("a2.jpg")], "personId": kan }));
    let may = named("b1.jpg", "คุณเมย์");
    lib.call("reject_suggestions", json!({ "faceIds": [face("b2.jpg")], "personId": may }));
    let split = lib.call(
        "split_faces",
        json!({ "requestId": new_id(), "personId": kan, "faceIds": [face("a2.jpg")], "destination": { "kind": "newPerson", "name": "คนใหม่" } }),
    );
    let fresh = split["destination"]["id"].as_str().unwrap().to_string();
    let merged = merge(&kan, &may);

    // ใหม่ไปเก่า · แต่ละชนิดบอกว่าแตะกี่ใบหน้า ของใคร ไปหาใคร และย้อนได้ไหม
    let page = history(json!({}));
    assert_eq!(
        kinds(&page),
        ["merge_persons", "split_faces", "reject_suggestions", "assign_faces", "assign_faces", "assign_faces"]
    );
    assert_eq!(page["nextBefore"], Value::Null);
    let items = arr(&page["items"]);
    let who = |id: &str, name: Value, exists: bool| json!({ "id": id, "name": name, "exists": exists });
    assert_eq!(items[0]["id"], merged["operationId"]);
    assert_eq!(
        (&items[0]["person"], &items[0]["others"], &items[0]["undo"]),
        (&who(&kan, json!("คุณกานต์"), true), &json!([who(&may, json!("คุณเมย์"), false)]), &json!("available")),
        "คนที่ถูกรวมไม่อยู่แล้ว แต่รายการจดชื่อไว้"
    );
    assert_eq!(
        (&items[1]["count"], &items[1]["person"], &items[1]["others"], &items[1]["createdPerson"], &items[1]["undo"]),
        (
            &json!(1),
            &who(&kan, json!("คุณกานต์"), true),
            &json!([who(&fresh, json!("คนใหม่"), true)]),
            &json!(true),
            &json!("available")
        )
    );
    assert_eq!(
        (&items[2]["count"], &items[2]["person"], &items[2]["undo"]),
        (&json!(1), &who(&may, json!("คุณเมย์"), false), &json!("none")),
        "คนที่ถูกแจ้งถูกรวมไปแล้ว: รายการยังบอกชื่อที่จดไว้ตอนแจ้ง"
    );
    assert_eq!(items[3]["person"], who(&may, json!("คุณเมย์"), false), "การยืนยันก็จดชื่อไว้");
    assert_eq!(
        (&items[3]["person"]["id"], &items[3]["undo"], &items[3]["undoBlocked"]),
        (&json!(may), &json!("unavailable"), &json!("gone")),
        "ยืนยันเป็นคนที่ถูกรวมไปแล้ว: ย้อนไม่ได้จนกว่าคนนั้นจะถูกแยกกลับ"
    );
    assert_eq!(
        (&items[4]["undo"], &items[4]["undoBlocked"], &items[5]["undo"]),
        (&json!("unavailable"), &json!("edited"), &json!("available")),
        "ใบที่ถูกย้ายต่อไปแล้วย้อนการยืนยันไม่ได้ · ใบที่ยังอยู่ตามที่ยืนยันย้อนได้"
    );
    assert_eq!((&items[0]["undoBlocked"], &items[1]["undoBlocked"]), (&Value::Null, &Value::Null));

    // แบ่งหน้า: มีรายการใหม่เข้ามาระหว่างสองหน้า หน้าถัดไปยังต่อจากที่เดิม ไม่ซ้ำ ไม่ข้าม
    let first = history(json!({ "limit": 2 }));
    assert_eq!(
        (kinds(&first), &first["nextBefore"]),
        (vec!["merge_persons".into(), "split_faces".into()], &items[1]["id"])
    );
    lib.call("unassign_faces", json!({ "faceIds": [face("a1.jpg")] }));
    let second = history(json!({ "limit": 2, "before": first["nextBefore"] }));
    assert_eq!((&second["items"][0]["id"], &second["items"][1]["id"]), (&items[2]["id"], &items[3]["id"]));
    assert_eq!(history(json!({ "limit": 2, "before": second["nextBefore"] }))["nextBefore"], Value::Null);
    assert_eq!(kinds(&history(json!({ "limit": 1 }))), ["unassign_faces"]);

    // เฉพาะที่ย้อนได้ → ย้อนการรวมจากรายการ → รายการนั้นเป็น "ย้อนแล้ว" และมีรายการเลิกทำที่บอกว่าเลิกทำอะไร
    assert_eq!(kinds(&history(json!({ "undoableOnly": true }))), ["unassign_faces", "merge_persons", "split_faces"]);
    undo(&merged["operationId"]).unwrap();
    let page = history(json!({}));
    let items = arr(&page["items"]);
    assert_eq!(
        (items[0]["kind"].as_str(), items[0]["original"]["kind"].as_str()),
        (Some("undo_operation"), Some("merge_persons"))
    );
    assert_eq!(items[0]["original"]["others"], json!([who(&may, json!("คุณเมย์"), true)]), "คนที่แยกกลับมาเปิดได้อีก");
    let merge_row = items.iter().find(|e| e["id"] == merged["operationId"]).unwrap();
    assert_eq!(merge_row["undo"], "undone");
    // คนที่แยกกลับมาแล้ว: การยืนยันใบหน้าเป็นคนนั้นกลับมาย้อนได้
    let undoable = ["unassign_faces", "split_faces", "assign_faces"];
    assert_eq!(kinds(&history(json!({ "undoableOnly": true }))), undoable);

    // การรวมก่อนรุ่นที่ย้อนได้: อยู่ในรายการ บอกว่าย้อนไม่ได้ และไม่อยู่ใน "เฉพาะที่ย้อนได้" (รหัสที่ไม่ใช่ UUID เรียงอยู่บนสุด)
    sql(&format!(
        "INSERT INTO operations(id, kind, summary, created_at)
         VALUES ('old-merge', 'merge_persons', '{{\"target\":\"{kan}\",\"sources\":[\"gone\"]}}', '2026-11-20T00:00:00Z')"
    ));
    let old = &history(json!({ "limit": 1 }))["items"][0];
    assert_eq!(
        (&old["id"], &old["undo"], &old["others"]),
        (&json!("old-merge"), &json!("unavailable"), &json!([who("gone", Value::Null, false)]))
    );
    assert_eq!(old["undoBlocked"], "old");
    // รายการของรุ่นก่อนที่ไม่ได้จดชื่อ ของคนที่ไม่อยู่แล้ว: ไม่รู้ชื่อ ไม่ใช่ข้อผิดพลาด
    sql("INSERT INTO operations(id, kind, summary, created_at)
         VALUES ('old-reject', 'reject_suggestions', '{\"faceIds\":[\"f\"],\"personId\":\"gone\"}', '2026-11-20T00:00:00Z')");
    let nameless = &history(json!({ "limit": 1 }))["items"][0];
    assert_eq!((&nameless["id"], &nameless["person"]), (&json!("old-reject"), &who("gone", Value::Null, false)));
    sql("DELETE FROM operations WHERE id = 'old-reject'");
    assert_eq!(kinds(&history(json!({ "undoableOnly": true }))), undoable);
    sql("DELETE FROM operations WHERE id = 'old-merge'");

    // รวมสองครั้งเข้าคนเดียวกัน: ต้องย้อนจากครั้งหลังก่อน — ย้อนครั้งแรกก่อนถูกปฏิเสธ ไม่มีอะไรเปลี่ยน
    let earlier = merge(&kan, &may);
    let later = merge(&kan, &fresh);
    // ปลายทางของการย้ายใบหน้า (คนใหม่) ถูกรวมไปแล้ว: รายการนั้นบอกว่าย้อนไม่ได้ จนกว่าคนนั้นจะถูกแยกกลับมา
    let split_undo = || {
        let page = history(json!({}));
        arr(&page["items"]).iter().find(|e| e["id"] == split["operationId"]).unwrap()["undo"].clone()
    };
    assert_eq!(split_undo(), "unavailable");
    let gone = history(json!({}));
    let split_row = arr(&gone["items"]).iter().find(|e| e["id"] == split["operationId"]).unwrap();
    assert_eq!(split_row["others"], json!([who(&fresh, json!("คนใหม่"), false)]), "ปลายทางถูกรวมไปแล้ว รายการยังบอกชื่อ");
    assert_eq!(kinds(&history(json!({ "undoableOnly": true }))), ["merge_persons", "merge_persons", "unassign_faces"]);
    let state = people_state(&lib, "-");
    let refused = undo(&earlier["operationId"]).unwrap_err();
    assert_eq!(refused.code, "VERSION_CONFLICT");
    assert!(refused.message.contains("ย้อนการรวมครั้งหลังก่อน"), "{}", refused.message);
    assert_eq!(people_state(&lib, "-"), state);
    undo(&later["operationId"]).unwrap();
    undo(&earlier["operationId"]).unwrap();
    assert_eq!(lib.count("SELECT COUNT(*) FROM persons"), 3);
    assert_eq!(split_undo(), "available");
    assert_eq!(kinds(&history(json!({ "undoableOnly": true }))), undoable);

    // ย้ายใบหน้าที่ได้มาจากการรวมออกไป แล้วย้อนการรวม: คำยืนยันเดิมของใบนั้นกลับไปเป็นของคนที่แยกออก —
    // ย้อนการย้ายต่อไม่ได้ (จะคืนใบหน้าให้ผิดคน) และไม่มีอะไรเปลี่ยน
    let merged = merge(&kan, &may);
    let moved = lib.call(
        "split_faces",
        json!({ "requestId": new_id(), "personId": kan, "faceIds": [face("b1.jpg")], "destination": { "kind": "unnamed" } }),
    );
    undo(&merged["operationId"]).unwrap();
    let state = people_state(&lib, "-");
    let refused = undo(&moved["operationId"]).unwrap_err();
    assert_eq!(refused.code, "VERSION_CONFLICT");
    assert_eq!(people_state(&lib, "-"), state);
}

#[test]
fn s17_face_edits_can_be_undone_as_a_whole_and_never_over_later_edits() {
    let lib = Lib::with_ai();
    party(&lib);
    lib.install_model();
    let face = |name: &str| faces_of(&lib, name)[0]["id"].as_str().unwrap().to_string();
    let owner = |name: &str| faces_of(&lib, name)[0]["person"]["id"].as_str().map(str::to_string);
    let assign = |file: &str, person: &str| {
        lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [face(file)], "personId": person }))
    };
    let named = |file: &str, name: &str| {
        lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [face(file)], "newPersonName": name }))
    };
    let created = |result: &Value| result["createdPerson"]["id"].as_str().unwrap().to_string();
    let undo = |op: &Value| lib.try_call("undo_operation", json!({ "operationId": op["operationId"] }));
    let row = |op: &Value| {
        let page = lib.call("list_operations", json!({}));
        arr(&page["items"]).iter().find(|e| e["id"] == op["operationId"]).expect("รายการอยู่ในประวัติ").clone()
    };
    let state_of = |op: &Value| (row(op)["undo"].clone(), row(op)["undoBlocked"].clone());
    let merge = |target: &str, source: &str| {
        lib.call("merge_persons", json!({ "targetId": target, "sourceIds": [source], "requestId": new_id() }))
    };
    let refused = |op: &Value, why: &str| {
        let state = people_state(&lib, "-");
        let error = undo(op).unwrap_err();
        assert_eq!(error.code, "VERSION_CONFLICT", "{}", error.message);
        assert!(error.message.contains(why), "{}", error.message);
        assert_eq!(people_state(&lib, "-"), state, "ถูกปฏิเสธแล้วต้องไม่มีอะไรเปลี่ยน");
    };

    // ตั้งชื่อเป็นคนใหม่ แล้วเลิกทำ: ใบหน้ากลับไปไม่มีชื่อ และคนที่เพิ่งสร้าง (ยังไม่ได้ใช้ทำอย่างอื่น) ไม่ค้างในรายชื่อ
    let first = named("a1.jpg", "คุณกานต์");
    assert_eq!(first["undoable"], true);
    assert_eq!(state_of(&first), (json!("available"), Value::Null));
    // เปิดหน้าคนใหม่ และแจ้งว่ารูปอื่นไม่ใช่เขา ไม่นับว่าใช้คนนั้นทำอย่างอื่น: นำออกได้ และไม่ทิ้งแถวที่อ้างถึงเขา
    let fresh = first["createdPerson"]["id"].clone();
    lib.call("record_person_view", json!({ "personId": fresh }));
    lib.call("reject_suggestions", json!({ "faceIds": [face("a2.jpg")], "personId": fresh }));
    let undone = undo(&first).unwrap();
    assert_eq!(
        lib.count("SELECT (SELECT COUNT(*) FROM face_rejections) + (SELECT COUNT(*) FROM recent_person_views)"),
        0
    );
    assert_eq!((&undone["restored"], &undone["removedPerson"]), (&json!(1), &json!(true)));
    assert_eq!((owner("a1.jpg"), lib.count("SELECT COUNT(*) FROM persons")), (None, 0));
    assert_eq!(state_of(&first).0, "undone");
    assert_eq!(
        row(&first)["person"],
        json!({ "id": fresh, "name": "คุณกานต์", "exists": false }),
        "คนใหม่ถูกนำออกแล้ว รายการยังบอกว่าเคยตั้งชื่อว่าอะไร"
    );
    assert_eq!(undo(&first).unwrap(), undone, "กดซ้ำได้ผลเดิม");
    assert_eq!(lib.count("SELECT COUNT(*) FROM operations WHERE kind = 'undo_operation'"), 1);

    let kan = created(&named("a1.jpg", "คุณกานต์"));
    let may = created(&named("b1.jpg", "คุณเมย์"));

    // เปลี่ยนคน แล้วเลิกทำ: กลับเป็นคนเดิมด้วยคำยืนยันแถวเดิม (ไม่ใช่การยืนยันใหม่)
    let original = assign("b2.jpg", &may);
    let changed = assign("b2.jpg", &kan);
    assert_eq!(owner("b2.jpg"), Some(kan.clone()));
    assert_eq!(
        state_of(&original),
        (json!("unavailable"), json!("edited")),
        "รายการก่อนหน้าของใบเดียวกันย้อนไม่ได้ขณะมีการแก้ทับ"
    );
    undo(&changed).unwrap();
    assert_eq!(owner("b2.jpg"), Some(may.clone()));
    let active_op = |file: &str| {
        let conn = rusqlite::Connection::open(lib.tmp.path().join("data/library.sqlite")).unwrap();
        conn.query_row(
            "SELECT operation_id FROM face_assignments WHERE face_id = ?1 AND revoked_at IS NULL",
            [face(file)],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
    };
    assert_eq!(json!(active_op("b2.jpg")), original["operationId"]);
    assert_eq!(state_of(&original).0, "available", "ย้อนการแก้ทับแล้ว รายการก่อนหน้ากลับมาย้อนได้");
    // ผู้ใช้ไม่ได้ทำงานกับคนที่สร้างไว้ก่อน: ย้อนการยืนยันครั้งนี้ไม่นำคนนั้นออก
    let undone = undo(&original).unwrap();
    assert_eq!((&undone["removedPerson"], owner("b2.jpg")), (&json!(false), None));

    // ยืนยันหลายใบพร้อมกันโดยมีใบที่เป็นของคนนั้นอยู่แล้ว: ย้อนเฉพาะใบที่รายการนี้เปลี่ยน ใบที่เป็นของเขาอยู่ก่อนยังอยู่
    let batch = lib.call(
        "assign_faces",
        json!({ "requestId": new_id(), "faceIds": [face("a1.jpg"), face("a2.jpg")], "personId": kan }),
    );
    assert_eq!((&row(&batch)["count"], &row(&batch)["changed"]), (&json!(2), &json!(1)));
    assert_eq!(undo(&batch).unwrap()["restored"], 1);
    assert_eq!((owner("a1.jpg"), owner("a2.jpg")), (Some(kan.clone()), None));
    // ยืนยันเป็นคนเดิมซ้ำ: ไม่ได้เปลี่ยนอะไร จึงไม่เสนอให้ย้อน
    let same = assign("a1.jpg", &kan);
    assert_eq!((&same["undoable"], state_of(&same).0), (&json!(false), json!("none")));
    assert_eq!(undo(&same).unwrap_err().code, "INVALID_INPUT");
    assert_eq!(owner("a1.jpg"), Some(kan.clone()));

    // เอาชื่อออก แล้วเลิกทำ: ชื่อเดิมกลับมา (คำยืนยันแถวเดิม) พร้อมภาพตัวแทนที่ผู้ใช้เลือกไว้
    lib.call("set_person_cover", json!({ "personId": kan, "faceId": face("a1.jpg") }));
    let kept = active_op("a1.jpg");
    let cover = || lib.count(&format!("SELECT COUNT(*) FROM persons WHERE id = '{kan}' AND cover_face_id IS NOT NULL"));
    let removed = lib.call("unassign_faces", json!({ "faceIds": [face("a1.jpg")] }));
    assert_eq!((&removed["undoable"], owner("a1.jpg"), cover()), (&json!(true), None, 0));
    undo(&removed).unwrap();
    assert_eq!((owner("a1.jpg"), active_op("a1.jpg"), cover()), (Some(kan.clone()), kept.clone(), 1));
    // เอาชื่อออกจากใบที่ไม่มีชื่อ: ไม่มีอะไรให้ย้อน
    let nothing = lib.call("unassign_faces", json!({ "faceIds": [face("c1.jpg")] }));
    assert_eq!((&nothing["undoable"], state_of(&nothing).0), (&json!(false), json!("none")));

    // เอาชื่อออก แล้วใส่ชื่อคนอื่น: ย้อนการเอาชื่อออกไม่ได้ (จะเขียนทับสิ่งที่แก้ทีหลัง) จนกว่าจะย้อนการใส่ชื่อครั้งหลัง
    let removed = lib.call("unassign_faces", json!({ "faceIds": [face("a1.jpg")] }));
    let renamed = assign("a1.jpg", &may);
    assert_eq!(state_of(&removed), (json!("unavailable"), json!("edited")));
    refused(&removed, "ถูกแก้ต่อ");
    undo(&renamed).unwrap();
    assert_eq!(state_of(&removed).0, "available");
    // …หรือแจ้งว่า "ไม่ใช่คนเดิม" หลังเอาชื่อออก: คืนชื่อเดิมจะขัดกับคำแจ้งนั้น
    lib.call("reject_suggestions", json!({ "faceIds": [face("a1.jpg")], "personId": kan }));
    refused(&removed, "ถูกแก้ต่อ");
    lib.call("restore_suggestions", json!({ "faceIds": [face("a1.jpg")], "personId": kan }));
    undo(&removed).unwrap();
    assert_eq!((owner("a1.jpg"), active_op("a1.jpg")), (Some(kan.clone()), kept.clone()));

    // "ไม่ใช่ใบหน้า" แล้วเลิกทำ: กรอบกลับมาพร้อมชื่อที่ยืนยันไว้ · กรอบที่ไม่มีชื่อก็กลับมา
    let (a1, c1) = (face("a1.jpg"), face("c1.jpg"));
    let ignored = lib.call("ignore_faces", json!({ "faceIds": [a1, c1] }));
    assert_eq!(
        (&ignored["undoable"], faces_of(&lib, "a1.jpg").len(), faces_of(&lib, "c1.jpg").len()),
        (&json!(true), 0, 0)
    );
    assert_eq!(undo(&ignored).unwrap()["restored"], 2);
    assert_eq!((owner("a1.jpg"), active_op("a1.jpg"), cover()), (Some(kan.clone()), kept.clone(), 1));
    assert_eq!((face("c1.jpg"), owner("c1.jpg")), (c1, None));

    // ยืนยันเป็นคนที่เคยแจ้งว่า "ไม่ใช่" ลบล้างคำแจ้งนั้น (ข้อ 57): เลิกทำแล้วคำแจ้งกลับมา
    let rejections = || lib.count("SELECT COUNT(*) FROM face_rejections");
    lib.call("reject_suggestions", json!({ "faceIds": [face("b2.jpg")], "personId": may }));
    let confirmed = assign("b2.jpg", &may);
    assert_eq!(rejections(), 0);
    undo(&confirmed).unwrap();
    assert_eq!((rejections(), owner("b2.jpg")), (1, None));
    lib.call("restore_suggestions", json!({ "faceIds": [face("b2.jpg")], "personId": may }));

    // ยืนยัน แล้วคนนั้นถูกรวมเข้าคนอื่น: ย้อนการยืนยันไม่ได้จนกว่าจะย้อนการรวม
    let confirmed = assign("b2.jpg", &may);
    let merged = merge(&kan, &may);
    assert_eq!(state_of(&confirmed), (json!("unavailable"), json!("gone")));
    refused(&confirmed, "ย้อนการรวมก่อน");
    undo(&merged).unwrap();
    assert_eq!(state_of(&confirmed).0, "available");
    undo(&confirmed).unwrap();
    assert_eq!(owner("b2.jpg"), None);

    // เปลี่ยนคนจาก ก เป็น ข แล้ว ก ถูกรวมเข้า ค: เลิกทำแล้วใบหน้ากลับไปหาคนที่ถือคำยืนยันเดิมตอนนี้ (ค) · ย้อนการรวมทีหลัง ก ได้ใบนั้นคืน
    let noi = created(&named("c1.jpg", "คุณน้อย"));
    let moved = assign("a2.jpg", &may); // a2 ยังไม่มีชื่อ: ให้เป็นของเมย์ก่อน แล้วเปลี่ยนเป็นกานต์
    let changed = assign("a2.jpg", &kan);
    let merged = merge(&noi, &may);
    undo(&changed).unwrap();
    assert_eq!(owner("a2.jpg"), Some(noi.clone()));
    undo(&merged).unwrap();
    assert_eq!((owner("a2.jpg"), json!(active_op("a2.jpg"))), (Some(may.clone()), moved["operationId"].clone()));

    // แจ้งว่าใบนี้ไม่ใช่กานต์ → ยืนยันเป็นกานต์ (ลบล้างคำแจ้ง) → เจ้าของเดิมถูกรวมเข้ากานต์ → เลิกทำการยืนยัน:
    // คำยืนยันเดิมที่คืนมาเป็นของกานต์แล้ว จึงไม่ใส่คำแจ้ง "ไม่ใช่กานต์" คืน (ใบเดียวไม่เป็นทั้งสองอย่างของคนเดียวกัน)
    lib.call("reject_suggestions", json!({ "faceIds": [face("a2.jpg")], "personId": kan }));
    let confirmed = assign("a2.jpg", &kan);
    let merged = merge(&kan, &may);
    undo(&confirmed).unwrap();
    assert_eq!((owner("a2.jpg"), rejections()), (Some(kan.clone()), 0));
    undo(&merged).unwrap();
    assert_eq!((owner("a2.jpg"), json!(active_op("a2.jpg"))), (Some(may.clone()), moved["operationId"].clone()));

    // ย้ายใบหน้าออก แล้วใส่ชื่อทับ: ย้อนการย้ายไม่ได้ · ย้อนการใส่ชื่อก่อน แล้วย้อนการย้ายได้
    let split = lib.call(
        "split_faces",
        json!({ "requestId": new_id(), "personId": may, "faceIds": [face("a2.jpg")], "destination": { "kind": "unnamed" } }),
    );
    assert_eq!(state_of(&split).0, "available");
    let renamed = assign("a2.jpg", &kan);
    assert_eq!(state_of(&split), (json!("unavailable"), json!("edited")), "รายการของการย้ายบอกล่วงหน้าว่าใบหน้าถูกแก้ต่อ");
    refused(&split, "ถูกแก้ต่อ");
    undo(&renamed).unwrap();
    assert_eq!(state_of(&split).0, "available");
    undo(&split).unwrap();
    assert_eq!((owner("a2.jpg"), json!(active_op("a2.jpg"))), (Some(may.clone()), moved["operationId"].clone()));

    // รายการที่บันทึกก่อนรุ่นนี้ (ไม่มีข้อมูลย้อน): บอกว่าย้อนไม่ได้ และปฏิเสธตรง ๆ · วาดกรอบเองยังย้อนจากที่นี่ไม่ได้
    let conn = rusqlite::Connection::open(lib.tmp.path().join("data/library.sqlite")).unwrap();
    conn.execute(
        "INSERT INTO operations(id, kind, summary, created_at) VALUES ('old-assign', 'assign_faces', ?1, '2026-11-20T00:00:00Z')",
        [json!({ "faceIds": [face("a1.jpg")], "personId": kan }).to_string()],
    )
    .unwrap();
    let old = json!({ "operationId": "old-assign" });
    assert_eq!(state_of(&old), (json!("unavailable"), json!("old")));
    assert_eq!(undo(&old).unwrap_err().code, "INVALID_INPUT");
    let manual = lib.label("empty.jpg", 0.1, ("id", &kan));
    assert_eq!((&manual["undoable"], state_of(&manual).0), (&json!(false), json!("none")));
    assert_eq!(undo(&manual).unwrap_err().code, "INVALID_INPUT");
    let page = lib.call("list_operations", json!({ "undoableOnly": true }));
    for entry in arr(&page["items"]) {
        assert_eq!(entry["undo"], "available", "ตัวกรองคืนเฉพาะที่ย้อนได้: {entry}");
    }
}

#[test]
fn edit_first_scan_later_finds_faces_on_the_edited_photo() {
    // แต่งก่อน สแกนทีหลัง (หลวงพี่เลือก 21 พ.ย. 2569): เพิ่มโฟลเดอร์แบบไม่วิเคราะห์ใบหน้า → แต่งรูปมืดให้สว่าง → สแกน
    // ตัววิเคราะห์เห็นภาพที่แต่งแล้ว (แสงสี ไม่ตัด) · รูปที่ไม่ได้แต่งหาจากไฟล์ตามเดิม · ไฟล์ต้นฉบับไม่ถูกแตะ
    let lib = Lib::with_ai();
    publish_fake_model(lib.tmp.path(), false);
    assert_eq!(lib.install_model()["state"], "completed");
    let root = lib.photos().join("2026-11-22 แต่งก่อน");
    write_jpeg(&root.join("dark.jpg"), 6); // สีแดง 6: ตัววิเคราะห์จำลองยังไม่เห็นใบหน้า
    write_jpeg(&root.join("plain.jpg"), 6);
    let preview = lib.preview(&root);
    lib.call(
        "commit_import",
        json!({ "previewId": preview["previewId"], "requestId": puri_core::util::new_id(), "mode": "single_event",
                "drafts": drafts_of(&preview, "single_event", |_| true), "analyzeFaces": false, "watch": false }),
    );
    lib.run_jobs();
    let before = tree_state(&root);
    let pending = "SELECT COUNT(*) FROM photo_revisions WHERE face_status = 'not_analyzed'";
    assert_eq!(lib.count(pending), 2, "เลือกแต่งก่อน: ยังไม่วิเคราะห์ใบหน้า แม้โมเดลพร้อม");

    // แต่งรูปมืดให้สว่าง (+ ตัดภาพด้วย — การหาใบหน้าไม่ใช้การตัด จึงไม่พลาดใบหน้านอกกรอบ)
    let dark = lib.photo_id("dark.jpg");
    let mut adjust = json!({});
    adjust["exposure"] = json!(3.0);
    lib.call(
        "save_photo_edit",
        json!({ "photoId": dark, "settings": { "adjust": adjust, "crop": { "x": 0.5, "y": 0.5, "w": 0.5, "h": 0.5 } } }),
    );
    let event = lib.query(json!({}))["items"][0]["eventId"].as_str().unwrap().to_string();
    lib.call("analyze_faces", json!({ "eventId": event }));
    lib.run_jobs();

    let faces = faces_of(&lib, "dark.jpg");
    assert_eq!(faces.len(), 1, "รูปที่แต่งสว่างแล้วหาใบหน้าเจอ: {faces:?}");
    let b = &faces[0]["sourceBbox"];
    assert_eq!((b["x"].as_f64(), b["y"].as_f64()), (Some(0.3), Some(0.2)), "พิกัดของภาพเดิม (ไม่ใช่ของกรอบที่ตัด)");
    assert!(faces_of(&lib, "plain.jpg").is_empty(), "รูปที่ไม่ได้แต่งหาจากไฟล์เดิม (มืด) จึงไม่เจอ");
    assert_eq!(lib.count(pending), 0, "สแกนครบทั้งงาน");
    assert_eq!(tree_state(&root), before, "ไฟล์ต้นฉบับไม่ถูกแตะ");
}

/// S17 แยกใบหน้าที่ผิด (DECISIONS ข้อ 57): ย้ายเฉพาะใบที่เลือก AI ไม่จัดกลับคืน ย้อนได้ทั้งชุด และไม่ย้อนทับสิ่งที่แก้ต่อแล้ว
#[test]
fn s17_split_moves_only_chosen_faces_and_undo_restores_them() {
    let lib = Lib::with_ai();
    party(&lib);
    lib.install_model();
    let face = |name: &str| faces_of(&lib, name)[0]["id"].as_str().unwrap().to_string();
    let created = |r: Value| r["createdPerson"]["id"].as_str().unwrap().to_string();
    let kan = created(lib.call(
        "assign_faces",
        json!({ "requestId": new_id(), "faceIds": [face("a1.jpg")], "newPersonName": "คุณกานต์" }),
    ));
    lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [face("a2.jpg")], "personId": kan }));
    let may =
        created(lib.call(
            "assign_faces",
            json!({ "requestId": new_id(), "faceIds": [face("b1.jpg")], "newPersonName": "คุณเมย์" }),
        ));
    let counts = |id: &str| {
        let p = lib.call("get_person", json!({ "personId": id }));
        (p["confirmedPhotoCount"].as_i64().unwrap(), p["aiPhotoCount"].as_i64().unwrap())
    };
    let rejections = || lib.count("SELECT COUNT(*) FROM face_rejections");
    assert_eq!(counts(&kan), (2, 1), "a1 a2 ยืนยันแล้ว · a3 AI จัดให้");
    let a2_file = lib.photos().join("2026-11-18 งานเลี้ยง/a2.jpg");
    let original = std::fs::read(&a2_file).unwrap();
    // ภาพตัวแทนที่ผู้ใช้เลือกเองเป็นใบที่จะถูกย้าย: ย้ายแล้วกลับไปใช้ค่าอัตโนมัติ ย้อนแล้วได้ใบเดิมคืน
    lib.call("set_person_cover", json!({ "personId": kan, "faceId": face("a2.jpg") }));
    let cover_is_a2 = || {
        let sql = format!("SELECT COUNT(*) FROM persons WHERE id = '{kan}' AND cover_face_id = '{}'", face("a2.jpg"));
        lib.count(&sql) == 1
    };
    assert!(cover_is_a2());

    // ดูก่อน: ใบหน้าของคุณกานต์ในรูปที่เลือก ทั้งที่ยืนยันแล้วและที่ AI จัดให้ · b1 ไม่มีคุณกานต์
    let photos = json!([lib.photo_id("a2.jpg"), lib.photo_id("a3.jpg"), lib.photo_id("b1.jpg")]);
    let preview = lib.call("preview_split_faces", json!({ "personId": kan, "photoIds": photos }));
    let listed: Vec<(&str, bool)> = arr(&preview["faces"])
        .iter()
        .map(|f| (f["filename"].as_str().unwrap(), f["confirmed"].as_bool().unwrap()))
        .collect();
    assert_eq!(listed, [("a2.jpg", true), ("a3.jpg", false)]);
    assert_eq!(preview["missingPhotoCount"], 1);
    let picked: Vec<Value> = arr(&preview["faces"]).iter().map(|f| f["faceId"].clone()).collect();

    // ไป "ยังไม่ทราบชื่อ": ทั้งสองใบออกจากคุณกานต์และ AI ไม่จัดกลับคืน · a1 ที่ไม่ได้เลือกอยู่ที่เดิม · ไฟล์ต้นฉบับไม่ถูกแตะ
    let args =
        json!({ "requestId": new_id(), "personId": kan, "faceIds": picked, "destination": { "kind": "unnamed" } });
    let moved = lib.call("split_faces", args.clone());
    assert_eq!(
        (moved["moved"].as_i64(), moved["photoCount"].as_i64(), moved["destination"].is_null()),
        (Some(2), Some(2), true)
    );
    assert_eq!(lib.call("split_faces", args), moved, "ส่งคำขอเดิมซ้ำได้ผลเดิม");
    assert_eq!(counts(&kan), (1, 0));
    assert_eq!(lib.filenames(json!({ "personIds": [kan], "includeSuggested": true })), ["a1.jpg"]);
    assert_eq!(rejections(), 2);
    assert!(!cover_is_a2());
    assert_eq!(std::fs::read(&a2_file).unwrap(), original, "ไม่แตะไฟล์ต้นฉบับ");

    // ย้อน: กลับเป็นเหมือนก่อนย้าย · ย้อนซ้ำได้ผลเดิมและไม่เปลี่ยนอะไรอีก
    let op = moved["operationId"].clone();
    let undone = lib.call("undo_operation", json!({ "operationId": op }));
    assert_eq!((undone["restored"].as_i64(), undone["removedPerson"].as_bool()), (Some(2), Some(false)));
    assert_eq!((counts(&kan), rejections()), ((2, 1), 0));
    assert!(cover_is_a2());
    assert_eq!(lib.call("undo_operation", json!({ "operationId": op })), undone);
    assert_eq!((counts(&kan), rejections()), ((2, 1), 0));

    // ไปบุคคลใหม่: ย้อนแล้วคนที่เพิ่งสร้างถูกนำออกด้วย
    let a2 = face("a2.jpg");
    let to_new = lib.call(
        "split_faces",
        json!({ "requestId": new_id(), "personId": kan, "faceIds": [a2], "destination": { "kind": "newPerson", "name": "คุณกานต์ (น้อง)" } }),
    );
    assert_eq!(to_new["createdPerson"], true);
    let little = to_new["destination"]["id"].as_str().unwrap().to_string();
    assert_eq!((counts(&little).0, counts(&kan).0), (1, 1));
    assert!(!cover_is_a2());
    let undone = lib.call("undo_operation", json!({ "operationId": to_new["operationId"] }));
    assert_eq!(undone["removedPerson"], true);
    assert_eq!(lib.count(&format!("SELECT COUNT(*) FROM persons WHERE id = '{little}'")), 0);
    assert_eq!(counts(&kan), (2, 1));
    assert!(cover_is_a2(), "ย้ายไปคนอื่นแล้วย้อน ได้ภาพตัวแทนเดิมคืนเหมือนกัน");

    // ย้ายออกแล้วแก้คืนเองโดยไม่ใช้ "เลิกทำ": "ใช่คนนี้" ลบล้าง "ไม่ใช่คนนี้" — รูปไม่ค้างในรายการที่แจ้งว่าไม่ใช่ของคุณกานต์
    let rejected_photos = |id: &str| lib.call("get_person", json!({ "personId": id }))["rejectedPhotoCount"].as_i64();
    //   ทางที่ ๑ ใส่ชื่อคืนในตัวดูภาพ
    lib.call(
        "split_faces",
        json!({ "requestId": new_id(), "personId": kan, "faceIds": [a2], "destination": { "kind": "unnamed" } }),
    );
    assert_eq!((rejections(), rejected_photos(&kan)), (1, Some(1)));
    lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [a2], "personId": kan }));
    assert_eq!((counts(&kan), rejections(), rejected_photos(&kan)), ((2, 1), 0, Some(0)));
    //   ทางที่ ๒ ย้ายไปคนใหม่ แล้วรวมคนใหม่นั้นกลับเข้าคุณกานต์
    let again = lib.call(
        "split_faces",
        json!({ "requestId": new_id(), "personId": kan, "faceIds": [a2], "destination": { "kind": "newPerson", "name": "คุณกานต์ (ซ้ำ)" } }),
    );
    lib.call(
        "merge_persons",
        json!({ "targetId": kan, "sourceIds": [again["destination"]["id"]], "requestId": new_id() }),
    );
    assert_eq!((counts(&kan), rejections(), rejected_photos(&kan)), ((2, 1), 0, Some(0)));

    // ปลายทางเคยถูกแจ้งว่าไม่ใช่ใบนี้ และถูกตั้งใบนี้เป็นภาพตัวแทนหลังย้าย: ย้อนแล้วคำแจ้งเดิมกลับมา ภาพตัวแทนของปลายทางไม่ชี้ใบที่ไม่ใช่ของเขา
    lib.call("reject_suggestions", json!({ "faceIds": [a2], "personId": may }));
    let to_may = lib.call(
        "split_faces",
        json!({ "requestId": new_id(), "personId": kan, "faceIds": [a2], "destination": { "kind": "person", "personId": may } }),
    );
    // ใบที่ยืนยันเป็นคนอื่นแล้วไม่ค้างในรายการ "ที่แจ้งว่าไม่ใช่" ของคุณกานต์ (ไม่มีอะไรให้คืน) แต่คำแจ้งยังอยู่
    let rejected_for = |id: &str| lib.count(&format!("SELECT COUNT(*) FROM face_rejections WHERE person_id = '{id}'"));
    assert_eq!((rejected_for(&kan), rejected_for(&may), rejected_photos(&kan)), (1, 0, Some(0)));
    assert_eq!(lib.query(json!({ "rejectedPersonId": kan }))["total"], 0, "รายการรูปตรงกับตัวเลขบนแท็บ");
    lib.call("set_person_cover", json!({ "personId": may, "faceId": a2 }));
    lib.call("undo_operation", json!({ "operationId": to_may["operationId"] }));
    assert_eq!((counts(&kan), rejected_for(&kan), rejected_for(&may)), ((2, 1), 0, 1));
    assert_eq!((rejected_photos(&may), rejected_photos(&kan)), (Some(0), Some(0)));
    assert_eq!(lib.count(&format!("SELECT COUNT(*) FROM persons WHERE id = '{may}' AND cover_face_id IS NULL")), 1);
    lib.call("restore_suggestions", json!({ "faceIds": [a2], "personId": may }));

    // ไปคนในรายชื่อ แล้วใบนั้นถูกแก้ต่อ: ย้อนไม่ได้ บอกใบที่ขัดกัน และไม่มีอะไรเปลี่ยน
    let to_may = lib.call(
        "split_faces",
        json!({ "requestId": new_id(), "personId": kan, "faceIds": [a2], "destination": { "kind": "person", "personId": may } }),
    );
    assert_eq!(lib.filenames(json!({ "personIds": [may], "sort": "filename" })), ["a2.jpg", "b1.jpg"]);
    lib.call("unassign_faces", json!({ "faceIds": [a2] }));
    let active = || lib.count("SELECT COUNT(*) FROM face_assignments WHERE revoked_at IS NULL");
    let before = (active(), rejections());
    let refused = lib.try_call("undo_operation", json!({ "operationId": to_may["operationId"] })).unwrap_err();
    assert_eq!((refused.code, refused.affected_ids), ("VERSION_CONFLICT", Some(vec![a2.clone()])));
    assert_eq!((active(), rejections()), before, "ไม่ย้อนครึ่งชุด");

    // ปลายทางเป็นคนเดิม หรือใบหน้าเป็นของคนอื่นไปแล้ว: ไม่ย้าย
    let same = lib.try_call(
        "split_faces",
        json!({ "requestId": new_id(), "personId": kan, "faceIds": [face("a1.jpg")], "destination": { "kind": "person", "personId": kan } }),
    );
    assert_eq!(same.unwrap_err().code, "INVALID_INPUT");
    let owned = lib.try_call(
        "split_faces",
        json!({ "requestId": new_id(), "personId": kan, "faceIds": [face("b1.jpg")], "destination": { "kind": "unnamed" } }),
    );
    assert_eq!(owned.unwrap_err().code, "VERSION_CONFLICT");

    // รูปที่ปลายทางมีใบหน้าอื่นอยู่แล้ว: บอกไว้ให้ตรวจก่อนย้าย (ไม่ห้าม)
    let a1_photo = lib.photo_id("a1.jpg");
    lib.label("a1.jpg", 0.65, ("id", &may));
    let warn =
        lib.call("preview_split_faces", json!({ "personId": kan, "photoIds": [a1_photo], "destinationId": may }));
    assert_eq!(warn["destinationPresentPhotoIds"], json!([a1_photo]));
    assert_eq!(arr(&warn["faces"]).len(), 1, "ใบหน้าของคุณเมย์ในรูปเดียวกันไม่อยู่ในรายการที่จะย้าย");
}
