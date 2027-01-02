//! แต่งหน้า (DECISIONS ข้อ 98): เครื่องมือที่ใช้จุดบนใบหน้า — ยังไม่มีตัวหาจุด = ภาพเท่าเดิมและบอกว่าต้องดาวน์โหลด · มีแล้ว ตัวดูภาพ
//! ตัวอย่างสด ช่องขยาย และสำเนาที่ส่งออกเห็นผลเหมือนกัน ต้นฉบับไม่ถูกแตะ · ตั้งแยกทีละคนได้ (ตัวหาจุดจำลอง: หน้าตรงคลุมผิวที่วาดไว้)

mod common;

use common::*;
use image::{Rgb, RgbImage};
use serde_json::{json, Value};

const SIDE: u32 = 480;
/// กรอบของผิวที่วาด (พิกเซล)
const FACE: [f64; 4] = [140.0, 90.0, 200.0, 280.0];
/// กรอบใบหน้าที่เก็บไว้ (สัดส่วน)
const BOX: [f64; 4] = [140.0 / 480.0, 90.0 / 480.0, 200.0 / 480.0, 280.0 / 480.0];
const TEETH: [u8; 3] = [214, 188, 128];
const SPOT: [u8; 3] = [140, 70, 62];
/// จุดบนแก้มซ้าย
const MOLE: [f64; 2] = [0.2, 0.62];

fn at(u: f64, v: f64) -> [f64; 2] {
    [FACE[0] + FACE[2] * u, FACE[1] + FACE[3] * v]
}

/// หน้าตรงสีผิวเดียว: จุดสีแดงคล้ำบนแก้มซ้าย ฟันเหลือง ฉากหลังสีน้ำเงินหม่น
fn portrait() -> RgbImage {
    let (mole, mouth) = (at(MOLE[0], MOLE[1]), at(0.5, 0.78));
    RgbImage::from_fn(SIDE, SIDE, |x, y| {
        let (px, py) = (f64::from(x), f64::from(y));
        let oval = |c: [f64; 2], rx: f64, ry: f64| ((px - c[0]) / rx).powi(2) + ((py - c[1]) / ry).powi(2) <= 1.0;
        Rgb(if oval(mole, 4.0, 4.0) {
            SPOT
        } else if oval(mouth, FACE[2] * 0.15, FACE[3] * 0.033) {
            TEETH
        } else if oval(mouth, FACE[2] * 0.2, FACE[3] * 0.075) {
            [176, 84, 88]
        } else if oval(at(0.5, 0.5), FACE[2] / 2.0, FACE[3] / 2.0) {
            FACE_SKIN
        } else {
            [70, 90, 120]
        })
    })
}

fn event(lib: &Lib) -> std::path::PathBuf {
    let root = lib.photos().join("2027-01-02 แต่งหน้า");
    std::fs::create_dir_all(&root).unwrap();
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 98).encode_image(&portrait()).unwrap();
    std::fs::write(root.join("face.jpg"), &bytes).unwrap();
    lib.import(&root, "single_event", |_| true);
    root
}

fn look(extra: Value) -> Value {
    let mut r = json!({ "faces": [BOX], "smooth": 0, "wrinkles": 0, "slim": 0, "thin": 0 });
    r.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    json!({ "retouch": r })
}

fn view(lib: &Lib, id: &str) -> RgbImage {
    let a = puri_core::api::asset(&lib.app, &format!("photo/{id}")).unwrap();
    image::load_from_memory(&a.bytes).unwrap().to_rgb8()
}

/// ค่าที่จุด (สัดส่วนในกรอบใบหน้า) ของภาพขนาดใดก็ได้
fn pixel(img: &RgbImage, u: f64, v: f64) -> [i32; 3] {
    let [x, y] = at(u, v);
    let k = f64::from(img.width()) / f64::from(SIDE);
    img.get_pixel((x * k) as u32, (y * k) as u32).0.map(i32::from)
}

