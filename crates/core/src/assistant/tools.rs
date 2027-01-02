//! เครื่องมือของแอปที่ AI เรียกได้ระหว่างคุย (DECISIONS ข้อ 22)
//!
//! อ่านคลัง (ค้นรูป กิจกรรม บุคคล preset) · ดูรูป (ส่งภาพย่อให้ AI) · แต่งรูป/ใช้ preset/ย้อนการแต่ง (ไม่แตะไฟล์ต้นฉบับ
//! และทุกการแก้ของรอบนี้ย้อนได้ด้วยปุ่มเดียว) · แสดงรูปให้ผู้ใช้เห็นในแชต · **ไม่มี**เครื่องมือลบ ย้าย ย่อไฟล์ หรือส่งออก

use super::look::{self, Look};
use super::mcp::{ToolHost, ToolOutput, ToolSpec};
use super::{reference_image, Event, Reference, Turn};
use crate::catalog::{self, DateFilter, SearchParams};
use crate::edit::{self, EditSettings};
use crate::{people, util, App};
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};

const MAX_LIST: i64 = 100;
/// แถบแต่งหน้าที่ผู้ช่วยตั้งได้ ([`crate::retouch::Look`]): ชื่อ · ชื่อในค่าที่แต่ง · ค่าต่ำสุด
const FACE_SLIDERS: [(&str, &str, i32); 22] = [
    ("smooth", "smooth", 0),
    ("spots", "spots", 0),
    ("even", "even", 0),
    ("shine", "shine", 0),
    ("bright", "bright", 0),
    ("wrinkles", "wrinkles", 0),
    ("under_eye", "underEye", 0),
    ("eyes", "eyes", 0),
    ("teeth", "teeth", 0),
    ("slim", "slim", 0),
    ("thin", "thin", 0),
    ("eye_size", "eyeSize", 0),
    ("nose_slim", "noseSlim", 0),
    ("chin_length", "chinLength", -100),
    ("mouth_size", "mouthSize", -100),
    ("smile", "smile", 0),
    ("lips", "lips", 0),
    ("blush", "blush", 0),
    ("eye_shadow", "eyeShadow", 0),
    ("eye_liner", "eyeLiner", 0),
    ("brows", "brows", 0),
    ("contour", "contour", 0),
];
/// สีของเมคอัพที่ผู้ช่วยตั้งได้: ชื่อ · ชื่อในค่าที่แต่ง
const FACE_COLORS: [(&str, &str); 3] =
    [("lip_color", "lipColor"), ("blush_color", "blushColor"), ("eye_shadow_color", "eyeShadowColor")];
const MAX_EDIT_PHOTOS: usize = 300;
const MAX_SHOW: usize = 60;

pub struct PhotoTools {
    pub app: Arc<App>,
    pub turn: Arc<Turn>,
    /// ภาพตัวอย่างของรอบนี้ (ถ้ามี) — ลุคที่วัดแล้วเก็บไว้ใช้ซ้ำทั้งรอบ
    reference: Option<Reference>,
    reference_info: OnceLock<std::result::Result<RefInfo, String>>,
}

/// ภาพตัวอย่างที่วัดแล้ว
#[derive(Clone)]
struct RefInfo {
    look: Look,
    name: String,
    /// ค่าแสงสีที่แต่งไว้ในแอป เมื่อภาพตัวอย่างเป็นรูปในคลังที่แต่งแล้ว
    style: Option<crate::adjust::Adjust>,
}

impl PhotoTools {
    pub fn new(app: Arc<App>, turn: Arc<Turn>, reference: Option<Reference>) -> Self {
        PhotoTools { app, turn, reference, reference_info: OnceLock::new() }
    }

    fn reference_info(&self) -> std::result::Result<RefInfo, String> {
        self.reference_info
            .get_or_init(|| {
                let reference = self.reference.as_ref().ok_or("This turn has no reference image")?;
                let (img, name) = reference_image(&self.app, reference, 256).map_err(|e| e.message)?;
                let style = match reference {
                    Reference::Photo { photo_id } => { edit::load(&self.app.db(), photo_id).map_err(|e| e.message)? }
                        .map(|s| s.settings.adjust)
                        .filter(|a| !a.is_neutral()),
                    Reference::File { .. } => None,
                };
                Ok(RefInfo { look: look::measure(&img.thumbnail(256, 256).to_rgb8()), name, style })
            })
            .clone()
    }
}

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
}

impl ToolHost for PhotoTools {
    fn tools(&self) -> Vec<ToolSpec> {
        let mut list = self.base_tools();
        if self.reference.is_some() {
            list.push(ToolSpec {
                name: "view_reference",
                description: "Look at the reference image the user chose for this turn (the style/look they want), with its measured look \
                    (brightness percentiles, overall color cast, chroma, shadow and highlight tints).",
                input_schema: schema(json!({ "size": { "type": "integer", "minimum": 256, "maximum": 1280 } }), &[]),
                read_only: true,
            });
            list.push(ToolSpec {
                name: "compare_to_reference",
                description: "Measure a photo against the reference image and get a suggested `adjust` (absolute values, computed \
                    with the app's own editing formulas from the photo before these values, keeping its other settings) that brings its \
                    brightness, contrast, white balance, saturation and shadow/highlight tints close to the reference, with the distance \
                    to the reference now and with the suggestion. Apply it with edit_photo, then check by eye. Asking again after applying \
                    returns the same values (it does not step further).",
                input_schema: schema(json!({ "photo_id": { "type": "string" } }), &["photo_id"]),
                read_only: true,
            });
        }
        list
    }

    fn call(&self, name: &str, args: Value) -> ToolOutput {
        self.dispatch(name, args)
    }
}

