//! ค้นด้วยใบหน้าตัวอย่าง (Blueprint S07 / 11.6 — DECISIONS ข้อ 47)
//! ใช้ตัววิเคราะห์จำลอง: เทสต์นี้พิสูจน์กติกาของข้อมูล (ใช้เฉพาะใบหน้าที่เลือก · เรียงตามความคล้าย · ป้าย · ผลที่หมดอายุ ·
//! ภาพตัวอย่างไม่ถูกบันทึก) ไม่ใช่ความแม่นยำของโมเดลจริง — เกณฑ์ 0.45 / 0.60 ยังไม่ได้ปรับเทียบกับรูปจริง

mod common;

use common::*;
use serde_json::{json, Value};

/// งานเดียว: ก ×3 (seed 40), ข ×2 (seed 80), ค ×1 (seed 120), ก ที่ตัวตรวจไม่มั่นใจ ×1 (seed 47), ไม่มีใบหน้า ×1
fn party(lib: &Lib) -> std::path::PathBuf {
    let root = lib.photos().join("2026-12-10 งานบุญ");
    for (name, seed) in [
        ("a1.jpg", 40),
        ("a2.jpg", 40),
        ("a3.jpg", 40),
        ("a-blur.jpg", 47),
        ("b1.jpg", 80),
        ("b2.jpg", 80),
        ("c1.jpg", 120),
        ("empty.jpg", 0),
    ] {
        write_jpeg(&root.join(name), seed);
    }
    lib.import(&root, "single_event", |_| true);
    root
}

fn ready() -> (Lib, std::path::PathBuf) {
    let lib = Lib::with_ai();
    lib.install_model();
    let root = party(&lib);
    (lib, root)
}

fn face_id(lib: &Lib, filename: &str) -> String {
    let details = lib.call("get_photo_details", json!({ "photoId": lib.photo_id(filename) }));
    details["faces"][0]["id"].as_str().unwrap_or_else(|| panic!("no face in {filename}")).to_string()
}

/// ใบหน้าที่วาดเองในผลของ `Lib::label`
fn drawn_id(result: &Value) -> String {
    let face = result["faces"].as_array().unwrap().iter().find(|f| f["origin"] == "manual").expect("manual face");
    face["id"].as_str().unwrap().to_string()
}

fn db(lib: &Lib) -> rusqlite::Connection {
    rusqlite::Connection::open(lib.tmp.path().join("data/library.sqlite")).unwrap()
}

/// ตั้งเวกเตอร์ของใบหน้าในรูปให้ทำมุมกับ "ก" (แกนที่ 2) ตาม cosine ที่ต้องการ
fn set_cosine_to_a(lib: &Lib, filename: &str, cosine: f32) {
    let mut v = vec![0.0f32; 512];
    v[2] = cosine;
    v[400] = (1.0 - cosine * cosine).sqrt();
    let blob: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
    let changed = db(lib)
        .execute(
            "UPDATE face_embeddings SET vector = ?1 WHERE face_id = ?2",
            rusqlite::params![blob, face_id(lib, filename)],
        )
        .unwrap();
    assert_eq!(changed, 1);
}

fn hits(lib: &Lib, token: &Value, extra: Value) -> Value {
    let mut params = json!({ "faceSearch": token, "sort": "similarity" });
    for (k, v) in extra.as_object().unwrap() {
        params[k] = v.clone();
    }
    lib.query(params)
}