/// ความเหลืองของฟัน · ความต่างของจุดบนแก้มกับผิว
fn yellow(img: &RgbImage) -> i32 {
    let p = pixel(img, 0.5, 0.78);
    (p[0] + p[1]) / 2 - p[2]
}
fn mole(img: &RgbImage) -> i32 {
    let p = pixel(img, MOLE[0], MOLE[1]);
    FACE_SKIN.iter().zip(p).map(|(s, p)| (i32::from(*s) - p).abs()).max().unwrap()
}

#[test]
fn face_tools_wait_for_the_model_then_show_everywhere_the_same() {
    let lib = Lib::with_subject(true);
    let root = event(&lib);
    let before = tree_state(&root);
    let id = lib.photo_id("face.jpg");
    let edit = look(json!({ "spots": 90, "teeth": 90 }));
    let plan = |lib: &Lib, dest: &std::path::Path| {
        lib.call(
            "preview_export",
            json!({ "selection": { "kind": "explicit", "photoIds": [id] }, "destination": dest }),
        )
    };
    let dest = lib.tmp.path().join("ส่งออกแต่งหน้า");
    std::fs::create_dir_all(&dest).unwrap();

    // ยังไม่ติดตั้ง: บันทึกได้ ฟันเท่าเดิม · การส่งออกบอกว่าขาดเฉพาะตัวหาจุดบนใบหน้า
    lib.call("save_photo_edit", json!({ "photoId": id, "settings": edit }));
    let plain = view(&lib, &id);
    assert!(yellow(&plain) > 55, "ยังไม่มีตัวหาจุด: ฟันเท่าเดิม {}", yellow(&plain));
    let e = lib.try_call("prepare_faces", json!({ "photoId": id, "faces": [BOX] })).unwrap_err();
    assert_eq!((e.code, e.next_action), ("MODEL_NOT_READY", Some("install_subject_model")));
    let needs = plan(&lib, &dest)["needsModels"].clone();
    assert_eq!(
        (&needs["eyes"], &needs["subject"], &needs["photoCount"]),
        (&json!(true), &json!(false), &json!(1)),
        "{needs}"
    );

    let job = lib.call("install_subject_model", json!({ "eyes": true }));
    lib.run_jobs();
    assert_eq!(lib.call("get_job", json!({ "jobId": job["id"] }))["state"], "completed");
    assert_eq!(lib.call("get_subject_status", json!({}))["eyes"]["state"], "ready");
    assert_eq!(lib.call("prepare_faces", json!({ "photoId": id, "faces": [BOX] }))["found"], json!([true]));

    let check = |img: &RgbImage, what: &str| {
        assert!(yellow(img) < 42, "{what}: ฟันขาวขึ้น {}", yellow(img));
        assert!(mole(img) < 14, "{what}: จุดบนแก้มหายไป {}", mole(img));
        let bg = img.get_pixel(img.width() / 20, img.height() / 2);
        assert!(bg.0.iter().zip([70, 90, 120]).all(|(a, b)| a.abs_diff(b) <= 4), "{what}: ฉากหลังเท่าเดิม {bg:?}");
    };
    check(&view(&lib, &id), "ตัวดูภาพ");
    let rgba = puri_core::api::render_preview(
        &lib.app,
        json!({ "photoId": id, "source": "original", "settings": edit, "width": SIDE, "height": SIDE,
                "view": { "x": 0.0, "y": 0.0, "w": 1.0, "h": 1.0 }, "whole": true }),
    )
    .unwrap();
    check(
        &image::DynamicImage::ImageRgba8(image::RgbaImage::from_raw(SIDE, SIDE, rgba).unwrap()).to_rgb8(),
        "ตัวอย่างสด",
    );
    let ask = json!({ "photoId": id, "source": "original", "settings": edit, "x": 0.5, "y": 0.5, "width": 2048, "height": 2048 });
    check(&loupe_of(&lib, ask).unwrap().0, "ช่องขยาย 100%");

    let ready = plan(&lib, &dest);
    assert_eq!(ready["needsModels"], Value::Null, "มีครบแล้ว {ready}");
    lib.call("start_export", json!({ "planId": ready["planId"], "requestId": new_id() }));
    lib.run_jobs();
    check(&image::load_from_memory(&std::fs::read(dest.join("face.jpg")).unwrap()).unwrap().to_rgb8(), "ส่งออก");
    assert_eq!(tree_state(&root), before, "แต่งหน้าไม่แตะไฟล์ต้นฉบับ");

    // ตั้งของคนนี้แยกไว้: ไม่แต่ง = ภาพเท่าเดิม แม้ค่าของทุกคนยังอยู่
    let none = json!({ "smooth": 0, "wrinkles": 0, "slim": 0, "thin": 0 });
    lib.call(
        "save_photo_edit",
        json!({ "photoId": id, "settings": look(json!({ "spots": 90, "teeth": 90, "own": [none] })) }),
    );
    let own = view(&lib, &id);
    assert!(yellow(&own) > 55 && mole(&own) > 55, "คนนี้ไม่แต่ง");
}