impl PhotoTools {
    fn base_tools(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec {
                name: "search_photos",
                description: "Search the photo library. Returns one line per photo: id | filename | event | date taken | people | edited | flag (picked/rejected by the user). \
                    Combine filters freely; people are matched by name (a photo must contain every person given).",
                input_schema: schema(
                    json!({
                        "text": { "type": "string", "description": "Words in the filename, event title or person names" },
                        "people": { "type": "array", "items": { "type": "string" }, "description": "Person names" },
                        "event": { "type": "string", "description": "Event title (or part of it) or event id" },
                        "from": { "type": "string", "description": "Taken on or after, YYYY-MM-DD" },
                        "to": { "type": "string", "description": "Taken on or before, YYYY-MM-DD" },
                        "edited": { "type": "string", "enum": ["edited", "unedited"], "description": "Only photos already edited in the app, or only those not edited yet" },
                        "flag": { "type": "string", "enum": ["picked", "unflagged", "rejected"], "description": "Only photos the user picked, has not culled yet, or rejected" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": MAX_LIST },
                    }),
                    &[],
                ),
                read_only: true,
            },
            ToolSpec {
                name: "list_events",
                description: "List events (one folder of photos each): id | title | date | photo count. Newest first.",
                input_schema: schema(json!({ "text": { "type": "string" }, "limit": { "type": "integer", "minimum": 1, "maximum": MAX_LIST } }), &[]),
                read_only: true,
            },
            ToolSpec {
                name: "list_people",
                description: "List the people the library knows: id | name | confirmed photo count.",
                input_schema: schema(json!({ "text": { "type": "string" } }), &[]),
                read_only: true,
            },
            ToolSpec {
                name: "get_photo",
                description: "Details of one photo: file, size, date, event, people, and its current edit settings (JSON) if it has been edited.",
                input_schema: schema(json!({ "photo_id": { "type": "string" } }), &["photo_id"]),
                read_only: true,
            },
            ToolSpec {
                name: "view_photo",
                description: "Look at a photo. Returns a JPEG of the photo as it currently looks (with its edits), or the untouched original. \
                    Use it before editing and again after, to judge the result.",
                input_schema: schema(
                    json!({
                        "photo_id": { "type": "string" },
                        "version": { "type": "string", "enum": ["edited", "original"] },
                        "size": { "type": "integer", "minimum": 256, "maximum": 1280, "description": "Long side in pixels (default 768)" },
                    }),
                    &["photo_id"],
                ),
                read_only: true,
            },
            ToolSpec {
                name: "edit_photo",
                description: "Edit one photo non-destructively (the original file is never changed; the user can undo). `adjust` is merged into the \
                    photo's current settings: only the fields you give change (objects merge, arrays are replaced). Set `reset` true to start from \
                    the original first. See the field list in edit_photos.",
                input_schema: schema(
                    json!({
                        "photo_id": { "type": "string" },
                        "adjust": { "type": "object" },
                        "rotate": { "type": "integer", "enum": [0, 90, 180, 270] },
                        "straighten": { "type": "number", "minimum": -45, "maximum": 45 },
                        "crop": { "type": ["object", "null"] },
                        "reset": { "type": "boolean" },
                    }),
                    &["photo_id"],
                ),
                read_only: false,
            },
            ToolSpec {
                name: "edit_photos",
                description: ADJUST_HELP_EDIT_PHOTOS,
                input_schema: schema(
                    json!({
                        "photo_ids": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_EDIT_PHOTOS },
                        "adjust": { "type": "object" },
                        "reset": { "type": "boolean" },
                    }),
                    &["photo_ids", "adjust"],
                ),
                read_only: false,
            },
            ToolSpec {
                name: "add_mask",
                description: ADD_MASK_HELP,
                input_schema: schema(
                    json!({
                        "photo_ids": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_EDIT_PHOTOS },
                        "area": { "type": "string", "enum": ["skin", "faces", "subject", "people", "sky"] },
                        "parts": {
                            "type": "array",
                            "items": { "type": "string", "enum": ["hair", "faceSkin", "bodySkin", "clothes"] },
                            "minItems": 1,
                            "maxItems": 4,
                        },
                        "adjust": { "type": "object" },
                        "amount": { "type": "number", "minimum": 0, "maximum": 100 },
                        "invert": { "type": "boolean" },
                    }),
                    &["photo_ids", "area", "adjust"],
                ),
                read_only: false,
            },
            ToolSpec {
                name: "remove_masks",
                description: "Remove local adjustments (masks) from photos: `area` \"skin\" or \"faces\" (face masks), \"subject\" (people masks), \
                    \"people\" (hair/skin/clothes masks), \"sky\" or \"all\".",
                input_schema: schema(
                    json!({
                        "photo_ids": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_EDIT_PHOTOS },
                        "area": { "type": "string", "enum": ["skin", "faces", "subject", "people", "sky", "all"] },
                    }),
                    &["photo_ids", "area"],
                ),
                read_only: false,
            },
            ToolSpec {
                name: "remove_people",
                description: "Remove unwanted people (passers-by, people in the background) or things from one photo, non-destructively: the \
                    app finds them and fills in the background (about 8 seconds per part the first time). `face_ids` = people from get_photo's \
                    face list (only that person goes; things next to them stay). `boxes` = [x, y, w, h] fractions of the ORIGINAL photo \
                    (view_photo version \"original\") around things to remove; the app removes what stands out in the box, or the whole box if \
                    nothing does. Never remove someone the user has named unless the user asked for exactly that. Check with view_photo; \
                    revert_photos undoes.",
                input_schema: schema(
                    json!({
                        "photo_id": { "type": "string" },
                        "face_ids": { "type": "array", "items": { "type": "string" }, "maxItems": crate::remove::MAX_REMOVALS },
                        "boxes": {
                            "type": "array",
                            "items": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                            "maxItems": crate::remove::MAX_REMOVALS,
                        },
                    }),
                    &["photo_id"],
                ),
                read_only: false,
            },
            ToolSpec {
                name: "slim_body",
                description: "Slim the bodies of everyone in the photos (narrower torso; heads, arms reaching out and the background stay; the \
                    app fills in the background — about 10 seconds per photo the first time). `amount` 0..100: 25 light, 50 medium, 80 strong, \
                    0 removes it. Keep it subtle unless asked.",
                input_schema: schema(
                    json!({
                        "photo_ids": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_EDIT_PHOTOS },
                        "amount": { "type": "number", "minimum": 0, "maximum": 100 },
                    }),
                    &["photo_ids", "amount"],
                ),
                read_only: false,
            },
            ToolSpec {
                name: "beautify_faces",
                description: "Retouch the faces of everyone in the photos. Each value is 0..100 (25 light, 50 medium, 80 strong, 0 off), and \
                    chin_length and mouth_size go from -100 (shorter, smaller) to 100 (longer, bigger); values \
                    you leave out stay as they are. smooth = softer skin texture, spots = remove pimples and dark spots, even = even out redness \
                    and blotches, shine = less oily shine, bright = brighter skin, wrinkles = softer wrinkles, under_eye = lighter dark circles and \
                    bags, eyes = clearer, livelier eyes, teeth = whiter teeth, slim = slimmer jaw, thin = slimmer cheeks, eye_size = bigger \
                    eyes, nose_slim = narrower nose, smile = lift the corners of the mouth. A natural everyday look: \
                    smooth 25, spots 50, even 25, shine 20, under_eye 30, eyes 15, teeth 20. Do not change the shape of a face (slim, thin, \
                    eye_size, nose_slim, chin_length, mouth_size, smile) unless asked. Makeup: lips = lipstick, blush, eye_shadow, eye_liner, \
                    brows = fuller, darker eyebrows, contour = light and shade that shape the face; lip_color, blush_color and \
                    eye_shadow_color are \"#rrggbb\". Makeup goes on every face in the photo, men and monks too: use it only when the user \
                    asks for makeup, and say that everyone in the photo gets it.",
                input_schema: schema(
                    json!({
                        "photo_ids": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_EDIT_PHOTOS },
                        "values": {
                            "type": "object",
                            "properties": FACE_SLIDERS.iter().map(|(k, _, min)| (k.to_string(), json!({ "type": "number", "minimum": min, "maximum": 100 })))
                                .chain(FACE_COLORS.iter().map(|(k, _)| (k.to_string(), json!({ "type": "string", "pattern": "^#[0-9a-fA-F]{6}$" }))))
                                .collect::<serde_json::Map<_, _>>(),
                            "additionalProperties": false,
                        },
                    }),
                    &["photo_ids", "values"],
                ),
                read_only: false,
            },
            ToolSpec {
                name: "revert_photos",
                description: "Remove all edits from photos so they show the original again.",
                input_schema: schema(json!({ "photo_ids": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_EDIT_PHOTOS } }), &["photo_ids"]),
                read_only: false,
            },
            ToolSpec {
                name: "list_presets",
                description: "List the user's light-and-color presets: id | name | source | what it changes.",
                input_schema: schema(json!({}), &[]),
                read_only: true,
            },
            ToolSpec {
                name: "apply_preset",
                description: "Apply a preset (by id or exact name) to photos: replaces their light and color settings, keeps their crop and rotation, \
                    and adds the preset's people (subject) masks if it has any.",
                input_schema: schema(
                    json!({ "preset": { "type": "string" }, "photo_ids": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_EDIT_PHOTOS } }),
                    &["preset", "photo_ids"],
                ),
                read_only: false,
            },
            ToolSpec {
                name: "save_preset",
                description: "Save the light and color settings of an edited photo as a new preset the user can reuse.",
                input_schema: schema(json!({ "name": { "type": "string" }, "photo_id": { "type": "string" } }), &["name", "photo_id"]),
                read_only: false,
            },
            ToolSpec {
                name: "show_photos",
                description: "Show photos to the user as thumbnails in the chat (they can click to open them). Use it to present search results or what you edited.",
                input_schema: schema(
                    json!({ "photo_ids": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_SHOW }, "title": { "type": "string" } }),
                    &["photo_ids"],
                ),
                read_only: true,
            },
        ]
    }

    fn dispatch(&self, name: &str, args: Value) -> ToolOutput {
        let id = self.turn.next_tool_id();
        self.turn.push(Event::Tool { id, name: name.to_string(), summary: summarize(name, &args) });
        let out = match name {
            "search_photos" => self.search(&args),
            "list_events" => self.list_events(&args),
            "list_people" => self.list_people(&args),
            "get_photo" => self.get_photo(&args),
            "view_photo" => self.view_photo(&args),
            "edit_photo" => self.edit_photo(&args),
            "edit_photos" => self.edit_photos(&args),
            "add_mask" => self.add_mask(&args),
            "remove_people" => self.remove_people(&args),
            "slim_body" => self.slim_body(&args),
            "beautify_faces" => self.beautify_faces(&args),
            "remove_masks" => self.remove_masks(&args),
            "revert_photos" => self.revert_photos(&args),
            "list_presets" => self.list_presets(),
            "apply_preset" => self.apply_preset(&args),
            "save_preset" => self.save_preset(&args),
            "show_photos" => self.show_photos(&args),
            "view_reference" => self.view_reference(&args),
            "compare_to_reference" => self.compare_to_reference(&args),
            _ => Err("Unknown tool".into()),
        };
        let out = out.unwrap_or_else(ToolOutput::error);
        let result = out
            .content
            .iter()
            .map(|c| match c.get("type").and_then(Value::as_str) {
                Some("image") => "[ภาพ]".to_string(),
                _ => c.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n");
        self.turn.push(Event::ToolDone { id, ok: !out.is_error, result: cut(&result, 4000) });
        out
    }
}

/// เพิ่ม Mask (DECISIONS ข้อ 28 และ 40)
const ADD_MASK_HELP: &str = "Adjust only part of photos (non-destructive; the user can undo). `area`: \"skin\" = only the skin of the faces the app \
found (brighter, smoother or whiter skin while robes, clothes, hair and background stay the same); \"faces\" = the whole face areas; \"subject\" = \
the people (main subject) separated from the background by AI, like Lightroom's Select Subject (softer skin texture on the people, or with \
`invert` true to change only the background); \"people\" = parts of the people, like Lightroom's Select People: give `parts`, one or more of \
\"hair\", \"faceSkin\", \"bodySkin\" (arms, hands, neck), \"clothes\" (clothes and robes) — e.g. darker hair, brighter clothes, or the same skin \
look on faces and arms; \"sky\" = the sky, like Lightroom's Select Sky (e.g. bring back a bright sky with lower exposure or highlights, \
bluer with temperature; people standing against the sky are not part of it). `adjust` uses the fields of edit_photos; meaningful here: exposure, contrast, highlights, shadows, \
whites, blacks, temperature, tint, saturation, texture, clarity, dehaze. `amount` 0..100 (default 100). Calling it again with the same area \
replaces your earlier mask of that area on those photos. Photos without faces are skipped for skin/faces. The first look at a photo with a \
subject, people or sky mask takes about 10 seconds while the app finds the people.";

/// edit_photos ใช้คำอธิบายฟิลด์ทั้งหมด (ยาว) ในที่เดียว
const ADJUST_HELP_EDIT_PHOTOS: &str = concat!(
    "Edit many photos at once with the same change (non-destructive; the user can undo). `adjust` is merged into EACH photo's own current \
settings (only the given fields change), unless `reset` is true. ",
    "Fields of `adjust` (all optional, 0 or empty = unchanged look): exposure (EV, -3..3); contrast, highlights, shadows, whites, blacks, \
temperature (+warm/-cool), tint (+magenta/-green), vibrance, saturation (-100..100); texture (fine detail like skin pores and fabric: negative \
= smoother softer skin, positive = crisper), clarity (mid-tone local contrast: negative = soft dreamy glow, positive = punchy), dehaze (negative \
= adds haze/milky look, positive = removes haze) -100..100, applied to the whole photo; hue, sat, lum: arrays of 8 values -100..100 for [red, orange, \
yellow, green, aqua, blue, purple, magenta] (skin tones are mostly orange); parametric: [shadows, darks, lights, highlights] -100..100; curve, \
curveRed, curveGreen, curveBlue: point curves [[in,out],...] 0..255 sorted by in, at most 16 points; levels, levelsRed, levelsGreen, levelsBlue: \
{inBlack 0..253, gamma 0.1..9.99 (1 = none, >1 brighter mids), inWhite, outBlack, outWhite 0..255}; grading: {shadows, midtones, highlights, \
global: {hue 0..360, sat 0..100, lum -100..100}, blending 0..100 (default 50), balance -100..100}; vignette: {amount -100..100 (negative darkens \
edges), midpoint 0..100, feather 0..100, roundness -100..100}."
);

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max).collect::<String>())
    }
}