#[test]
fn results_are_kept_per_search_and_an_unknown_or_old_token_matches_nothing() {
    let (lib, _) = ready();
    // token ที่ไม่เคยมี: ต้องไม่กลายเป็น "ไม่กรอง" — เลือกทั้งหมดแล้วส่งออก/ย่อ/วางการแต่งจะลามทั้งคลัง
    assert_eq!(lib.query(json!({ "faceSearch": "no-such-search" }))["total"], 0);
    let frozen = lib.call(
        "create_selection",
        json!({ "personIds": [], "personMode": "all", "eventIds": [], "faceFilter": "any", "sort": "similarity", "limit": 100, "faceSearch": "no-such-search" }),
    );
    assert_eq!(frozen["count"], 0);

    let first = lib.call("run_face_search", json!({ "faceId": face_id(&lib, "a1.jpg") }));
    assert_eq!(hits(&lib, &first["token"], json!({}))["total"], 3);
    // ค้นอีกครั้งด้วยใบหน้าอื่น: แต่ละ token ได้ผลของตัวเอง — การค้นสองครั้งที่ซ้อนกัน (ผู้ใช้เปลี่ยนใบหน้าก่อนครั้งแรกเสร็จ)
    // จึงเสร็จสลับลำดับกันได้โดยหน้าจอไม่ได้ผลว่างหรือผลของอีกใบหน้า
    let second = lib.call("run_face_search", json!({ "faceId": face_id(&lib, "b1.jpg") }));
    assert_eq!(names(&hits(&lib, &second["token"], json!({ "sort": "filename" }))), ["b1.jpg", "b2.jpg"]);
    assert_eq!(names(&hits(&lib, &first["token"], json!({ "sort": "filename" }))), ["a1.jpg", "a2.jpg", "a3.jpg"]);

    // เก็บไว้ 16 ครั้งล่าสุด: ค้นต่ออีก 15 ครั้ง (รวม 17) ผลของครั้งแรกสุดถูกทิ้ง ครั้งที่สองซึ่งยังอยู่ในโควตายังใช้ได้
    let c1 = face_id(&lib, "c1.jpg");
    let mut last = Value::Null;
    for _ in 0..15 {
        last = lib.call("run_face_search", json!({ "faceId": c1 }));
    }
    assert_eq!(hits(&lib, &first["token"], json!({}))["total"], 0);
    assert_eq!(names(&hits(&lib, &second["token"], json!({ "sort": "filename" }))), ["b1.jpg", "b2.jpg"]);
    assert_eq!(names(&hits(&lib, &last["token"], json!({}))), ["c1.jpg"]);

    // เปิดแอปใหม่: ผลค้นไม่ถูกเก็บลงคลัง
    let lib = lib.reopen();
    assert_eq!(hits(&lib, &last["token"], json!({}))["total"], 0);

    // เรียงตามความคล้ายใช้ได้เฉพาะผลค้นด้วยใบหน้า
    assert_eq!(lib.try_call("query_photos", json!({ "sort": "similarity" })).unwrap_err().code, "INVALID_INPUT");
}

