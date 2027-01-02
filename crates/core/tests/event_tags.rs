//! ป้ายกิจกรรม (DECISIONS ข้อ 67): สร้าง แก้ ลบ ติดให้หลายกิจกรรม และคลัง schema v12 ที่อัปเกรดเป็น v13

mod common;

use common::*;
use serde_json::{json, Value};

fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap_or_else(|| panic!("not an array: {v}"))
}

/// สามกิจกรรม กิจกรรมละหนึ่งรูป — คืน ID เรียงตามชื่อ (ก ข ค)
fn three_events(lib: &Lib) -> Vec<String> {
    let root = lib.photos().join("งานรวม");
    for (i, name) in ["2026-11-01 งาน ก", "2026-11-02 งาน ข", "2026-11-03 งาน ค"].iter().enumerate()
    {
        write_jpeg(&root.join(name).join("a.jpg"), i as u8 + 1);
    }
    lib.import(&root, "child_events", |_| true);
    let events = lib.call("list_events", json!({}));
    ["งาน ก", "งาน ข", "งาน ค"]
        .iter()
        .map(|part| {
            arr(&events).iter().find(|e| e["title"].as_str().unwrap().contains(part)).unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect()
}

fn tag_names(event: &Value) -> Vec<String> {
    arr(&event["tags"]).iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
}

fn event<'a>(events: &'a Value, id: &str) -> &'a Value {
    arr(events).iter().find(|e| e["id"] == id).unwrap_or_else(|| panic!("no event {id}"))
}

fn invalid(lib: &Lib, cmd: &str, args: Value) -> String {
    let err = lib.try_call(cmd, args).expect_err("ต้องถูกปฏิเสธ");
    assert_eq!(err.code, "INVALID_INPUT", "{err}");
    err.message
}

#[test]
fn tags_are_created_edited_and_deleted_and_names_are_unique() {
    let lib = Lib::new();
    assert!(arr(&lib.call("list_event_tags", json!({}))).is_empty());

    let training = lib.call("create_event_tag", json!({ "name": "  อบรม  ", "color": "blue" }));
    assert_eq!(
        (training["name"].as_str(), training["color"].as_str(), training["eventCount"].as_i64()),
        (Some("อบรม"), Some("blue"), Some(0)),
        "ชื่อถูกตัดช่องว่างหัวท้าย"
    );
    let ordain = lib.call("create_event_tag", json!({ "name": "Ordination", "color": "amber" }));

    // ชื่อซ้ำ (ไม่สนตัวพิมพ์/ช่องว่าง) · ชื่อว่าง · ยาวเกิน · สีนอกชุด = ไม่รับ และไม่มีป้ายเพิ่ม
    assert!(
        invalid(&lib, "create_event_tag", json!({ "name": " ordination ", "color": "red" })).contains("มีป้ายชื่อนี้อยู่แล้ว")
    );
    invalid(&lib, "create_event_tag", json!({ "name": "   ", "color": "red" }));
    invalid(&lib, "create_event_tag", json!({ "name": "ก".repeat(41), "color": "red" }));
    assert!(invalid(&lib, "create_event_tag", json!({ "name": "ประชุม", "color": "#ff0000" })).contains("สี"));
    assert_eq!(arr(&lib.call("list_event_tags", json!({}))).len(), 2);

    // แก้ชื่อและสี: ใช้ชื่อเดิมของตัวเองได้ (เปลี่ยนแค่สี) แต่ชนกับป้ายอื่นไม่ได้
    let recolored = lib.call("update_event_tag", json!({ "tagId": training["id"], "name": "อบรม", "color": "green" }));
    assert_eq!(recolored["color"], "green");
    invalid(&lib, "update_event_tag", json!({ "tagId": training["id"], "name": "ORDINATION", "color": "green" }));
    let renamed = lib.call("update_event_tag", json!({ "tagId": ordain["id"], "name": "บวช", "color": "amber" }));
    assert_eq!(renamed["name"], "บวช");
    // เรียงตามชื่อ
    let names: Vec<_> =
        arr(&lib.call("list_event_tags", json!({}))).iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["บวช", "อบรม"]);

    lib.call("delete_event_tag", json!({ "tagId": ordain["id"] }));
    assert_eq!(arr(&lib.call("list_event_tags", json!({}))).len(), 1);
    for (cmd, args) in [
        ("delete_event_tag", json!({ "tagId": ordain["id"] })),
        ("update_event_tag", json!({ "tagId": ordain["id"], "name": "x", "color": "red" })),
        ("set_events_tag", json!({ "eventIds": [], "tagId": ordain["id"], "tagged": true })),
    ] {
        assert_eq!(lib.try_call(cmd, args).expect_err("ป้ายที่ลบแล้ว").code, "NOT_FOUND", "{cmd}");
    }
}