fn summarize(name: &str, args: &Value) -> String {
    let ids = |k: &str| args.get(k).and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
    let s = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    match name {
        "search_photos" => cut(&args.to_string(), 200),
        "edit_photos" | "revert_photos" | "show_photos" => format!("{} รูป", ids("photo_ids")),
        "apply_preset" => format!("“{}” กับ {} รูป", s("preset"), ids("photo_ids")),
        "edit_photo" => cut(&args.get("adjust").map(|a| a.to_string()).unwrap_or_default(), 200),
        "remove_people" => {
            let n = |k: &str| args.get(k).and_then(Value::as_array).map_or(0, Vec::len);
            format!("ลบ {} ส่วน", n("face_ids") + n("boxes"))
        }
        "slim_body" => {
            format!("ตัวผอม {} · {} รูป", args.get("amount").and_then(Value::as_f64).unwrap_or(0.0), ids("photo_ids"))
        }
        "beautify_faces" => format!("แต่งหน้า · {} รูป", ids("photo_ids")),
        "add_mask" | "remove_masks" => {
            let area = match s("area").as_str() {
                "skin" => "ผิวหน้า",
                "faces" => "ใบหน้า",
                "subject" => "ตัวคน",
                "people" => "ส่วนของคน",
                "sky" => "ท้องฟ้า",
                _ => "ทุกบริเวณ",
            };
            format!("{area} · {} รูป", ids("photo_ids"))
        }
        _ => cut(&args.to_string(), 200),
    }
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn ids_arg(args: &Value, key: &str) -> Result<Vec<String>, String> {
    let ids: Vec<String> = args
        .get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    if ids.is_empty() {
        return Err(format!("`{key}` must be a non-empty list of photo ids"));
    }
    if ids.len() > MAX_EDIT_PHOTOS {
        return Err(format!("At most {MAX_EDIT_PHOTOS} photos per call"));
    }
    Ok(ids)
}

/// รวม object: ฟิลด์ใน patch แทนของเดิม · object ซ้อนรวมต่อ · array และค่าอื่นแทนทั้งก้อน
fn merge(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                match b.get_mut(k) {
                    Some(existing) if existing.is_object() && v.is_object() => merge(existing, v),
                    _ => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (b, p) => *b = p.clone(),
    }
}

/// ค่าที่แต่งที่ส่งให้ AI: เส้นที่ระบาย (แปรงของ Mask — DECISIONS ข้อ 46 — และแปรงของลบคน) มีได้หลายหมื่นจุด บอกแค่จำนวน
fn settings_text(s: &EditSettings) -> String {
    let mut v = serde_json::to_value(s).unwrap_or_default();
    for m in v.get_mut("masks").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(strokes) = m.get("strokes").and_then(Value::as_array) {
            let erasing = strokes.iter().filter(|s| s.get("erase") == Some(&Value::Bool(true))).count();
            m["strokes"] = json!(format!("{} brush strokes ({erasing} erasing)", strokes.len()));
        }
    }
    for r in v.get_mut("removals").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(n) = r.get("brush").and_then(Value::as_array).map(Vec::len).filter(|n| *n > 0) {
            r["brush"] = json!(format!("{n} painted points"));
        }
    }
    v.to_string()
}