/// คำสั่งของแอปรันพร้อมกันได้ (src-tauri ส่งแต่ละคำสั่งไป thread ของตัวเอง): ผู้ใช้กดเปลี่ยนใบหน้าในภาพหมู่รัว ๆ = หลายการค้นซ้อนกัน
/// และเสร็จไม่ตามลำดับที่สั่ง — ทุก token ที่ได้คืนต้องยังได้ผลของตัวเองครบ ไม่ว่าการค้นไหนเขียนผลทีหลัง
#[test]
fn searches_running_at_the_same_time_each_keep_their_own_results() {
    let (lib, _) = ready();
    let faces: Vec<String> = ["a1.jpg", "b1.jpg", "c1.jpg", "a2.jpg", "b2.jpg", "a3.jpg", "c1.jpg", "b1.jpg"]
        .iter()
        .map(|name| face_id(&lib, name))
        .collect();
    let app = &lib.app;
    let found: Vec<Value> = std::thread::scope(|scope| {
        let running: Vec<_> = faces
            .iter()
            .map(|face| {
                scope
                    .spawn(move || puri_core::api::dispatch(app, "run_face_search", json!({ "faceId": face })).unwrap())
            })
            .collect();
        running.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let expected = [3, 2, 1, 3, 2, 3, 1, 2];
    for (search, expected) in found.iter().zip(expected) {
        assert_eq!(search["photos"], expected);
        assert_eq!(hits(&lib, &search["token"], json!({}))["total"], expected, "ผลของการค้นนี้ถูกการค้นอื่นลบ");
    }
}

#[test]
fn a_face_from_the_library_finds_similar_faces_ranked_and_labelled() {
    let (lib, _) = ready();
    // ก ในสามรูป: รูปตัวอย่างเอง (1.0) · ใกล้เคียงมาก (0.7) · ควรตรวจสอบ (0.5) — และรูปที่ต่ำกว่าเกณฑ์ (0.3) ไม่อยู่ในผล
    set_cosine_to_a(&lib, "a2.jpg", 0.5);
    set_cosine_to_a(&lib, "a3.jpg", 0.7);
    set_cosine_to_a(&lib, "c1.jpg", 0.3);
    // ชื่อของใบหน้าที่พบ: ยืนยันแล้วกับที่ AI เสนอ ต้องแยกกัน
    let a3 = face_id(&lib, "a3.jpg");
    lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [a3], "newPersonName": "พระมหาสมชาย" }));

    let search = lib.call("run_face_search", json!({ "faceId": face_id(&lib, "a1.jpg") }));
    assert_eq!(search["source"]["kind"], "catalog_face");
    assert_eq!(search["source"]["filename"], "a1.jpg");
    assert_eq!((search["photos"].as_i64(), search["closePhotos"].as_i64()), (Some(3), Some(2)));
    assert_eq!(search["weakQuery"], false);
    // 6 ใบหน้าที่ตัวตรวจมั่นใจ (a-blur คะแนน 0.55 ไม่นำมาเทียบ เหมือนกติกาเสนอชื่อ) · ทุกรูปวิเคราะห์แล้ว
    assert_eq!(search["coverage"], json!({ "searchedFaces": 6, "pendingPhotos": 0, "incompatibleFaces": 0 }));

    let page = hits(&lib, &search["token"], json!({}));
    assert_eq!(names(&page), ["a1.jpg", "a3.jpg", "a2.jpg"], "คล้ายมากมาก่อน");
    let levels: Vec<&str> =
        page["items"].as_array().unwrap().iter().map(|i| i["faceMatch"]["level"].as_str().unwrap()).collect();
    assert_eq!(levels, ["close", "close", "check"]);
    assert_eq!(page["items"][1]["faceMatch"]["faceId"], json!(a3));
    let person = &page["items"][1]["faceMatch"]["person"];
    assert_eq!(person["displayName"], "พระมหาสมชาย");
    assert!(person["coverAsset"].is_string());
    assert_eq!(person["coverAsset"], lib.call("get_person", json!({ "personId": person["id"] }))["coverAsset"]);
    assert!(page["items"][1]["faceMatch"]["suggested"].is_null());
    assert!(page["items"][2]["faceMatch"]["person"].is_null());
    assert!(page["items"][0].get("faceMatch").is_some() && lib.query(json!({}))["items"][0].get("faceMatch").is_none());

    let people = search["people"].as_array().unwrap();
    let confirmed: Vec<&Value> = people.iter().filter(|p| p["confirmed"] == true).collect();
    assert_eq!(confirmed.len(), 1);
    assert_eq!(
        (confirmed[0]["person"]["displayName"].as_str(), confirmed[0]["photos"].as_i64()),
        (Some("พระมหาสมชาย"), Some(1))
    );
    // ใบหน้าที่ AI เสนอชื่อ (ยังไม่มีใครยืนยัน) รายงานแยก ไม่ปนกับที่ยืนยันแล้ว
    for p in people.iter().filter(|p| p["confirmed"] == false) {
        assert_eq!(p["person"]["displayName"], "พระมหาสมชาย");
    }
    let named: i64 = people.iter().map(|p| p["photos"].as_i64().unwrap()).sum();
    assert_eq!(search["unnamedPhotos"].as_i64().unwrap(), 3 - named);

    // ตัวกรองเดิมใช้ร่วมได้ และ "เลือกผลทั้งหมด" แช่แข็งชุดเดียวกันตามลำดับเดียวกัน
    assert_eq!(hits(&lib, &search["token"], json!({ "text": "a2" }))["total"], 1);
    let frozen = lib.call(
        "create_selection",
        json!({ "personIds": [], "personMode": "all", "eventIds": [], "faceFilter": "any", "sort": "similarity", "limit": 100, "faceSearch": search["token"] }),
    );
    assert_eq!(frozen["count"], 3);
    let picked = lib.call(
        "selection_photos",
        json!({ "selection": { "kind": "snapshot", "selectionToken": frozen["selectionToken"], "excludedPhotoIds": [] } }),
    );
    let order: Vec<&str> =
        picked["items"].as_array().unwrap().iter().map(|i| i["filename"].as_str().unwrap()).collect();
    assert_eq!(order, ["a1.jpg", "a3.jpg", "a2.jpg"]);

    // ใบหน้าที่วิเคราะห์ด้วยตัววิเคราะห์รุ่นอื่นเทียบไม่ได้: ไม่อยู่ในผล และรายงานจำนวนให้ผู้ใช้รู้
    db(&lib).execute("UPDATE face_embeddings SET space = 'older-space' WHERE face_id = ?1", [&a3]).unwrap();
    let again = lib.call("run_face_search", json!({ "faceId": face_id(&lib, "a1.jpg") }));
    assert_eq!(names(&hits(&lib, &again["token"], json!({}))), ["a1.jpg", "a2.jpg"]);
    assert_eq!(again["coverage"]["incompatibleFaces"], 1);
}