#[test]
fn tagging_events_shows_on_the_events_and_touches_nothing_else() {
    let lib = Lib::new();
    let ids = three_events(&lib);
    let before = lib.call("list_events", json!({}));
    let training = lib.call("create_event_tag", json!({ "name": "อบรม", "color": "blue" }));
    let ordain = lib.call("create_event_tag", json!({ "name": "บวช", "color": "amber" }));

    // ติดป้ายเดียวให้สองกิจกรรม + รหัสซ้ำ + รหัสที่ไม่มี: บอกผลรายกิจกรรม
    let result = lib.call(
        "set_events_tag",
        json!({ "eventIds": [ids[0], ids[1], ids[0], "no-such-event"], "tagId": training["id"], "tagged": true }),
    );
    assert_eq!(result["changed"], json!([ids[0], ids[1]]));
    assert_eq!(result["missing"], json!(["no-such-event"]));
    assert_eq!(result["tag"]["eventCount"], 2);
    // สั่งซ้ำ: ผลเท่าเดิม ไม่มีอะไรเปลี่ยน
    let again =
        lib.call("set_events_tag", json!({ "eventIds": [ids[0], ids[2]], "tagId": training["id"], "tagged": true }));
    assert_eq!((again["changed"].clone(), again["unchanged"].clone()), (json!([ids[2]]), json!([ids[0]])));
    lib.call("set_events_tag", json!({ "eventIds": [ids[0]], "tagId": ordain["id"], "tagged": true }));

    // รายการกิจกรรมและหน้ากิจกรรมมีป้าย เรียงตามชื่อ พร้อมสี
    let events = lib.call("list_events", json!({}));
    assert_eq!(tag_names(event(&events, &ids[0])), ["บวช", "อบรม"]);
    assert_eq!(tag_names(event(&events, &ids[1])), ["อบรม"]);
    assert_eq!(event(&events, &ids[0])["tags"][0]["color"], "amber");
    assert_eq!(tag_names(&lib.call("get_event", json!({ "eventId": ids[0] }))), ["บวช", "อบรม"]);

    // ป้ายไม่ใช่ส่วนของฟอร์มข้อมูลกิจกรรม: record_version เท่าเดิม ฟอร์มที่เปิดค้างไว้ยังบันทึกได้ และไม่แตะอย่างอื่นของกิจกรรม
    for id in &ids {
        let (was, now) = (event(&before, id), event(&events, id));
        for key in ["recordVersion", "title", "eventDate", "photoCount", "coverPhotoId", "folderPath"] {
            assert_eq!(was[key], now[key], "{key}");
        }
    }

    // นำป้ายออกจากกิจกรรมเดียว: ป้ายอื่นของกิจกรรมนั้นและกิจกรรมอื่นไม่ถูกแตะ
    let removed =
        lib.call("set_events_tag", json!({ "eventIds": [ids[0], ids[1]], "tagId": ordain["id"], "tagged": false }));
    assert_eq!((removed["changed"].clone(), removed["unchanged"].clone()), (json!([ids[0]]), json!([ids[1]])));
    let events = lib.call("list_events", json!({}));
    assert_eq!(tag_names(event(&events, &ids[0])), ["อบรม"]);

    // แก้ชื่อ/สีของป้าย: ทุกกิจกรรมที่ติดเห็นค่าใหม่
    lib.call("update_event_tag", json!({ "tagId": training["id"], "name": "อบรม AI", "color": "purple" }));
    let events = lib.call("list_events", json!({}));
    for id in &ids {
        assert_eq!(
            event(&events, id)["tags"][0],
            json!({ "id": training["id"], "name": "อบรม AI", "color": "purple" })
        );
    }

    // ลบป้าย: หายจากทุกกิจกรรม กิจกรรมและรูปอยู่ครบ
    lib.call("delete_event_tag", json!({ "tagId": training["id"] }));
    let events = lib.call("list_events", json!({}));
    assert_eq!(arr(&events).len(), 3);
    assert!(arr(&events).iter().all(|e| arr(&e["tags"]).is_empty()));
    assert_eq!(lib.filenames(json!({})).len(), 3);
    assert_eq!(lib.count("SELECT COUNT(*) FROM event_tag_links"), 0);
}

