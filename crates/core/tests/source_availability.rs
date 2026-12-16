//! โฟลเดอร์ของกิจกรรมถูกลบ / เปิดไม่ได้ (DECISIONS ข้อ 68): `sync_source_availability` นำกิจกรรมที่โฟลเดอร์ถูกลบออกจากคลังเอง
//! นำกลับเองเมื่อโฟลเดอร์กลับมา และคิวตรวจสอบใบหน้าไม่แสดงใบหน้าของกิจกรรมที่โฟลเดอร์เปิดไม่ได้

mod common;

use common::*;
use serde_json::{json, Value};
use std::path::PathBuf;

fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap_or_else(|| panic!("not an array: {v}"))
}

struct Fixture {
    lib: Lib,
    /// โฟลเดอร์แม่ของทั้งสองงาน
    #[cfg_attr(not(unix), allow(dead_code))]
    root: PathBuf,
    /// งาน ก: A ×3 (a1 ตั้งชื่อเป็นคุณกานต์แล้ว), B ×1 · ติดป้าย "อบรม"
    first: String,
    first_folder: PathBuf,
    /// งาน ข: A ×1, C ×1
    second: String,
    kan: String,
}

fn fixture() -> Fixture {
    let lib = Lib::with_ai();
    let root = lib.photos().join("งานรวม");
    for (folder, name, seed) in [
        ("2026-11-01 งาน ก", "a1.jpg", 40),
        ("2026-11-01 งาน ก", "a2.jpg", 40),
        ("2026-11-01 งาน ก", "a3.jpg", 40),
        ("2026-11-01 งาน ก", "b1.jpg", 80),
        ("2026-11-02 งาน ข", "a4.jpg", 40),
        ("2026-11-02 งาน ข", "c1.jpg", 120),
    ] {
        write_jpeg(&root.join(folder).join(name), seed);
    }
    lib.import(&root, "child_events", |_| true);
    lib.install_model();
    let events = lib.call("list_events", json!({}));
    let id = |part: &str| {
        arr(&events).iter().find(|e| e["title"].as_str().unwrap().contains(part)).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let (first, second) = (id("งาน ก"), id("งาน ข"));
    let face =
        arr(&lib.call("get_photo_details", json!({ "photoId": lib.photo_id("a1.jpg") }))["faces"])[0]["id"].clone();
    let named =
        lib.call("assign_faces", json!({ "requestId": new_id(), "faceIds": [face], "newPersonName": "คุณกานต์" }));
    let kan = named["createdPerson"]["id"].as_str().unwrap().to_string();
    let tag = lib.call("create_event_tag", json!({ "name": "อบรม", "color": "blue" }));
    lib.call("set_events_tag", json!({ "eventIds": [first], "tagId": tag["id"], "tagged": true }));
    Fixture { first_folder: root.join("2026-11-01 งาน ก"), lib, root, first, second, kan }
}

impl Fixture {
    fn sync(&self) -> Value {
        self.lib.call("sync_source_availability", json!({}))
    }
    fn titles(list: &Value) -> Vec<String> {
        arr(list).iter().map(|e| e["title"].as_str().unwrap().to_string()).collect()
    }
    fn in_library(&self) -> Vec<String> {
        arr(&self.lib.call("list_events", json!({}))).iter().map(|e| e["id"].as_str().unwrap().to_string()).collect()
    }
    fn removed_list(&self) -> Value {
        self.lib.call("list_events", json!({ "archived": true }))
    }
    fn unnamed(&self) -> (i64, i64, i64) {
        let overview = self.lib.call("get_review_overview", json!({}));
        (
            overview["unnamedFaceCount"].as_i64().unwrap(),
            overview["hiddenEventCount"].as_i64().unwrap(),
            self.lib.call("get_library_summary", json!({}))["unnamedFaceCount"].as_i64().unwrap(),
        )
    }
    /// (รูปที่ยืนยันแล้ว, รูปที่ AI จัดให้) ของคุณกานต์
    fn kan_photos(&self) -> (i64, i64) {
        let person = self.lib.call("get_person", json!({ "personId": self.kan }));
        (person["confirmedPhotoCount"].as_i64().unwrap(), person["aiPhotoCount"].as_i64().unwrap())
    }
    fn revision(&self) -> i64 {
        self.lib.call("get_library_summary", json!({}))["dataRevision"].as_i64().unwrap()
    }
    fn park(&self) -> PathBuf {
        let parked = self.lib.tmp.path().join("ลบแล้ว");
        std::fs::rename(&self.first_folder, &parked).unwrap();
        parked
    }
}

#[test]
fn deleted_folder_is_removed_from_the_library_and_comes_back_with_names_and_tags() {
    let f = fixture();
    let confirmations = f.lib.count("SELECT COUNT(*) FROM face_assignments WHERE revoked_at IS NULL");
    assert_eq!(f.unnamed(), (5, 0, 5));
    assert_eq!(f.kan_photos(), (1, 3), "a1 ยืนยันแล้ว · a2 a3 a4 AI จัดให้");

    // ทุกโฟลเดอร์อยู่ครบ: ไม่มีอะไรเปลี่ยน และไม่มีการเขียน (ตัวนับข้อมูลไม่ขยับ)
    let revision = f.revision();
    let idle = f.sync();
    assert_eq!(
        (arr(&idle["removed"]).len(), arr(&idle["restored"]).len(), idle["unavailableCount"].as_i64()),
        (0, 0, Some(0))
    );
    assert_eq!(f.revision(), revision, "รอบที่ไม่มีอะไรเปลี่ยนไม่เขียนคลัง");

    // ลบโฟลเดอร์ของงาน ก (โฟลเดอร์แม่ยังอยู่ บนดิสก์เครื่อง) → นำออกจากคลังเอง พร้อมเหตุผล
    let parked = f.park();
    let synced = f.sync();
    assert_eq!(arr(&synced["removed"]).len(), 1, "{synced}");
    assert_eq!(synced["removed"][0]["eventId"], f.first.as_str());
    assert!(synced["removed"][0]["title"].as_str().unwrap().contains("งาน ก"));
    assert_eq!(f.in_library(), std::slice::from_ref(&f.second));
    let removed = f.removed_list();
    assert_eq!(
        (removed[0]["id"].as_str(), removed[0]["archivedReason"].as_str(), removed[0]["archivedAt"].is_string()),
        (Some(f.first.as_str()), Some("folder_deleted"), true)
    );
    // รูปของงานที่นำออกไม่อยู่ในคิวตรวจสอบและจำนวนรูปของบุคคล — แต่ไม่มีแถวใดถูกลบ คำยืนยันอยู่ครบ
    // (ใบหน้าเดียวที่ยืนยันว่าเป็นคุณกานต์อยู่ในงานที่นำออก จึงไม่เหลือตัวอย่างให้ AI เทียบกับ a4 — กติกาเดิมของการนำกิจกรรมออก ข้อ 62)
    assert_eq!(f.unnamed(), (2, 0, 2));
    assert_eq!(f.kan_photos(), (0, 0));
    assert_eq!(f.lib.count("SELECT COUNT(*) FROM face_assignments WHERE revoked_at IS NULL"), confirmations);
    assert_eq!(f.lib.count("SELECT COUNT(*) FROM photos WHERE catalog_state = 'active'"), 6, "ไม่แตะสถานะของรูป");

    // ตรวจซ้ำ: ไม่มีอะไรเปลี่ยนอีก
    let revision = f.revision();
    let again = f.sync();
    assert_eq!((arr(&again["removed"]).len(), arr(&again["restored"]).len()), (0, 0));
    assert_eq!(f.revision(), revision);

    // โฟลเดอร์กลับมาที่เดิม (เช่นกู้จากถังขยะ) → กลับเข้าคลังเอง พร้อมชื่อบุคคลและป้ายเดิม
    std::fs::rename(&parked, &f.first_folder).unwrap();
    let back = f.sync();
    assert_eq!((arr(&back["removed"]).len(), arr(&back["restored"]).len()), (0, 1), "{back}");
    assert_eq!(back["restored"][0]["eventId"], f.first.as_str());
    let events = f.lib.call("list_events", json!({}));
    let first = arr(&events).iter().find(|e| e["id"] == f.first.as_str()).expect("งาน ก กลับเข้าคลัง");
    assert_eq!(
        (first["archivedReason"].is_null(), first["archivedAt"].is_null(), first["sourceAvailable"].as_bool()),
        (true, true, Some(true))
    );
    assert_eq!(first["tags"][0]["name"], "อบรม");
    assert!(arr(&f.removed_list()).is_empty());
    assert_eq!(f.unnamed(), (5, 0, 5));
    assert_eq!(f.kan_photos(), (1, 3));
}

#[test]
fn event_the_user_brings_back_without_its_folder_is_kept_but_stays_out_of_the_review_queue() {
    let f = fixture();
    let parked = f.park();
    assert_eq!(arr(&f.sync()["removed"]).len(), 1);

    // ผู้ใช้นำกลับเองจากรายการ "กิจกรรมที่นำออก" ทั้งที่โฟลเดอร์ยังไม่อยู่ → อยู่ในคลัง และแอปไม่นำออกเองซ้ำ
    f.lib.call("set_event_archived", json!({ "eventId": f.first, "archived": false }));
    assert_eq!(f.lib.count("SELECT keep_missing FROM events WHERE archived_reason IS NULL AND archived_at IS NULL AND catalog_state = 'active' AND keep_missing = 1"), 1);
    // ใบหน้าของงานนี้ไม่เข้าคิวตรวจสอบทันที ไม่ต้องรอรอบตรวจถัดไป (ภาพใบหน้าจะแสดงไม่ได้)
    assert_eq!(f.unnamed(), (2, 1, 2));
    let synced = f.sync();
    assert_eq!((arr(&synced["removed"]).len(), synced["unavailableCount"].as_i64()), (0, Some(1)), "{synced}");
    assert_eq!(f.in_library().len(), 2);
    let events = f.lib.call("list_events", json!({}));
    let first = arr(&events).iter().find(|e| e["id"] == f.first.as_str()).unwrap();
    assert_eq!(
        (first["sourceAvailable"].as_bool(), first["sourceOffline"].as_bool()),
        (Some(false), Some(false)),
        "ไดรฟ์ต่ออยู่ โฟลเดอร์ไม่อยู่"
    );
    // …แต่รูปที่ AI จัดให้บุคคลยังนับครบ (งานอยู่ในคลัง): a2 a3 ของงาน ก + a4 ของงาน ข
    assert_eq!(f.kan_photos(), (1, 3));
    // เปิดคิวของงานนั้นโดยตรงก็ว่าง และบอกว่างานนี้ถูกซ่อน
    let scoped = f.lib.call("get_review_overview", json!({ "eventId": f.first }));
    assert_eq!((scoped["unnamedFaceCount"].as_i64(), scoped["hiddenEventCount"].as_i64()), (Some(0), Some(1)));

    // โฟลเดอร์กลับมา: ใบหน้ากลับเข้าคิว และถ้าถูกลบอีกครั้ง แอปนำออกเองตามปกติ
    std::fs::rename(&parked, &f.first_folder).unwrap();
    let back = f.sync();
    assert_eq!((arr(&back["restored"]).len(), back["unavailableCount"].as_i64()), (0, Some(0)));
    assert_eq!(f.unnamed(), (5, 0, 5));
    assert_eq!(f.lib.count("SELECT COUNT(*) FROM events WHERE keep_missing = 1"), 0);
    f.park();
    assert_eq!(arr(&f.sync()["removed"]).len(), 1);
}

#[test]
fn events_the_user_removed_are_left_alone() {
    let f = fixture();
    // ผู้ใช้นำออกเองทั้งที่โฟลเดอร์ยังอยู่: รอบตรวจไม่นำกลับ
    f.lib.call("set_event_archived", json!({ "eventId": f.first, "archived": true }));
    let synced = f.sync();
    assert_eq!((arr(&synced["removed"]).len(), arr(&synced["restored"]).len()), (0, 0), "{synced}");
    let removed = f.removed_list();
    assert_eq!(Fixture::titles(&removed).len(), 1);
    assert_eq!((removed[0]["archivedReason"].is_null(), removed[0]["archivedAt"].is_string()), (true, true));
    // โฟลเดอร์ของงานที่ผู้ใช้นำออกเองถูกลบทีหลัง: ยังเป็น "ผู้ใช้นำออกเอง" — โฟลเดอร์กลับมาก็ไม่ถูกนำกลับเอง
    let parked = f.park();
    f.sync();
    std::fs::rename(&parked, &f.first_folder).unwrap();
    assert_eq!(arr(&f.sync()["restored"]).len(), 0);
    assert_eq!(f.in_library(), std::slice::from_ref(&f.second));
    // นำกลับเองเมื่อโฟลเดอร์อยู่: ไม่ถูกทำเครื่องหมายเก็บไว้
    f.lib.call("set_event_archived", json!({ "eventId": f.first, "archived": false }));
    assert_eq!(f.lib.count("SELECT COUNT(*) FROM events WHERE keep_missing = 1 OR archived_at IS NOT NULL"), 0);
    assert_eq!(f.unnamed(), (5, 0, 5));
}

/// นำกลับหลายกิจกรรมในคำสั่งเดียว (รายการ "กิจกรรมที่นำออก" → เลือกหลายกิจกรรม → นำกลับ): กติกาต่อกิจกรรมเหมือนนำกลับทีละงาน
#[test]
fn several_removed_events_come_back_in_one_command() {
    let f = fixture();
    // งาน ก: แอปนำออกให้เพราะโฟลเดอร์ถูกลบ · งาน ข: ผู้ใช้นำออกเอง โฟลเดอร์ยังอยู่
    f.park();
    assert_eq!(arr(&f.sync()["removed"]).len(), 1);
    f.lib.call("set_event_archived", json!({ "eventId": f.second, "archived": true }));
    assert!(f.in_library().is_empty());
    let revision = f.lib.count("SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'data_revision'");

    let ids = json!([f.first, "no-such-event", f.second]);
    let back = f.lib.call("set_events_archived", json!({ "eventIds": ids, "archived": false }));
    let events = arr(&back["events"]);
    assert_eq!(
        events.iter().map(|e| e["eventId"].as_str().unwrap()).collect::<Vec<_>>(),
        [f.first.as_str(), f.second.as_str()]
    );
    assert!(events.iter().all(|e| e["archived"] == false && e["photoCount"].as_i64() > Some(0)), "{back}");
    assert_eq!(back["missing"], json!(["no-such-event"]), "รหัสที่ไม่พบไม่หยุดตัวที่เหลือ");
    assert_eq!(f.in_library().len(), 2);
    assert!(arr(&f.removed_list()).is_empty());
    assert_eq!(
        f.lib.count("SELECT COUNT(*) FROM events WHERE archived_reason IS NOT NULL OR archived_at IS NOT NULL"),
        0
    );
    // ตัวนับข้อมูลขยับครั้งเดียวทั้งชุด (หน้าจอโหลดข้อมูลใหม่รอบเดียว)
    assert_eq!(f.lib.count("SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'data_revision'"), revision + 1);
    // งานที่โฟลเดอร์ยังไม่อยู่ถูกเก็บไว้ (แอปไม่นำออกเองซ้ำ) และยังไม่เข้าคิวตรวจสอบใบหน้า · งานที่โฟลเดอร์อยู่กลับมาตามปกติ
    assert_eq!(f.lib.count("SELECT COUNT(*) FROM events WHERE keep_missing = 1"), 1);
    assert_eq!(f.lib.count(&format!("SELECT keep_missing FROM events WHERE id = '{}'", f.first)), 1);
    assert_eq!(f.unnamed(), (2, 1, 2));
    let synced = f.sync();
    assert_eq!((arr(&synced["removed"]).len(), synced["unavailableCount"].as_i64()), (0, Some(1)), "{synced}");
    // สั่งซ้ำได้ผลเดิม ไม่มีอะไรเปลี่ยน
    let again = f.lib.call("set_events_archived", json!({ "eventIds": [f.first, f.second], "archived": false }));
    assert_eq!(arr(&again["events"]).len(), 2);
    assert_eq!(f.lib.count("SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'data_revision'"), revision + 1);

    // นำออกหลายกิจกรรมในคำสั่งเดียวก็ได้ผลเดียวกับทีละงาน: เป็นของที่ผู้ใช้นำออกเอง
    f.lib.call("set_events_archived", json!({ "eventIds": [f.first, f.second], "archived": true }));
    let removed = f.removed_list();
    assert_eq!(arr(&removed).len(), 2);
    assert!(arr(&removed).iter().all(|e| e["archivedReason"].is_null() && e["archivedAt"].is_string()));
}

/// โฟลเดอร์ที่ถามระบบไฟล์ไม่ได้ (ที่นี่: ไม่มีสิทธิ์เข้าโฟลเดอร์แม่ — แบบเดียวกับไดรฟ์ที่ตอบไม่ได้) ไม่ใช่ "ถูกลบ":
/// ไม่มีอะไรถูกนำออก ใบหน้าถูกซ่อนจากคิวไว้ก่อน และกลับมาเองเมื่อเปิดได้
#[cfg(unix)]
#[test]
fn folder_that_cannot_be_checked_is_hidden_not_removed() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture();
    let lock = |mode: u32| std::fs::set_permissions(&f.root, std::fs::Permissions::from_mode(mode)).unwrap();
    lock(0o000);
    if std::fs::read_dir(&f.root).is_ok() {
        // รันด้วยสิทธิ์ที่ข้ามการห้ามได้ (root): จำลองกรณีนี้ไม่ได้
        lock(0o755);
        return;
    }
    let synced = f.sync();
    let events = f.lib.call("list_events", json!({}));
    let unnamed = f.unnamed();
    let kan = f.kan_photos();
    lock(0o755);
    assert_eq!((arr(&synced["removed"]).len(), synced["unavailableCount"].as_i64()), (0, Some(2)), "{synced}");
    assert_eq!(arr(&events).len(), 2, "ทั้งสองงานยังอยู่ในคลัง");
    assert!(arr(&events).iter().all(|e| e["sourceAvailable"] == false && e["sourceOffline"] == true), "{events}");
    assert_eq!(unnamed, (0, 2, 0));
    assert_eq!(kan, (1, 3), "จำนวนรูปของบุคคลไม่เปลี่ยนเมื่อเปิดโฟลเดอร์ไม่ได้");

    let back = f.sync();
    assert_eq!(
        (arr(&back["removed"]).len(), arr(&back["restored"]).len(), back["unavailableCount"].as_i64()),
        (0, 0, Some(0))
    );
    assert_eq!(f.unnamed(), (5, 0, 5));
    assert!(arr(&f.removed_list()).is_empty());
}