#[test]
fn an_outside_sample_uses_only_the_chosen_face_and_is_never_saved() {
    let (lib, root) = ready();
    let outside = lib.tmp.path().join("ที่อื่น");
    let sample = outside.join("ภาพหมู่.jpg");
    write_pair_jpeg(&sample, 80, 40); // ซ้าย = ข · ขวา = ก
    let listing =
        |dir: &str| -> Vec<std::path::PathBuf> { tree_state(&lib.tmp.path().join(dir)).into_keys().collect() };
    let counts = |lib: &Lib| -> Vec<i64> {
        [
            "photos",
            "photo_revisions",
            "faces",
            "face_embeddings",
            "persons",
            "person_reference_samples",
            "events",
            "jobs",
        ]
        .iter()
        .map(|t| lib.count(&format!("SELECT COUNT(*) FROM {t}")))
        .collect()
    };
    let (cache_before, rows_before, outside_before, originals_before) =
        (listing("cache"), counts(&lib), tree_state(&outside), tree_state(&root));

    let query = lib.call("prepare_face_query", json!({ "path": sample }));
    assert_eq!(query["filename"], "ภาพหมู่.jpg");
    assert_eq!((query["width"].as_i64(), query["height"].as_i64()), (Some(160), Some(40)));
    let faces = query["faces"].as_array().unwrap();
    assert_eq!(faces.len(), 2, "ภาพหมู่: ต้องให้ผู้ใช้เลือกใบหน้า");
    assert!(faces[0]["bbox"]["x"].as_f64().unwrap() < faces[1]["bbox"]["x"].as_f64().unwrap());
    // ภาพตัวอย่างสำหรับหน้าจอมาจากหน่วยความจำ
    let preview = puri_core::api::asset(&lib.app, query["previewAsset"].as_str().unwrap()).unwrap();
    assert_eq!(preview.mime, "image/jpeg");
    assert_eq!(image::load_from_memory(&preview.bytes).unwrap().width(), 160);
    assert_eq!(lib.call("get_face_query", json!({ "queryId": query["queryId"] }))["faces"], query["faces"]);

    // ไม่เลือกใบหน้า = ไม่ค้น (ไม่เลือกคนที่ใหญ่ที่สุดให้เอง)
    assert_eq!(
        lib.try_call("run_face_search", json!({ "queryId": query["queryId"] })).unwrap_err().code,
        "INVALID_INPUT"
    );
    assert_eq!(
        lib.try_call("run_face_search", json!({ "queryId": query["queryId"], "faceIndex": 2 })).unwrap_err().code,
        "INVALID_INPUT"
    );
    // ใช้เฉพาะใบหน้าที่เลือก (Acceptance 1)
    let right = lib.call("run_face_search", json!({ "queryId": query["queryId"], "faceIndex": 1 }));
    assert_eq!(right["source"]["kind"], "external_reference");
    assert_eq!(right["source"]["faceIndex"], 1);
    assert_eq!(names(&hits(&lib, &right["token"], json!({ "sort": "filename" }))), ["a1.jpg", "a2.jpg", "a3.jpg"]);
    let left = lib.call("run_face_search", json!({ "queryId": query["queryId"], "faceIndex": 0 }));
    assert_eq!(names(&hits(&lib, &left["token"], json!({ "sort": "filename" }))), ["b1.jpg", "b2.jpg"]);

    // ไม่มีอะไรถูกบันทึก: ไม่มีรูป/ใบหน้า/บุคคล/ตัวอย่างบุคคล/งานใหม่ ไม่มีไฟล์ใหม่ใน cache ไฟล์ตัวอย่างและต้นฉบับไม่ถูกแตะ (Acceptance 2)
    assert_eq!(counts(&lib), rows_before);
    assert_eq!(listing("cache"), cache_before);
    assert_eq!(tree_state(&outside), outside_before);
    assert_eq!(tree_state(&root), originals_before);

    // เลือกภาพตัวอย่างใหม่: ภาพก่อนหน้าไม่อยู่แล้ว
    let single = outside.join("คนเดียว.jpg");
    write_jpeg(&single, 120);
    let next = lib.call("prepare_face_query", json!({ "path": single }));
    assert_eq!(next["faces"].as_array().unwrap().len(), 1);
    assert_eq!(
        lib.try_call("get_face_query", json!({ "queryId": query["queryId"] })).unwrap_err().code,
        "QUERY_EXPIRED"
    );
    assert!(puri_core::api::asset(&lib.app, query["previewAsset"].as_str().unwrap()).is_err());
    let only_c = lib.call("run_face_search", json!({ "queryId": next["queryId"], "faceIndex": 0 }));
    assert_eq!(names(&hits(&lib, &only_c["token"], json!({}))), ["c1.jpg"]);

    // ปิดแล้วเปิดแอป: ภาพตัวอย่างหายไปกับ session
    let lib = lib.reopen();
    for cmd in ["get_face_query", "run_face_search"] {
        let err = lib.try_call(cmd, json!({ "queryId": next["queryId"], "faceIndex": 0 })).unwrap_err();
        assert_eq!(err.code, "QUERY_EXPIRED", "{cmd}");
    }
    assert_eq!(counts(&lib), rows_before);
}