#[test]
fn a_removed_event_keeps_its_tags_but_is_not_counted() {
    let lib = Lib::new();
    let ids = three_events(&lib);
    let tag = lib.call("create_event_tag", json!({ "name": "อบรม", "color": "blue" }));
    lib.call("set_events_tag", json!({ "eventIds": [ids[0], ids[1]], "tagId": tag["id"], "tagged": true }));

    lib.call("set_event_archived", json!({ "eventId": ids[0], "archived": true }));
    assert_eq!(lib.call("list_event_tags", json!({}))[0]["eventCount"], 1, "กิจกรรมที่นำออกจากคลังไม่ถูกนับ");
    let removed = lib.call("list_events", json!({ "archived": true }));
    assert_eq!(tag_names(event(&removed, &ids[0])), ["อบรม"], "รายการกิจกรรมที่นำออกยังเห็นป้าย");

    lib.call("set_event_archived", json!({ "eventId": ids[0], "archived": false }));
    assert_eq!(lib.call("list_event_tags", json!({}))[0]["eventCount"], 2);
    assert_eq!(tag_names(event(&lib.call("list_events", json!({})), &ids[0])), ["อบรม"], "นำกลับแล้วป้ายอยู่ครบ");
}

#[test]
fn library_at_schema_v12_upgrades_and_can_use_tags() {
    let lib = Lib::new();
    let ids = three_events(&lib);
    lib.call("set_event_archived", json!({ "eventId": ids[2], "archived": true }));
    let names = lib.filenames(json!({}));
    let titles = |lib: &Lib, archived: bool| -> Vec<String> {
        arr(&lib.call("list_events", json!({ "archived": archived })))
            .iter()
            .map(|e| e["title"].as_str().unwrap().to_string())
            .collect()
    };
    let (active, removed) = (titles(&lib, false), titles(&lib, true));
    assert_eq!((active.len(), removed.len()), (2, 1));

    // ทำให้ไฟล์คลังเป็น schema v12: ไม่มีตารางป้ายและคอลัมน์ที่ v13 เพิ่ม
    let lib = lib.reopen_after(|base| {
        let conn = rusqlite::Connection::open(base.join("data/library.sqlite")).unwrap();
        conn.execute_batch(common::BACK_TO_V14).unwrap();
        conn.execute_batch(
            "ALTER TABLE photo_quality DROP COLUMN eyes; ALTER TABLE photo_quality DROP COLUMN eyes_version;
             DROP TABLE event_tag_links; DROP TABLE event_tags;
             ALTER TABLE events DROP COLUMN archived_reason; ALTER TABLE events DROP COLUMN archived_at;
             ALTER TABLE events DROP COLUMN keep_missing;
             PRAGMA user_version = 12;",
        )
        .unwrap();
    });

    assert_eq!(lib.call("get_capabilities", json!({}))["schemaVersion"], 15);
    assert_eq!(lib.filenames(json!({})), names);
    assert_eq!((titles(&lib, false), titles(&lib, true)), (active, removed), "กิจกรรมในคลังและที่นำออกอยู่ตามเดิม");
    assert!(arr(&lib.call("list_events", json!({}))).iter().all(|e| arr(&e["tags"]).is_empty()));
    // กิจกรรมที่นำออกก่อน v13: ไม่มีเหตุผลกำกับ = ผู้ใช้นำออกเอง
    assert_eq!(
        lib.count(
            "SELECT COUNT(*) FROM events WHERE archived_reason IS NOT NULL OR archived_at IS NOT NULL OR keep_missing <> 0"
        ),
        0
    );

    // ก่อนเปลี่ยน schema คลังเดิมถูกสำรองไว้เป็นรุ่น 12
    let kept = lib.call("get_backup_status", json!({}));
    let safety = &kept["automatic"][0];
    assert_eq!(
        (safety["kind"].as_str(), safety["schemaVersion"].as_i64()),
        (Some("before_upgrade"), Some(12)),
        "{kept}"
    );

    // ป้ายใช้ได้กับคลังที่อัปเกรด
    let tag = lib.call("create_event_tag", json!({ "name": "อบรม", "color": "teal" }));
    lib.call("set_events_tag", json!({ "eventIds": [ids[0]], "tagId": tag["id"], "tagged": true }));
    assert_eq!(tag_names(&lib.call("get_event", json!({ "eventId": ids[0] }))), ["อบรม"]);
}