#[test]
fn whitening_and_brushes_follow_the_mouth_that_grew() {
    // ใต้ฟันที่วาดไว้พอดี: เป็นริมฝีปาก จนกว่าปากจะใหญ่ขึ้นแล้วฟันลงมาถึง
    let below = 0.78 + 0.039;
    let green = |img: &RgbImage| pixel(img, 0.5, below)[1];
    let yellow = |img: &RgbImage| {
        let p = pixel(img, 0.5, below);
        (p[0] + p[1]) / 2 - p[2]
    };
    let lib = Lib::with_subject(true);
    event(&lib);
    let id = lib.photo_id("face.jpg");
    let edit = look(json!({ "mouthSize": 100, "teeth": 90 }));
    let [x, y] = at(0.5, below).map(|v| v / f64::from(SIDE));
    let brush = |lib: &Lib| {
        let out = lib
            .call("brush_points", json!({ "photoId": id, "source": "original", "settings": edit, "points": [[x, y]] }));
        out["points"][0][1].as_f64().unwrap()
    };

    // ยังไม่มีตัวหาจุด: ทั้งภาพและเส้นแปรงยังไม่ขยับ
    lib.call("save_photo_edit", json!({ "photoId": id, "settings": edit }));
    assert!(green(&view(&lib, &id)) < 120, "ยังเป็นริมฝีปาก {}", green(&view(&lib, &id)));
    assert_eq!(brush(&lib), y);

    lib.call("install_subject_model", json!({ "eyes": true }));
    lib.run_jobs();
    lib.call("prepare_faces", json!({ "photoId": id, "faces": [BOX] }));
    assert!(brush(&lib) < y - 0.003, "เส้นแปรงอยู่บนฟันที่ลงมาถึงตรงนั้น");

    let rgba = puri_core::api::render_preview(
        &lib.app,
        json!({ "photoId": id, "source": "original", "settings": edit, "width": SIDE, "height": SIDE,
                "view": { "x": 0.0, "y": 0.0, "w": 1.0, "h": 1.0 }, "whole": true }),
    )
    .unwrap();
    let live = image::DynamicImage::ImageRgba8(image::RgbaImage::from_raw(SIDE, SIDE, rgba).unwrap()).to_rgb8();
    let dest = lib.tmp.path().join("ส่งออกปาก");
    std::fs::create_dir_all(&dest).unwrap();
    let plan = lib
        .call("preview_export", json!({ "selection": { "kind": "explicit", "photoIds": [id] }, "destination": dest }));
    lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    let saved = image::load_from_memory(&std::fs::read(dest.join("face.jpg")).unwrap()).unwrap().to_rgb8();
    for (what, img) in [("ตัวอย่างสด", live), ("ตัวดูภาพ", view(&lib, &id)), ("ส่งออก", saved)]
    {
        assert!(green(&img) > 170, "{what}: ฟันลงมาถึงตรงนี้ {}", green(&img));
        assert!(yellow(&img) < 50, "{what}: และขาวขึ้นด้วย {}", yellow(&img));
    }
}