#[test]
fn samples_that_cannot_be_used_say_why() {
    let (lib, _) = ready();
    let outside = lib.tmp.path().join("ที่อื่น");
    let code = |path: &std::path::Path| lib.try_call("prepare_face_query", json!({ "path": path })).unwrap_err().code;

    write_jpeg(&outside.join("วิว.jpg"), 0);
    assert_eq!(code(&outside.join("วิว.jpg")), "NO_FACE");
    std::fs::write(outside.join("เสีย.jpg"), b"not a jpeg").unwrap();
    assert_eq!(code(&outside.join("เสีย.jpg")), "UNSUPPORTED_FORMAT");
    std::fs::write(outside.join("บันทึก.txt"), b"hello").unwrap();
    assert_eq!(code(&outside.join("บันทึก.txt")), "UNSUPPORTED_FORMAT");
    assert_eq!(code(&outside.join("ไม่มีไฟล์นี้.jpg")), "SOURCE_UNAVAILABLE");
    assert_eq!(code(&outside), "UNSUPPORTED_FORMAT", "โฟลเดอร์ไม่ใช่ภาพ");

    // ใบหน้าตัวอย่างที่ตัวตรวจไม่มั่นใจ: ค้นได้ แต่บอกว่าผลอาจคลาดเคลื่อน
    write_jpeg(&outside.join("เบลอ.jpg"), 47);
    let weak = lib.call("prepare_face_query", json!({ "path": outside.join("เบลอ.jpg") }));
    assert_eq!(weak["faces"][0]["weak"], true);
    let search = lib.call("run_face_search", json!({ "queryId": weak["queryId"], "faceIndex": 0 }));
    assert_eq!(search["weakQuery"], true);
    assert_eq!(search["photos"], 3);

    assert_eq!(lib.try_call("run_face_search", json!({})).unwrap_err().code, "INVALID_INPUT");
    assert_eq!(
        lib.try_call("run_face_search", json!({ "faceId": "x", "queryId": weak["queryId"], "faceIndex": 0 }))
            .unwrap_err()
            .code,
        "INVALID_INPUT"
    );
    assert_eq!(lib.try_call("run_face_search", json!({ "faceId": "no-such-face" })).unwrap_err().code, "NOT_FOUND");
}