fn line_of(p: &catalog::PhotoResult) -> String {
    let people = p.confirmed_people.iter().map(|x| x.display_name.as_str()).collect::<Vec<_>>().join(", ");
    format!(
        "{} | {} | {} | {} | {} | {} | {}",
        p.id,
        p.filename,
        p.event_title,
        p.taken_at.as_deref().unwrap_or("-"),
        if people.is_empty() { "-" } else { &people },
        if p.edit_id.is_some() { "edited" } else { "-" },
        match p.flag.as_deref() {
            Some("pick") => "picked",
            Some("reject") => "rejected",
            _ => "-",
        }
    )
}

impl PhotoTools {
    fn search(&self, args: &Value) -> Result<ToolOutput, String> {
        let conn = self.app.db();
        let mut person_ids = vec![];
        if let Some(names) = args.get("people").and_then(Value::as_array) {
            for name in names.iter().filter_map(Value::as_str) {
                let found =
                    people::list(&conn, &people::ListArgs { text: Some(name.to_string()), ..Default::default() })
                        .map_err(|e| e.message)?;
                let exact = found.iter().find(|p| p.person.display_name == name).or(found.first());
                match exact {
                    Some(p) => person_ids.push(p.person.id.clone()),
                    None => {
                        return Ok(ToolOutput::text(format!("No person named “{name}”. Use list_people to see names.")))
                    }
                }
            }
        }
        let mut event_ids = vec![];
        if let Some(event) = str_arg(args, "event") {
            let events = catalog::list_events(&conn, catalog::EventKind::Event, None, false).map_err(|e| e.message)?;
            let matched: Vec<String> =
                events.iter().filter(|e| e.id == event || e.title.contains(event)).map(|e| e.id.clone()).collect();
            if matched.is_empty() {
                return Ok(ToolOutput::text(format!("No event matches “{event}”. Use list_events.")));
            }
            event_ids = matched;
        }
        let (from, to) = (str_arg(args, "from").map(str::to_string), str_arg(args, "to").map(str::to_string));
        let params = SearchParams {
            text: str_arg(args, "text").map(str::to_string),
            person_ids,
            person_mode: Some("all".into()),
            event_ids,
            date: (from.is_some() || to.is_some()).then(|| DateFilter {
                field: "photo_taken".into(),
                from,
                to,
                include_unknown: false,
            }),
            sort: Some("taken_desc".into()),
            limit: Some(args.get("limit").and_then(Value::as_i64).unwrap_or(30).clamp(1, MAX_LIST)),
            edit_filter: str_arg(args, "edited").map(str::to_string),
            flag_filter: str_arg(args, "flag").map(str::to_string),
            ..Default::default()
        };
        let page = catalog::query_photos(&conn, &params).map_err(|e| e.message)?;
        let mut text = format!(
            "{} photos match; showing {}.\nid | filename | event | taken | people | edited | flag\n",
            page.total,
            page.items.len()
        );
        for p in &page.items {
            text.push_str(&line_of(p));
            text.push('\n');
        }
        Ok(ToolOutput::text(text))
    }

    fn list_events(&self, args: &Value) -> Result<ToolOutput, String> {
        let events = catalog::list_events(&self.app.db(), catalog::EventKind::Event, str_arg(args, "text"), false)
            .map_err(|e| e.message)?;
        let limit = args.get("limit").and_then(Value::as_i64).unwrap_or(50).clamp(1, MAX_LIST) as usize;
        let mut text = format!("{} events.\nid | title | date | photos\n", events.len());
        for e in events.iter().take(limit) {
            text.push_str(&format!(
                "{} | {} | {} | {}\n",
                e.id,
                e.title,
                e.event_date.as_deref().unwrap_or("-"),
                e.photo_count
            ));
        }
        Ok(ToolOutput::text(text))
    }

    fn list_people(&self, args: &Value) -> Result<ToolOutput, String> {
        let list = people::list(
            &self.app.db(),
            &people::ListArgs { text: str_arg(args, "text").map(str::to_string), ..Default::default() },
        )
        .map_err(|e| e.message)?;
        let mut text = format!("{} people.\nid | name | confirmed photos\n", list.len());
        for p in &list {
            text.push_str(&format!("{} | {} | {}\n", p.person.id, p.person.display_name, p.confirmed_photo_count));
        }
        Ok(ToolOutput::text(text))
    }