#[test]
fn a_photo_exported_by_the_job_finds_the_points_by_itself() {
    // ตั้งค่าก่อนมีตัวหาจุด แล้วติดตั้งและส่งออกทันทีโดยไม่ได้เปิดรูปดูก่อน
    let lib = Lib::with_subject(true);
    event(&lib);
    let id = lib.photo_id("face.jpg");
    lib.call("save_photo_edit", json!({ "photoId": id, "settings": look(json!({ "teeth": 90 })) }));
    lib.call("install_subject_model", json!({ "eyes": true }));
    lib.run_jobs();
    let dest = lib.tmp.path().join("ส่งออกทันที");
    std::fs::create_dir_all(&dest).unwrap();
    let plan = lib
        .call("preview_export", json!({ "selection": { "kind": "explicit", "photoIds": [id] }, "destination": dest }));
    lib.call("start_export", json!({ "planId": plan["planId"], "requestId": new_id() }));
    lib.run_jobs();
    let out = image::load_from_memory(&std::fs::read(dest.join("face.jpg")).unwrap()).unwrap().to_rgb8();
    assert!(yellow(&out) < 42, "ฟันขาวขึ้นในไฟล์ที่ส่งออก {}", yellow(&out));
}

#[test]
fn the_assistant_beautifies_faces_and_keeps_other_edits() {
    let lib = Lib::with_subject(true);
    event(&lib);
    let id = lib.photo_id("face.jpg");
    let (tools, _turn) = puri_core::assistant::test_tools(&lib.app).unwrap();
    let text = |out: &puri_core::assistant::mcp::ToolOutput| {
        out.content.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n")
    };
    let ask = json!({ "photo_ids": [id], "values": { "teeth": 80, "under_eye": 40 } });

    // ยังไม่มีกรอบใบหน้า: ไม่มีอะไรให้แต่ง
    lib.call("install_subject_model", json!({ "eyes": true }));
    lib.run_jobs();
    let out = tools.call("beautify_faces", ask.clone());
    assert!(!text(&out).contains("Saved") || out.is_error, "{}", text(&out));
    assert_eq!(lib.call("get_photo_details", json!({ "photoId": id }))["edit"], Value::Null);

    lib.call(
        "create_manual_face",
        json!({ "requestId": new_id(), "photoId": id, "bbox": { "x": BOX[0], "y": BOX[1], "w": BOX[2], "h": BOX[3] }, "newPersonName": "พระเอ" }),
    );
    lib.call("save_photo_edit", json!({ "photoId": id, "settings": { "adjust": { "exposure": 0.1 } } }));
    assert!(tools.call("beautify_faces", json!({ "photo_ids": [id], "values": { "nose": 10 } })).is_error);
    assert!(tools.call("beautify_faces", json!({ "photo_ids": [id], "values": { "smile": -10 } })).is_error);
    let out = tools.call("beautify_faces", ask);
    assert!(!out.is_error, "{}", text(&out));
    let out =
        tools.call("beautify_faces", json!({ "photo_ids": [id], "values": { "smooth": 30, "chin_length": -20 } }));
    assert!(!out.is_error, "{}", text(&out));
    let paint = |color: &str| json!({ "photo_ids": [id], "values": { "lips": 50, "lip_color": color } });
    assert!(tools.call("beautify_faces", paint("red")).is_error);
    assert!(!tools.call("beautify_faces", paint("#c2455a")).is_error);
    let s = lib.call("get_photo_details", json!({ "photoId": id }))["edit"]["settings"].clone();
    assert_eq!(
        (&s["retouch"]["teeth"], &s["retouch"]["underEye"], &s["retouch"]["smooth"]),
        (&json!(80.0), &json!(40.0), &json!(30.0)),
        "{s}"
    );
    assert_eq!(s["retouch"]["chinLength"], -20.0);
    assert_eq!((&s["retouch"]["lips"], &s["retouch"]["lipColor"]), (&json!(50.0), &json!(0xC2455A)));
    assert_eq!(s["adjust"]["exposure"], 0.1, "ค่าอื่นเท่าเดิม");
    assert_eq!(s["retouch"]["faces"].as_array().unwrap().len(), 1);
    assert!(yellow(&view(&lib, &id)) < 45);
}