#[test]
fn a_hand_drawn_face_and_unanalysed_photos_are_handled_openly() {
    let (lib, _) = ready();
    // กรอบที่วาดเองไม่มีเวกเตอร์เก็บไว้: สร้างจากภาพครอปตอนค้น โดยไม่บันทึก
    let drawn = lib.label("a2.jpg", 0.7, ("name", "คุณวาด"));
    let embeddings = lib.count("SELECT COUNT(*) FROM face_embeddings");
    let search = lib.call("run_face_search", json!({ "faceId": drawn_id(&drawn) }));
    assert_eq!(search["source"]["person"]["displayName"], "คุณวาด");
    assert_eq!(names(&hits(&lib, &search["token"], json!({ "sort": "filename" }))), ["a1.jpg", "a2.jpg", "a3.jpg"]);
    assert_eq!(lib.count("SELECT COUNT(*) FROM face_embeddings"), embeddings);
    // กรอบที่ตัววิเคราะห์อ่านหน้าไม่ออก: บอกตรง ๆ ไม่คืนผลมั่ว
    let blank = lib.label("empty.jpg", 0.4, ("name", "ไม่มีหน้า"));
    assert_eq!(lib.try_call("run_face_search", json!({ "faceId": drawn_id(&blank) })).unwrap_err().code, "NO_FACE");

    // รูปที่ยังไม่ได้วิเคราะห์ใบหน้า: ยังค้นไม่ถึง และผลบอกจำนวนไว้
    let later = lib.photos().join("2026-12-11 ยังไม่วิเคราะห์");
    write_jpeg(&later.join("a9.jpg"), 40);
    write_jpeg(&later.join("x.jpg"), 0);
    let preview = lib.preview(&later);
    lib.call(
        "commit_import",
        json!({ "previewId": preview["previewId"], "requestId": new_id(), "mode": "single_event",
                "drafts": drafts_of(&preview, "single_event", |_| true), "analyzeFaces": false, "watch": false }),
    );
    lib.run_jobs();
    let search = lib.call("run_face_search", json!({ "faceId": face_id(&lib, "a1.jpg") }));
    assert_eq!(search["coverage"]["pendingPhotos"], 2);
    assert_eq!(names(&hits(&lib, &search["token"], json!({ "sort": "filename" }))), ["a1.jpg", "a2.jpg", "a3.jpg"]);
}

#[test]
fn without_the_face_analyzer_the_search_explains_itself() {
    // build ที่ไม่มีตัววิเคราะห์ และเครื่องที่ยังไม่ได้ดาวน์โหลด: บอกเหตุและทางไปต่อ ไม่ใช่ผลว่างเฉย ๆ
    for lib in [Lib::new(), Lib::with_ai()] {
        let sample = lib.tmp.path().join("ที่อื่น/หน้า.jpg");
        write_jpeg(&sample, 40);
        let err = lib.try_call("prepare_face_query", json!({ "path": sample })).unwrap_err();
        assert_eq!(err.code, "MODEL_NOT_READY");
        assert_eq!(err.next_action, Some("install_model"));
    }
}