    fn get_photo(&self, args: &Value) -> Result<ToolOutput, String> {
        let id = str_arg(args, "photo_id").ok_or("photo_id is required")?;
        let d = catalog::get_photo_details(&self.app, id).map_err(|e| e.message)?;
        let edit = d.edit.as_ref().map(|e| settings_text(&e.settings)).unwrap_or_else(|| "none (original)".into());
        // ใบหน้าในรูป (ให้ AI เลือกคนที่จะลบ) — กรอบเป็นสัดส่วนบนภาพเดิม
        let faces = if d.faces.is_empty() {
            "none found".to_string()
        } else {
            d.faces
                .iter()
                .map(|f| {
                    let b = &f.source_bbox;
                    let who = f.person.as_ref().map_or("unknown", |p| p.display_name.as_str());
                    format!("\n- {}: {who} [{:.3}, {:.3}, {:.3}, {:.3}]", f.id, b.x, b.y, b.w, b.h)
                })
                .collect()
        };
        Ok(ToolOutput::text(format!(
            "{}\nfile: {}\nsize: {}×{} px\ntaken: {}\nevent: {}\npeople: {}\nfaces (box = x, y, w, h fractions of the original photo): {faces}\ncurrent edit: {}",
            d.photo.id,
            d.photo.filename,
            d.photo.width,
            d.photo.height,
            d.photo.taken_at.as_deref().unwrap_or("-"),
            d.photo.event_title,
            d.photo.confirmed_people.iter().map(|p| p.display_name.as_str()).collect::<Vec<_>>().join(", "),
            edit
        )))
    }

    fn view_photo(&self, args: &Value) -> Result<ToolOutput, String> {
        let id = str_arg(args, "photo_id").ok_or("photo_id is required")?;
        let original = str_arg(args, "version") == Some("original");
        let size = args.get("size").and_then(Value::as_u64).unwrap_or(768).clamp(256, 1280) as u32;
        let asset = crate::api::asset(&self.app, &format!("{}/{id}", if original { "original" } else { "photo" }))
            .map_err(|e| e.message)?;
        let img = crate::media::decode_upright(&asset.bytes, size).map_err(|e| e.message)?;
        let small = img.thumbnail(size, size);
        let jpeg = crate::media::encode_jpeg(&small, 82).map_err(|e| e.message)?;
        Ok(ToolOutput {
            content: vec![
                json!({ "type": "image", "data": base64(&jpeg), "mimeType": "image/jpeg" }),
                json!({ "type": "text", "text": format!("{} ({}), {}×{} px shown", id, if original { "original" } else { "as edited" }, small.width(), small.height()) }),
            ],
            is_error: false,
        })
    }

    /// แต่งรูปหนึ่งรูป (จำค่าเดิมไว้ให้ย้อนได้) — คืนค่าที่บันทึก
    fn apply_edit(&self, photo_id: &str, patch: &Value, reset: bool) -> Result<EditSettings, String> {
        // รูปคู่ RAW: ค่าที่ "ไม่ได้แต่ง" คือค่าจาก Lightroom (DECISIONS ข้อ 26)
        let state = edit::state(&self.app, photo_id).map_err(|e| e.message)?;
        let mut value =
            serde_json::to_value(if reset { &state.unedited } else { &state.current }).map_err(|e| e.to_string())?;
        merge(&mut value, patch);
        let next: EditSettings = serde_json::from_value(value).map_err(|e| format!("Invalid settings: {e}"))?;
        // ไฟล์ RAW: "ไม่ปรับอะไรเลย" ต่างจากค่าตั้งต้นของ RAW จึงเป็นการแต่ง (DECISIONS ข้อ 50)
        if next == state.current || (state.stored.is_none() && state.unedited.is_identity() && next.is_identity()) {
            return Ok(next);
        }
        self.turn.remember(photo_id, state.stored);
        edit::save(&self.app, photo_id, next.clone()).map_err(|e| e.message)?;
        Ok(next)
    }

    fn edit_photo(&self, args: &Value) -> Result<ToolOutput, String> {
        let id = str_arg(args, "photo_id").ok_or("photo_id is required")?;
        let mut patch = json!({});
        if let Some(a) = args.get("adjust") {
            patch["adjust"] = a.clone();
        }
        for key in ["rotate", "straighten", "crop"] {
            if let Some(v) = args.get(key) {
                patch[key] = v.clone();
            }
        }
        let reset = args.get("reset").and_then(Value::as_bool).unwrap_or(false);
        let saved = self.apply_edit(id, &patch, reset)?;
        self.turn.push(Event::Changed { photo_ids: vec![id.to_string()] });
        Ok(ToolOutput::text(format!(
            "Saved. Current settings of {id}: {}\nCall view_photo to check the result.",
            settings_text(&saved)
        )))
    }

    fn edit_photos(&self, args: &Value) -> Result<ToolOutput, String> {
        let ids = ids_arg(args, "photo_ids")?;
        let patch = json!({ "adjust": args.get("adjust").cloned().unwrap_or_else(|| json!({})) });
        let reset = args.get("reset").and_then(Value::as_bool).unwrap_or(false);
        let mut done = vec![];
        let mut failed = vec![];
        for id in &ids {
            match self.apply_edit(id, &patch, reset) {
                Ok(_) => done.push(id.clone()),
                Err(e) => failed.push(format!("{id}: {e}")),
            }
        }
        self.turn.push(Event::Changed { photo_ids: done.clone() });
        Ok(ToolOutput::text(format!(
            "Edited {} photos.{}",
            done.len(),
            if failed.is_empty() { String::new() } else { format!(" Failed: {}", failed.join("; ")) }
        )))
    }

    fn revert_photos(&self, args: &Value) -> Result<ToolOutput, String> {
        let ids = ids_arg(args, "photo_ids")?;
        let mut done = vec![];
        for id in &ids {
            let current = { edit::load(&self.app.db(), id).map_err(|e| e.message)? }.map(|s| s.settings);
            if current.is_none() {
                continue;
            }
            self.turn.remember(id, current);
            edit::reset(&self.app, id).map_err(|e| e.message)?;
            done.push(id.clone());
        }
        self.turn.push(Event::Changed { photo_ids: done.clone() });
        Ok(ToolOutput::text(format!("Reverted {} photos to the original.", done.len())))
    }

    fn list_presets(&self) -> Result<ToolOutput, String> {
        let list = crate::preset::list(&self.app.db()).map_err(|e| e.message)?;
        let mut text = format!("{} presets.\nid | name | source | settings\n", list.len());
        for p in &list {
            let masks = if p.masks.is_empty() {
                String::new()
            } else {
                format!(" + {} people (subject) mask(s)", p.masks.len())
            };
            text.push_str(&format!(
                "{} | {} | {} | {}{masks}\n",
                p.id,
                p.name,
                p.source,
                serde_json::to_string(&p.adjust).unwrap_or_default()
            ));
        }
        Ok(ToolOutput::text(text))
    }

    fn apply_preset(&self, args: &Value) -> Result<ToolOutput, String> {
        let key = str_arg(args, "preset").ok_or("preset is required")?;
        let ids = ids_arg(args, "photo_ids")?;
        let list = crate::preset::list(&self.app.db()).map_err(|e| e.message)?;
        let preset = list
            .iter()
            .find(|p| p.id == key || p.name == key)
            .ok_or_else(|| format!("No preset “{key}”. Use list_presets."))?;
        let adjust = serde_json::to_value(&preset.adjust).map_err(|e| e.to_string())?;
        let mut done = vec![];
        for id in &ids {
            // แทนแสงและสีทั้งชุด (ไม่ merge) แต่คงการตัด/หมุนของแต่ละรูป
            let current = edit::state(&self.app, id).map_err(|e| e.message)?.current;
            let masks = crate::masks::add(&current.masks, &preset.masks);
            let mut base = serde_json::to_value(&current).map_err(|e| e.to_string())?;
            base["adjust"] = adjust.clone();
            base["masks"] = serde_json::to_value(&masks).map_err(|e| e.to_string())?;
            let next: EditSettings = serde_json::from_value(base).map_err(|e| e.to_string())?;
            if self.apply_edit(id, &serde_json::to_value(&next).map_err(|e| e.to_string())?, true).is_ok() {
                done.push(id.clone());
            }
        }
        self.turn.push(Event::Changed { photo_ids: done.clone() });
        Ok(ToolOutput::text(format!("Applied “{}” to {} photos.", preset.name, done.len())))
    }