/// ตัวจำแนกกับระบบไฟล์จริงของเครื่องที่รันเทสต์ (เทสต์ในตัวโมดูลใช้ระบบไฟล์จำลอง): ไดรฟ์ที่ไม่มีอยู่ต้องไม่ถูกมองว่า "ถูกลบ"
#[test]
fn real_filesystem_tells_a_deleted_folder_from_a_drive_that_is_not_there() {
    use puri_core::availability::{classify, FolderState};
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("2569").join("งานบุญ");
    std::fs::create_dir_all(&folder).unwrap();
    assert_eq!(classify(&folder), FolderState::Available);
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(classify(&folder), FolderState::Deleted, "โฟลเดอร์แม่ยังอยู่บนดิสก์ที่ต่ออยู่");
    assert_eq!(classify(&folder.join("กล้อง A")), FolderState::Deleted, "หายหลายชั้น");

    #[cfg(windows)]
    {
        // ตัวอักษรไดรฟ์ที่ไม่มีอยู่ = ไดรฟ์ภายนอกที่ถอดไปแล้ว
        let free =
            (b'D'..=b'Z').rev().map(|c| format!("{}:\\", c as char)).find(|root| !std::path::Path::new(root).exists());
        if let Some(root) = free {
            let root = std::path::Path::new(&root);
            let gone = root.join("Photos").join("2569").join("งานบุญ");
            assert_eq!(classify(&gone), FolderState::Offline, "{}", gone.display());
            assert_eq!(classify(root), FolderState::Offline, "{}", root.display());
        }
        assert_eq!(classify(std::path::Path::new(r"\\no-such-server-puri\share\งานบุญ")), FolderState::Offline);
    }
    #[cfg(target_os = "macos")]
    assert_eq!(
        classify(std::path::Path::new("/Volumes/NoSuchDrive-puri-test/Photos/2569/งานบุญ")),
        FolderState::Offline
    );
}