    /// กรอบใบหน้าของรูป (สัดส่วนบนภาพเดิม)
    fn faces_of(&self, photo_id: &str) -> Result<Vec<[f64; 4]>, String> {
        let conn = self.app.db();
        let revision: String = conn
            .query_row("SELECT current_revision_id FROM photos WHERE id = ?1", [photo_id], |r| r.get(0))
            .map_err(|_| format!("No photo {photo_id}"))?;
        Ok(crate::faces::for_revision(&conn, &revision)
            .map_err(|e| e.message)?
            .iter()
            .map(|f| [f.bbox.x, f.bbox.y, f.bbox.w, f.bbox.h])
            .collect())
    }

    fn add_mask(&self, args: &Value) -> Result<ToolOutput, String> {
        use crate::masks::{Area, Mask};
        let ids = ids_arg(args, "photo_ids")?;
        let area = str_arg(args, "area").ok_or("area is required")?;
        if !matches!(area, "skin" | "faces" | "subject" | "people" | "sky") {
            return Err("area must be skin, faces, subject, people or sky".into());
        }
        let parts: Vec<crate::parts::Part> = match (area, args.get("parts")) {
            ("people", Some(v)) => serde_json::from_value(v.clone()).map_err(|e| format!("Invalid parts: {e}"))?,
            ("people", None) => {
                return Err("parts is required for area people (hair, faceSkin, bodySkin, clothes)".into())
            }
            _ => vec![],
        };
        // ตามลำดับในแอป ไม่ซ้ำ
        let parts: Vec<_> = crate::parts::Part::ALL.into_iter().filter(|p| parts.contains(p)).collect();
        if area == "people" && parts.is_empty() {
            return Err("parts must name at least one of hair, faceSkin, bodySkin, clothes".into());
        }
        let adjust: crate::adjust::Adjust =
            serde_json::from_value(args.get("adjust").cloned().unwrap_or_else(|| json!({})))
                .map_err(|e| format!("Invalid adjust: {e}"))?;
        adjust.validate().map_err(|e| e.message)?;
        if adjust.is_neutral() {
            return Err("adjust changes nothing".into());
        }
        let amount = args.get("amount").and_then(Value::as_f64).unwrap_or(100.0);
        let invert = args.get("invert").and_then(Value::as_bool).unwrap_or(false);
        if area == "subject" && self.app.ai.subject.segmenter().is_none() {
            return Err("The people (subject) model is not installed on this computer. Ask the user to download it once: open a photo, \
                press แต่งภาพ, tab เฉพาะส่วน, button ตัวคน (AI). Skin and face masks work without it."
                .into());
        }
        if area == "people"
            && (self.app.ai.subject.segmenter().is_none() || self.app.ai.subject.part_segmenter().is_none())
        {
            return Err("The people parts model is not installed on this computer. Ask the user to download it once: open a photo, \
                press แต่งภาพ, tab เฉพาะส่วน, one of the buttons under ส่วนของคน (AI) (ผม, ผิวหน้า, ผิวตัว, เสื้อผ้า). Skin and face masks work without it."
                .into());
        }
        if area == "sky" && (self.app.ai.subject.segmenter().is_none() || self.app.ai.subject.sky_segmenter().is_none())
        {
            return Err(
                "The sky model is not installed on this computer. Ask the user to download it once: open a photo, \
                press แต่งภาพ, tab เฉพาะส่วน, button ท้องฟ้า (AI). Skin and face masks work without it."
                    .into(),
            );
        }
        // Mask ของ AI หนึ่งอันต่อบริเวณ (เรียกซ้ำ = แทนของเดิม) · ส่วนของคน: หนึ่งอันต่อชุดของส่วน
        let mut which = area.to_string();
        for part in &parts {
            which.push('-');
            which.push_str(part.key());
        }
        let id = format!("ai-{which}{}", if invert { "-inverted" } else { "" });
        let (mut done, mut no_faces, mut failed) = (vec![], 0, vec![]);
        for photo in &ids {
            let area_value = match area {
                "subject" => Area::Subject { map: None },
                "people" => Area::People { parts: parts.clone(), map: None },
                "sky" => Area::Sky { map: None },
                _ => {
                    let boxes = self.faces_of(photo)?;
                    if boxes.is_empty() {
                        no_faces += 1;
                        continue;
                    }
                    Area::Faces { boxes, skin: area == "skin" }
                }
            };
            let mask =
                Mask { id: id.clone(), area: area_value, adjust: adjust.clone(), amount, invert, strokes: vec![] };
            mask.validate().map_err(|e| e.message)?;
            let current = edit::state(&self.app, photo).map_err(|e| e.message)?.current;
            let masks = crate::masks::add(&current.masks, &[mask]);
            let patch = json!({ "masks": serde_json::to_value(&masks).map_err(|e| e.to_string())? });
            match self.apply_edit(photo, &patch, false) {
                Ok(_) => done.push(photo.clone()),
                Err(e) => failed.push(format!("{photo}: {e}")),
            }
        }
        self.turn.push(Event::Changed { photo_ids: done.clone() });
        let mut text = format!("Added the {area} mask to {} photos.", done.len());
        if no_faces > 0 {
            text.push_str(&format!(" Skipped {no_faces} photos without faces."));
        }
        if !failed.is_empty() {
            text.push_str(&format!(" Failed: {}", failed.join("; ")));
        }
        Ok(ToolOutput::text(text))
    }

    /// ตัวแยกตัวคนและตัวเติมฉากหลังพร้อมใช้ (ตัวผอม ลบคน/สิ่งของ) — ยังไม่มี = บอก AI ให้บอกผู้ใช้ดาวน์โหลดเอง
    fn fill_models_ready(&self) -> Result<(), String> {
        let state = &self.app.ai.subject;
        if state.segmenter().is_some() && state.inpainter().is_some() {
            return Ok(());
        }
        Err("The people model and the background-fill model are not installed on this computer. Ask the user to download them once: \
            open a photo, press แต่งภาพ, then tab แต่งหน้า › ตัวผอม or tab เฉพาะส่วน › ลบคนหรือสิ่งของ."
            .into())
    }

    fn remove_people(&self, args: &Value) -> Result<ToolOutput, String> {
        use crate::remove::{person_rect, Removal, MAX_REMOVALS};
        let photo = str_arg(args, "photo_id").ok_or("photo_id is required")?;
        self.fill_models_ready()?;
        let details = catalog::get_photo_details(&self.app, photo).map_err(|e| e.message)?;
        let mut added = Vec::new();
        for id in args.get("face_ids").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            let face = details
                .faces
                .iter()
                .find(|f| f.id == id)
                .ok_or_else(|| format!("No face {id} on this photo (see get_photo)"))?;
            let b = &face.source_bbox;
            let (rect, anchor) = person_rect([b.x, b.y, b.w, b.h]);
            added.push(Removal {
                id: util::new_id(),
                rect,
                anchor: Some(anchor),
                brush: vec![],
                patch: Default::default(),
            });
        }
        for b in args.get("boxes").and_then(Value::as_array).into_iter().flatten() {
            let v: Vec<f64> = b.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            let [x, y, w, h] = v[..] else {
                return Err("Each box is [x, y, w, h] fractions of the original photo".into());
            };
            let rect =
                [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0), w.min(1.0 - x.clamp(0.0, 1.0)), h.min(1.0 - y.clamp(0.0, 1.0))];
            added.push(Removal { id: util::new_id(), rect, anchor: None, brush: vec![], patch: Default::default() });
        }
        if added.is_empty() {
            return Err("Give face_ids or boxes".into());
        }
        let current = edit::state(&self.app, photo).map_err(|e| e.message)?.current;
        let removals: Vec<Removal> = current.removals.iter().cloned().chain(added.iter().cloned()).collect();
        if removals.len() > MAX_REMOVALS {
            return Err(format!("A photo can have at most {MAX_REMOVALS} removed parts"));
        }
        crate::remove::validate(&removals).map_err(|e| e.message)?;
        let patch = json!({ "removals": serde_json::to_value(&removals).map_err(|e| e.to_string())? });
        self.apply_edit(photo, &patch, false)?;
        self.turn.push(Event::Changed { photo_ids: vec![photo.to_string()] });
        Ok(ToolOutput::text(format!(
            "Removed {} part(s) from the photo ({} in total). Look at it with view_photo (the first look takes a few seconds per part).",
            added.len(),
            removals.len()
        )))
    }

    fn slim_body(&self, args: &Value) -> Result<ToolOutput, String> {
        let ids = ids_arg(args, "photo_ids")?;
        let amount = args.get("amount").and_then(Value::as_f64).ok_or("amount is required")?;
        if !(0.0..=100.0).contains(&amount) {
            return Err("amount must be 0..100".into());
        }
        if amount > 0.0 {
            self.fill_models_ready()?;
        }
        let (mut done, mut failed) = (vec![], vec![]);
        for photo in &ids {
            let current = edit::state(&self.app, photo).map_err(|e| e.message)?.current;
            // ใบหน้าของรูปตอนนี้ (หาคอของแต่ละคน) · รีทัชอื่นเท่าเดิม
            let mut retouch = current.retouch.clone().unwrap_or_default().with_faces(self.faces_of(photo)?);
            retouch.body = amount;
            let patch = json!({ "retouch": serde_json::to_value(&retouch).map_err(|e| e.to_string())? });
            match self.apply_edit(photo, &patch, false) {
                Ok(_) => done.push(photo.clone()),
                Err(e) => failed.push(format!("{photo}: {e}")),
            }
        }
        self.turn.push(Event::Changed { photo_ids: done.clone() });
        let mut text = format!("Set body slimming {amount} on {} photos.", done.len());
        if !failed.is_empty() {
            text.push_str(&format!(" Failed: {}", failed.join("; ")));
        }
        Ok(ToolOutput::text(text))
    }

    fn beautify_faces(&self, args: &Value) -> Result<ToolOutput, String> {
        use crate::retouch::Look;
        let ids = ids_arg(args, "photo_ids")?;
        let values =
            args.get("values").and_then(Value::as_object).filter(|v| !v.is_empty()).ok_or("values is required")?;
        let mut changes = vec![];
        for (key, value) in values {
            if let Some((_, field)) = FACE_COLORS.iter().find(|(name, _)| name == key) {
                let hex = value.as_str().and_then(|v| v.strip_prefix('#')).filter(|v| v.len() == 6);
                let color = hex.and_then(|v| u32::from_str_radix(v, 16).ok());
                // 0 = ไม่ได้เลือกสี: ดำสนิทจึงเก็บเป็นดำที่ตาแยกไม่ออก
                let color = color.ok_or(format!("{key} must look like #c2455a"))?.max(1);
                changes.push((*field, json!(color)));
                continue;
            }
            let Some((_, field, min)) = FACE_SLIDERS.iter().find(|(name, ..)| name == key) else {
                return Err(format!("Unknown value {key}. Use: {}", FACE_SLIDERS.map(|(name, ..)| name).join(", ")));
            };
            if !value.as_f64().is_some_and(|v| (f64::from(*min)..=100.0).contains(&v)) {
                return Err(format!("{key} must be {min}..100"));
            }
            changes.push((*field, value.clone()));
        }
        // ค่าที่ส่งมาทับเฉพาะแถบนั้น แถบอื่นเท่าเดิม
        let merge = |look: &Look| -> Result<Look, String> {
            let mut all = serde_json::to_value(look).map_err(|e| e.to_string())?;
            for (field, value) in &changes {
                all[*field] = value.clone();
            }
            serde_json::from_value(all).map_err(|e| e.to_string())
        };
        if merge(&Look::default())?.needs_points() && self.app.ai.subject.eye_reader().is_none() {
            return Err("The face-points model is not installed on this computer. Ask the user to download it once: open a photo, press \
                แต่งภาพ, tab แต่งหน้า, then pick any tool and download."
                .into());
        }
        let (mut done, mut none, mut failed) = (vec![], 0, vec![]);
        for photo in &ids {
            let faces = self.faces_of(photo)?;
            if faces.is_empty() {
                none += 1;
                continue;
            }
            let current = edit::state(&self.app, photo).map_err(|e| e.message)?.current;
            let mut retouch = current.retouch.clone().unwrap_or_default().with_faces(faces);
            retouch.look = merge(&retouch.look)?;
            for own in retouch.own.iter_mut().flatten() {
                *own = merge(own)?;
            }
            let patch = json!({ "retouch": serde_json::to_value(&retouch).map_err(|e| e.to_string())? });
            match self.apply_edit(photo, &patch, false) {
                Ok(_) => done.push(photo.clone()),
                Err(e) => failed.push(format!("{photo}: {e}")),
            }
        }
        self.turn.push(Event::Changed { photo_ids: done.clone() });
        let mut text = format!("Retouched the faces on {} photos.", done.len());
        if none > 0 {
            text.push_str(&format!(" {none} photos have no faces."));
        }
        if !failed.is_empty() {
            text.push_str(&format!(" Failed: {}", failed.join("; ")));
        }
        Ok(ToolOutput::text(text))
    }

    fn remove_masks(&self, args: &Value) -> Result<ToolOutput, String> {
        use crate::masks::Area;
        let ids = ids_arg(args, "photo_ids")?;
        let area = str_arg(args, "area").ok_or("area is required")?;
        let mut done = vec![];
        for photo in &ids {
            let current = edit::state(&self.app, photo).map_err(|e| e.message)?.current;
            let kept: Vec<_> = current
                .masks
                .iter()
                .filter(|m| {
                    !matches!(
                        (area, &m.area),
                        ("all", _)
                            | ("subject", Area::Subject { .. })
                            | ("people", Area::People { .. })
                            | ("sky", Area::Sky { .. })
                            | ("skin" | "faces", Area::Faces { .. })
                    )
                })
                .cloned()
                .collect();
            if kept.len() == current.masks.len() {
                continue;
            }
            let patch = json!({ "masks": serde_json::to_value(&kept).map_err(|e| e.to_string())? });
            if self.apply_edit(photo, &patch, false).is_ok() {
                done.push(photo.clone());
            }
        }
        self.turn.push(Event::Changed { photo_ids: done.clone() });
        Ok(ToolOutput::text(format!("Removed masks from {} photos.", done.len())))
    }

    fn save_preset(&self, args: &Value) -> Result<ToolOutput, String> {
        let name = str_arg(args, "name").ok_or("name is required")?;
        let id = str_arg(args, "photo_id").ok_or("photo_id is required")?;
        let settings = { edit::load(&self.app.db(), id).map_err(|e| e.message)? }
            .ok_or("That photo has no edits to save")?
            .settings;
        let preset = crate::preset::save(&self.app, name, &settings.adjust, &settings.masks).map_err(|e| e.message)?;
        self.turn.push(Event::Changed { photo_ids: vec![] });
        Ok(ToolOutput::text(format!("Saved preset “{}” ({}).", preset.name, preset.id)))
    }

    fn show_photos(&self, args: &Value) -> Result<ToolOutput, String> {
        let mut ids = ids_arg(args, "photo_ids")?;
        ids.truncate(MAX_SHOW);
        let title = str_arg(args, "title").unwrap_or("").to_string();
        self.turn.push(Event::Photos { title, photo_ids: ids.clone() });
        Ok(ToolOutput::text(format!("Shown {} photos to the user.", ids.len())))
    }
}

impl PhotoTools {
    fn view_reference(&self, args: &Value) -> Result<ToolOutput, String> {
        let reference = self.reference.as_ref().ok_or("This turn has no reference image")?;
        let size = args.get("size").and_then(Value::as_u64).unwrap_or(768).clamp(256, 1280) as u32;
        let (img, name) = reference_image(&self.app, reference, size).map_err(|e| e.message)?;
        let small = img.thumbnail(size, size);
        let jpeg = crate::media::encode_jpeg(&small, 82).map_err(|e| e.message)?;
        let info = self.reference_info()?;
        let style = match &info.style {
            Some(a) => format!(
                "\nThis reference is a library photo edited in the app with these light and color settings: {}. \
                 compare_to_reference copies them and adapts only exposure and white balance to each photo.",
                look::compact(a)
            ),
            None => String::new(),
        };
        Ok(ToolOutput {
            content: vec![
                json!({ "type": "image", "data": base64(&jpeg), "mimeType": "image/jpeg" }),
                json!({ "type": "text", "text": format!("Reference image “{name}”, {}×{} px shown.\nMeasured look: {}{style}", small.width(), small.height(), look::describe(&info.look)) }),
            ],
            is_error: false,
        })
    }

    fn compare_to_reference(&self, args: &Value) -> Result<ToolOutput, String> {
        let id = str_arg(args, "photo_id").ok_or("photo_id is required")?;
        let RefInfo { look: reference, name, style } = self.reference_info()?;
        let current = edit::state(&self.app, id).map_err(|e| e.message)?.current;
        // คิดจากรูปหลังตัด/หมุนแต่ก่อนปรับแสงสี (รูปคู่ RAW: จากไฟล์ RAW): ค่าที่เสนอเป็นค่าจริง เรียกซ้ำได้คำตอบเดิม (ไม่สะสม)
        let (base, profile) = edit::render_base(&self.app, id, &current, 256).map_err(|e| e.message)?;
        let s = look::suggest(&base, &current.adjust, &reference, style.as_ref(), profile);
        let (gap_now, gap_after) = (look::distance(&s.now, &reference), look::distance(&s.after, &reference));
        let mut notes = String::new();
        if s.copied {
            notes.push_str(
                "\nThe reference was edited in the app, so the suggestion is its light and color settings (replacing this photo's own) \
                 with exposure and white balance adapted to this photo.",
            );
        } else {
            notes.push_str(
                "\nContrast and saturation are matched from measured numbers, which depend on the subject (a colorful subject gets \
                 less saturation, a plain one more) — follow the reference's style by eye when they disagree.",
            );
        }
        if !s.white_balance {
            notes.push_str(
                "\nWhite balance was not measured: this photo has too few truly gray areas (white/gray walls, white cloth) to read \
                 it from — judge warmth and tint by eye.",
            );
        }
        if gap_after >= gap_now - 0.5 {
            notes.push_str(
                "\nThe suggestion would not bring this photo closer than it is now; keep the current values.",
            );
        }
        Ok(ToolOutput::text(format!(
            "Reference “{name}”: {}\nThis photo as it looks now: {}\nWith the suggested adjust it would measure: {}\n\
             Distance to the reference (lower is closer): now {gap_now:.1}, with the suggestion {gap_after:.1}.{notes}\n\
             The suggestion is computed from this photo before these values are applied, so asking again after applying it returns \
             the same values — use the distance to check, not to step further.\n\
             Suggested adjust for edit_photo (absolute values for this photo; a starting point — judge by eye and refine): {}",
            look::describe(&reference),
            look::describe(&s.now),
            look::describe(&s.after),
            look::patch(&s)
        )))
    }
}

/// base64 มาตรฐาน (มี padding) สำหรับภาพที่ส่งให้ AI
fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n =
            (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn brush_points_are_counted_not_sent_to_the_ai() {
        let stroke = |erase| crate::brush::Stroke {
            erase,
            radius: 0.05,
            feather: 50.0,
            flow: 100.0,
            points: vec![[0.5, 0.5]; 500],
        };
        let mask = crate::masks::Mask {
            id: "b".into(),
            area: crate::masks::Area::Brush {},
            adjust: Default::default(),
            amount: 100.0,
            invert: false,
            strokes: vec![stroke(false), stroke(true), stroke(false)],
        };
        let plain = settings_text(&EditSettings {
            masks: vec![crate::masks::Mask { strokes: vec![], ..mask.clone() }],
            ..Default::default()
        })
        .len();
        let text = settings_text(&EditSettings { masks: vec![mask], ..Default::default() });
        assert!(text.contains("3 brush strokes (1 erasing)"), "{text}");
        // ยาวขึ้นแค่ข้อความบอกจำนวน ไม่ใช่ 1,500 จุด
        assert!(text.len() < plain + 60, "{} ตัวอักษร (ไม่มีเส้น {plain})", text.len());
    }

    #[test]
    fn merge_replaces_arrays_and_merges_objects() {
        let mut base = json!({ "adjust": { "exposure": 0.5, "lum": [1, 2], "grading": { "blending": 50, "balance": 0 } }, "rotate": 0 });
        merge(&mut base, &json!({ "adjust": { "lum": [9], "grading": { "balance": 20 } }, "rotate": 90 }));
        assert_eq!(
            base,
            json!({ "adjust": { "exposure": 0.5, "lum": [9], "grading": { "blending": 50, "balance": 20 } }, "rotate": 90 })
        );
    }
}
