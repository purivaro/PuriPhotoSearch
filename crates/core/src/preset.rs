//! preset ของการแต่งภาพ (DECISIONS ข้อ 20): ค่าแสงและสีที่บันทึกไว้ใช้ซ้ำ และนำเข้าจาก preset `.xmp` ของ Lightroom
//!
//! การนำเข้าอ่านเฉพาะค่าที่ตัวแต่งภาพของเราทำได้ (แสงพื้นฐาน Texture Clarity Dehaze ความสด/ความอิ่ม HSL เส้นโค้งโทน Parametric curve
//! สมดุลแสงขาว ขาวดำ Color Grading Vignette ความคม ลดนอยส์ และ Mask ตัวคน — DECISIONS ข้อ 40, 48) ที่เหลือ (Profile, Mask แบบอื่น, Denoise แบบ AI …)
//! บันทึกเป็นรายการ "นำเข้าไม่ได้" ให้ผู้ใช้เห็นตามจริง
//! ผลจึงใกล้เคียงกับ Lightroom ไม่ใช่เท่ากันทุกพิกเซล — สูตรของ Adobe ไม่เปิดเผย

use crate::adjust::{Adjust, Grading, Vignette, Wheel};
use crate::error::{AppError, Result};
use crate::masks::{Area, Mask};
use crate::{util, App};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::Path;

const MAX_NAME: usize = 80;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub adjust: Adjust,
    /// Mask ตัวคนของ preset (ใช้ preset = เพิ่ม Mask เหล่านี้ให้รูป แทนอันที่รหัสเดียวกัน)
    pub masks: Vec<Mask>,
    /// user | lightroom
    pub source: String,
    /// ส่วนของ preset ที่นำเข้าไม่ได้
    pub unsupported: Vec<String>,
    /// ตัวโปรด: ใช้กับ “แต่งให้เลย” (DECISIONS ข้อ 79) — มีได้ตัวเดียว
    pub favorite: bool,
}

/// รหัสของ preset ตัวโปรดใน `ui_preferences`
const FAVORITE_KEY: &str = "favorite_preset";

/// preset ตัวโปรด (None = ยังไม่ได้เลือก หรือถูกลบไปแล้ว)
pub fn favorite(conn: &Connection) -> Result<Option<Preset>> {
    Ok(list(conn)?.into_iter().find(|p| p.favorite))
}

/// ตั้ง preset ตัวโปรด (None = ไม่มีตัวโปรด)
pub fn set_favorite(app: &App, id: Option<&str>) -> Result<Vec<Preset>> {
    let conn = app.db();
    match id {
        None => {
            conn.execute("DELETE FROM ui_preferences WHERE key = ?1", [FAVORITE_KEY])?;
        }
        Some(id) => {
            let saved = conn.execute(
                "INSERT INTO ui_preferences(key, value) SELECT ?1, id FROM edit_presets WHERE id = ?2
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![FAVORITE_KEY, id],
            )?;
            if saved == 0 {
                return Err(AppError::not_found("preset"));
            }
        }
    }
    list(&conn)
}

pub fn list(conn: &Connection) -> Result<Vec<Preset>> {
    let favorite: Option<String> =
        conn.query_row("SELECT value FROM ui_preferences WHERE key = ?1", [FAVORITE_KEY], |r| r.get(0)).optional()?;
    let rows: Vec<(String, String, String, String, String, String)> = conn
        .prepare(
            "SELECT id, name, adjust, source, unsupported, masks FROM edit_presets ORDER BY name COLLATE NOCASE, created_at",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(|(id, name, adjust, source, unsupported, masks)| {
            Ok(Preset {
                favorite: favorite.as_deref() == Some(id.as_str()),
                id,
                name,
                adjust: serde_json::from_str(&adjust)?,
                masks: serde_json::from_str(&masks).unwrap_or_default(),
                source,
                unsupported: serde_json::from_str(&unsupported).unwrap_or_default(),
            })
        })
        .collect()
}

fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::invalid("ตั้งชื่อ preset ก่อนบันทึก"));
    }
    Ok(name.chars().take(MAX_NAME).collect())
}

fn insert(
    app: &App,
    name: &str,
    adjust: &Adjust,
    masks: &[Mask],
    source: &str,
    unsupported: &[String],
) -> Result<Preset> {
    adjust.validate()?;
    // preset เก็บทุก Mask ยกเว้น Mask ใบหน้า (ผูกกับใบหน้าของรูปนั้น)
    let masks: Vec<Mask> = masks
        .iter()
        .filter(|m| !matches!(m.area, Area::Faces { .. }) && m.is_active())
        .map(|m| m.on_faces(&[]))
        .collect();
    crate::masks::validate(&masks)?;
    if adjust.is_neutral() && masks.is_empty() {
        return Err(AppError::invalid("preset นี้ไม่ได้ปรับแสงหรือสีเลย"));
    }
    let preset = Preset {
        id: util::new_id(),
        name: clean_name(name)?,
        adjust: adjust.clone(),
        masks,
        source: source.into(),
        unsupported: unsupported.to_vec(),
        favorite: false,
    };
    app.db().execute(
        "INSERT INTO edit_presets(id, name, adjust, source, unsupported, masks, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            preset.id,
            preset.name,
            serde_json::to_string(&preset.adjust)?,
            preset.source,
            serde_json::to_string(&preset.unsupported)?,
            serde_json::to_string(&preset.masks)?,
            util::now()
        ],
    )?;
    Ok(preset)
}

/// บันทึกค่าแสงและสีที่ปรับไว้เป็น preset (รวม Mask ตัวคนที่มีผล)
pub fn save(app: &App, name: &str, adjust: &Adjust, masks: &[Mask]) -> Result<Preset> {
    insert(app, name, adjust, masks, "user", &[])
}

pub fn rename(app: &App, id: &str, name: &str) -> Result<Vec<Preset>> {
    let name = clean_name(name)?;
    if app.db().execute("UPDATE edit_presets SET name = ?2 WHERE id = ?1", params![id, name])? == 0 {
        return Err(AppError::not_found("preset"));
    }
    list(&app.db())
}

/// ลบ preset — รูปที่ใช้ preset นี้ไปแล้วไม่เปลี่ยน (เก็บค่าที่แต่งไว้กับรูปเอง)
pub fn delete(app: &App, id: &str) -> Result<Vec<Preset>> {
    if app.db().execute("DELETE FROM edit_presets WHERE id = ?1", [id])? == 0 {
        return Err(AppError::not_found("preset"));
    }
    list(&app.db())
}

/// นำเข้า preset `.xmp` ของ Lightroom / Camera Raw — ไฟล์ต้นทางไม่ถูกแตะ
pub fn import_lightroom(app: &App, path: &str) -> Result<Preset> {
    let path = Path::new(path);
    let meta = std::fs::metadata(path).map_err(|_| AppError::new("SOURCE_UNAVAILABLE", "ไม่พบไฟล์ที่เลือก"))?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return Err(AppError::new("UNSUPPORTED_FORMAT", "ไฟล์นี้ไม่ใช่ preset .xmp ของ Lightroom"));
    }
    let text = std::fs::read_to_string(path).map_err(|_| AppError::new("UNSUPPORTED_FORMAT", "อ่านไฟล์ preset ไม่ได้"))?;
    let parsed = parse_lightroom(&text)?;
    let fallback = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Lightroom".into());
    insert(
        app,
        parsed.name.as_deref().unwrap_or(&fallback),
        &parsed.adjust,
        &parsed.masks,
        "lightroom",
        &parsed.unsupported,
    )
}

pub struct Parsed {
    pub name: Option<String>,
    pub adjust: Adjust,
    /// Mask ที่ทำตามได้ (ตัวคน)
    pub masks: Vec<crate::masks::Mask>,
    pub unsupported: Vec<String>,
}

/// ค่าของ `crs:Key="…"` ตัวแรกในไฟล์ (ค่าหลักของ preset อยู่ก่อนส่วน Mask/Look เสมอ)
fn attr<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("crs:{key}=\"");
    let mut from = 0;
    while let Some(i) = text[from..].find(&needle) {
        let at = from + i;
        // ต้องเป็นชื่อเต็ม (คั่นด้วยช่องว่าง) ไม่ใช่ท้ายของชื่ออื่น
        if at == 0 || text.as_bytes()[at - 1].is_ascii_whitespace() {
            let start = at + needle.len();
            let end = text[start..].find('"')? + start;
            return Some(&text[start..end]);
        }
        from = at + needle.len();
    }
    None
}

fn num(text: &str, key: &str) -> Option<f64> {
    attr(text, key).and_then(|v| v.trim().trim_start_matches('+').parse::<f64>().ok())
}

/// ข้อความใน `<rdf:li>` ตัวแรกของ element `<crs:Key>`
fn first_li(text: &str, key: &str) -> Option<String> {
    let block = element(text, key)?;
    let li = block.find("<rdf:li")?;
    let open = block[li..].find('>')? + li + 1;
    let close = block[open..].find("</rdf:li>")? + open;
    Some(block[open..close].trim().to_string())
}

fn element<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let open = format!("<crs:{key}>");
    let close = format!("</crs:{key}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    Some(&text[start..end])
}

/// จุดของเส้นโค้ง `<crs:ToneCurvePV2012…>` ("x, y" ต่อบรรทัด) — เส้นตรงหรืออ่านไม่ได้ = ว่าง
fn curve(text: &str, key: &str) -> Vec<[f64; 2]> {
    let Some(block) = element(text, key) else { return vec![] };
    let mut points: Vec<[f64; 2]> = block
        .split("<rdf:li>")
        .skip(1)
        .filter_map(|part| {
            let value = part.split("</rdf:li>").next()?;
            let (x, y) = value.split_once(',')?;
            Some([x.trim().parse::<f64>().ok()?.clamp(0.0, 255.0), y.trim().parse::<f64>().ok()?.clamp(0.0, 255.0)])
        })
        .collect();
    points.sort_by(|a, b| a[0].total_cmp(&b[0]));
    points.dedup_by(|a, b| a[0] == b[0]);
    if points.len() < 2 || points.iter().all(|p| p[0] == p[1]) {
        return vec![];
    }
    points.truncate(32);
    points
}

/// ชื่อในรายการ "ทำตามไม่ได้" เมื่อ Lightroom ใช้ Denoise แบบ AI — รูปคู่ RAW แทนด้วยแถบลดนอยส์ (`pair::Lightroom::from_xmp` · DECISIONS ข้อ 51)
pub(crate) const AI_DENOISE: &str = "Denoise (AI)";

/// แปลง preset `.xmp` ของ Lightroom เป็นค่าแสงและสีของเรา
pub fn parse_lightroom(text: &str) -> Result<Parsed> {
    if !text.contains("crs:") {
        return Err(AppError::new("UNSUPPORTED_FORMAT", "ไฟล์นี้ไม่ใช่ preset .xmp ของ Lightroom"));
    }
    let mut a = Adjust::default();
    let mut unsupported = Vec::new();
    let clamp = |v: f64| v.clamp(-100.0, 100.0);
    a.exposure = num(text, "Exposure2012").unwrap_or(0.0).clamp(-3.0, 3.0);
    for (field, key) in [
        (&mut a.contrast, "Contrast2012"),
        (&mut a.highlights, "Highlights2012"),
        (&mut a.shadows, "Shadows2012"),
        (&mut a.whites, "Whites2012"),
        (&mut a.blacks, "Blacks2012"),
        (&mut a.vibrance, "Vibrance"),
        (&mut a.saturation, "Saturation"),
        (&mut a.texture, "Texture"),
        (&mut a.clarity, "Clarity2012"),
        (&mut a.dehaze, "Dehaze"),
    ] {
        *field = clamp(num(text, key).unwrap_or(0.0));
    }
    // สมดุลแสงขาว: preset ของ JPEG เก็บแบบเพิ่ม/ลด · แบบ Kelvin (ของ RAW) แปลงโดยประมาณ · "As Shot" = ไม่ปรับ
    if let Some(t) = num(text, "IncrementalTemperature") {
        a.temperature = clamp(t);
        a.tint = clamp(num(text, "IncrementalTint").unwrap_or(0.0) * 0.67);
    } else if attr(text, "WhiteBalance").is_some_and(|wb| wb != "As Shot") {
        if let Some(k) = num(text, "Temperature") {
            a.temperature = clamp((k - 5500.0) / 30.0);
            a.tint = clamp(num(text, "Tint").unwrap_or(0.0) * 0.67);
            unsupported.push(format!("อุณหภูมิสี {k:.0}K (แปลงโดยประมาณ)"));
        }
    }
    const COLORS: [&str; 8] = ["Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta"];
    for (i, color) in COLORS.iter().enumerate() {
        a.hue[i] = clamp(num(text, &format!("HueAdjustment{color}")).unwrap_or(0.0));
        a.sat[i] = clamp(num(text, &format!("SaturationAdjustment{color}")).unwrap_or(0.0));
        a.lum[i] = clamp(num(text, &format!("LuminanceAdjustment{color}")).unwrap_or(0.0));
    }
    a.parametric = ["ParametricShadows", "ParametricDarks", "ParametricLights", "ParametricHighlights"]
        .map(|k| clamp(num(text, k).unwrap_or(0.0)));
    let splits = ["ParametricShadowSplit", "ParametricMidtoneSplit", "ParametricHighlightSplit"].map(|k| num(text, k));
    if let [Some(s0), Some(s1), Some(s2)] = splits {
        if (s0, s1, s2) != (25.0, 50.0, 75.0) && s0 < s1 && s1 < s2 {
            a.parametric_split = Some([s0, s1, s2].map(|v| v.clamp(0.0, 100.0)));
        }
    }
    a.curve = curve(text, "ToneCurvePV2012");
    a.curve_red = curve(text, "ToneCurvePV2012Red");
    a.curve_green = curve(text, "ToneCurvePV2012Green");
    a.curve_blue = curve(text, "ToneCurvePV2012Blue");
    if attr(text, "ConvertToGrayscale").is_some_and(|v| v.eq_ignore_ascii_case("true")) {
        a.saturation = -100.0;
    }
    // Color Grading (Lightroom 10 ขึ้นไป ใช้ชื่อเดิมของ Split Toning สำหรับสีของเงา/ส่วนสว่างและ Balance)
    let wheel = |hue: &str, sat: &str, lum: Option<&str>| Wheel {
        hue: num(text, hue).unwrap_or(0.0).rem_euclid(360.0),
        sat: num(text, sat).unwrap_or(0.0).clamp(0.0, 100.0),
        lum: lum.and_then(|k| num(text, k)).unwrap_or(0.0).clamp(-100.0, 100.0),
    };
    a.grading = Grading {
        shadows: wheel("SplitToningShadowHue", "SplitToningShadowSaturation", Some("ColorGradeShadowLum")),
        midtones: wheel("ColorGradeMidtoneHue", "ColorGradeMidtoneSat", Some("ColorGradeMidtoneLum")),
        highlights: wheel("SplitToningHighlightHue", "SplitToningHighlightSaturation", Some("ColorGradeHighlightLum")),
        global: wheel("ColorGradeGlobalHue", "ColorGradeGlobalSat", Some("ColorGradeGlobalLum")),
        blending: num(text, "ColorGradeBlending").unwrap_or(50.0).clamp(0.0, 100.0),
        balance: clamp(num(text, "SplitToningBalance").unwrap_or(0.0)),
    };
    // ความคม (DECISIONS ข้อ 36): ค่าเดียวกับ Lightroom
    if let Some(amount) = num(text, "Sharpness").filter(|v| *v > 0.0) {
        a.sharpen = crate::adjust::Sharpen {
            amount: amount.clamp(0.0, 150.0),
            radius: num(text, "SharpenRadius").unwrap_or(1.0).clamp(0.5, 3.0),
            detail: num(text, "SharpenDetail").unwrap_or(25.0).clamp(0.0, 100.0),
            masking: num(text, "SharpenEdgeMasking").unwrap_or(0.0).clamp(0.0, 100.0),
        };
    }
    // ลดนอยส์ (DECISIONS ข้อ 48): ความสว่าง รายละเอียด และสี ค่าเดียวกับ Lightroom
    let noise = |key: &str| num(text, key).unwrap_or(0.0).clamp(0.0, 100.0);
    let (luminance, color) = (noise("LuminanceSmoothing"), noise("ColorNoiseReduction"));
    if luminance > 0.0 || color > 0.0 {
        a.denoise = crate::adjust::Denoise {
            luminance,
            detail: num(text, "LuminanceNoiseReductionDetail").unwrap_or(50.0).clamp(0.0, 100.0),
            color,
        };
    }
    if let Some(amount) = num(text, "PostCropVignetteAmount").filter(|v| *v != 0.0) {
        a.vignette = Vignette {
            amount: clamp(amount),
            midpoint: num(text, "PostCropVignetteMidpoint").unwrap_or(50.0).clamp(0.0, 100.0),
            feather: num(text, "PostCropVignetteFeather").unwrap_or(50.0).clamp(0.0, 100.0),
            roundness: clamp(num(text, "PostCropVignetteRoundness").unwrap_or(0.0)),
        };
    }

    // ส่วนที่ทำตามไม่ได้: บอกเฉพาะที่ preset ตั้งค่าไว้จริง
    if let Some(look) = element(text, "Look").and_then(|block| attr(block, "Name")) {
        if !matches!(look, "Adobe Color" | "Adobe Standard") {
            unsupported.push(format!("Profile “{look}”"));
        }
    }
    if let Some(v) = num(text, "GrainAmount").filter(|v| *v != 0.0) {
        unsupported.push(format!("Grain {v}"));
    }
    // แถบย่อยของลดนอยส์ที่ไม่มีในแอป: บอกเมื่อใช้อยู่และตั้งต่างจากค่าตั้งต้นของ Lightroom
    for (on, key, label, default) in [
        (luminance > 0.0, "LuminanceNoiseReductionContrast", "ลดนอยส์: Contrast", 0.0),
        (color > 0.0, "ColorNoiseReductionDetail", "ลดนอยส์สี: Detail", 50.0),
        (color > 0.0, "ColorNoiseReductionSmoothness", "ลดนอยส์สี: Smoothness", 50.0),
    ] {
        if let Some(v) = num(text, key).filter(|v| on && *v != default) {
            unsupported.push(format!("{label} {v}"));
        }
    }
    if attr(text, "LensProfileEnable") == Some("1") {
        unsupported.push("แก้เลนส์ (Lens Corrections)".into());
    }
    // ฟิลเตอร์ AI ของ Lightroom (Denoise / Raw Details / Super Resolution)
    if text.contains("<crs:Filters>") {
        unsupported.push(if text.contains("Filter/Title/Denoise") { AI_DENOISE } else { "Enhance (AI)" }.into());
    }
    // Mask: ตัวคน (Select Subject) ทำได้ (DECISIONS ข้อ 40) ที่เหลือบอกชื่อไว้
    let (masks, skipped) = lightroom_masks(text);
    unsupported.extend(skipped);

    Ok(Parsed { name: first_li(text, "Name"), adjust: a, masks, unsupported })
}

/// ค่าของ Mask ใน XMP (−1 ถึง 1) → ค่าของเรา: (ชื่อใน xmp, ตัวคูณ)
const LOCAL_SLIDERS: [(&str, f64); 12] = [
    // Lightroom เก็บค่าแสงของ Mask เป็นสัดส่วนของช่วง ±4 stop (ค่าอื่น ×100 เหมือน Texture/Clarity ที่ตรวจกับ preset จริงแล้ว)
    ("LocalExposure2012", 4.0),
    ("LocalContrast2012", 100.0),
    ("LocalHighlights2012", 100.0),
    ("LocalShadows2012", 100.0),
    ("LocalWhites2012", 100.0),
    ("LocalBlacks2012", 100.0),
    ("LocalTexture", 100.0),
    ("LocalClarity2012", 100.0),
    ("LocalDehaze", 100.0),
    ("LocalSaturation", 100.0),
    ("LocalTemperature", 100.0),
    ("LocalTint", 100.0),
];

/// ค่าของ Mask ที่ยังทำตามไม่ได้ (บอกผู้ใช้เมื่อตั้งไว้)
const LOCAL_UNSUPPORTED: [(&str, &str); 7] = [
    ("LocalSharpness", "ความคม"),
    ("LocalLuminanceNoise", "ลดนอยส์"),
    ("LocalMoire", "Moiré"),
    ("LocalDefringe", "Defringe"),
    ("LocalHue", "Hue"),
    ("LocalGrain", "Grain"),
    ("LocalToningSaturation", "ทาสี (Color)"),
];

/// Mask ของ Lightroom (`<crs:MaskGroupBasedCorrections>`) ที่ทำตามได้ + รายการที่ทำตามไม่ได้
/// — ทำได้เฉพาะ Mask ที่เป็น "Select Subject" อย่างเดียว (Mask/Image ชนิดย่อย 1) · Mask ที่ปิดไว้ใน Lightroom ข้าม
pub(crate) fn lightroom_masks(text: &str) -> (Vec<crate::masks::Mask>, Vec<String>) {
    let (mut masks, mut skipped) = (Vec::new(), Vec::new());
    let Some(block) = element(text, "MaskGroupBasedCorrections") else { return (masks, skipped) };
    // ลำดับใน XMP: Description ของการปรับ ตามด้วย Description ของบริเวณที่ประกอบกันเป็นการปรับนั้น
    let mut corrections: Vec<(&str, Vec<&str>)> = Vec::new();
    // ค่าอยู่ใน attribute ของ `<rdf:Description …>` หรือของ `<rdf:li …/>` เอง (Lightroom Classic เขียนบริเวณแบบหลัง)
    for part in block.split('<').skip(1) {
        let tag = &part[..part.find('>').unwrap_or(part.len())];
        if !(tag.starts_with("rdf:Description") || tag.starts_with("rdf:li")) || !tag.contains("crs:") {
            continue;
        }
        if attr(tag, "What").is_some_and(|w| w.starts_with("Mask/")) {
            if let Some((_, areas)) = corrections.last_mut() {
                areas.push(tag);
            }
        } else {
            corrections.push((tag, Vec::new()));
        }
    }
    for (i, (head, areas)) in corrections.into_iter().enumerate() {
        if attr(head, "CorrectionActive") == Some("false") {
            continue;
        }
        let name = attr(head, "CorrectionName").unwrap_or("Mask").to_string();
        let Some((area, invert)) = lightroom_area(&areas) else {
            skipped.push(format!("Mask “{name}”"));
            continue;
        };
        let mut adjust = Adjust::default();
        for (key, scale) in LOCAL_SLIDERS {
            let value = num(head, key).unwrap_or(0.0) * scale;
            let field = match key {
                "LocalExposure2012" => {
                    adjust.exposure = value.clamp(-3.0, 3.0);
                    continue;
                }
                "LocalContrast2012" => &mut adjust.contrast,
                "LocalHighlights2012" => &mut adjust.highlights,
                "LocalShadows2012" => &mut adjust.shadows,
                "LocalWhites2012" => &mut adjust.whites,
                "LocalBlacks2012" => &mut adjust.blacks,
                "LocalTexture" => &mut adjust.texture,
                "LocalClarity2012" => &mut adjust.clarity,
                "LocalDehaze" => &mut adjust.dehaze,
                "LocalSaturation" => &mut adjust.saturation,
                "LocalTemperature" => &mut adjust.temperature,
                _ => &mut adjust.tint,
            };
            *field = value.clamp(-100.0, 100.0);
        }
        let missing: Vec<&str> = LOCAL_UNSUPPORTED
            .iter()
            .filter(|(key, _)| num(head, key).is_some_and(|v| v != 0.0))
            .map(|(_, l)| *l)
            .collect();
        if !missing.is_empty() {
            skipped.push(format!("Mask “{name}”: {}", missing.join(", ")));
        }
        let id = attr(head, "CorrectionSyncID").map_or_else(|| format!("lr-{i}"), |sync| format!("lr-{sync}"));
        masks.push(crate::masks::Mask {
            id: id.chars().take(64).collect(),
            area,
            adjust,
            amount: (num(head, "CorrectionAmount").unwrap_or(1.0) * 100.0).clamp(0.0, 100.0),
            invert,
            strokes: vec![],
        });
    }
    masks.truncate(crate::masks::MAX_MASKS);
    (masks, skipped)
}

/// บริเวณของ Mask หนึ่งอันของ Lightroom ที่แอปทำได้ (บริเวณ, กลับด้าน) — None = ทำไม่ได้
/// · Select Subject (`Mask/Image` ชนิดย่อย 1) · Select Background (ชนิดย่อย 0 หมวด 22 = ตัวคนกลับด้าน) ·
/// Select People เฉพาะผม ผิวหน้า ผิวตัว เสื้อผ้า (ชนิดย่อย 3 หมวด 5 2 4 11 — หลายส่วนในอันเดียว = รวมกัน · ทุกคนในรูป) ·
/// · Linear Gradient (`Mask/Gradient` จุด Full/Zero) · Radial Gradient (`Mask/CircularGradient` กรอบ Top/Left/Bottom/Right
/// มุม ขอบนุ่ม — DECISIONS ข้อ 45) · ส่วนที่ปิดไว้ ไม่เต็มแรง หรือหักลบกัน = ทำไม่ได้
fn lightroom_area(areas: &[&str]) -> Option<(crate::masks::Area, bool)> {
    use crate::masks::Area;
    use crate::parts::Part;
    let on = |a: &str| {
        attr(a, "MaskActive") != Some("false")
            && num(a, "MaskValue").is_none_or(|v| v == 1.0)
            && num(a, "MaskBlendMode").is_none_or(|v| v == 0.0)
    };
    if let [a] = areas {
        let flip = attr(a, "MaskInverted") == Some("true");
        match attr(a, "What") {
            Some("Mask/Gradient") if on(a) => {
                let point = |x: &str, y: &str| Some([num(a, x)?, num(a, y)?]);
                let (full, zero) = (point("FullX", "FullY")?, point("ZeroX", "ZeroY")?);
                let apart = (full[0] - zero[0]).abs() + (full[1] - zero[1]).abs() > 1e-4;
                return apart.then_some((Area::Linear { full, zero }, flip));
            }
            Some("Mask/CircularGradient") if on(a) => {
                // รูปร่างแบบสี่เหลี่ยมมน (Roundness) และจุดกึ่งกลางของขอบนุ่ม (Midpoint) ที่ไม่ใช่ค่าตั้งต้น ยังทำไม่ได้
                if num(a, "Roundness").unwrap_or(0.0) != 0.0 || num(a, "Midpoint").unwrap_or(50.0) != 50.0 {
                    return None;
                }
                let (top, left, bottom, right) = (num(a, "Top")?, num(a, "Left")?, num(a, "Bottom")?, num(a, "Right")?);
                let radius = [((right - left) / 2.0).abs(), ((bottom - top) / 2.0).abs()];
                if radius.iter().any(|r| !(1e-4..=4.0).contains(r)) {
                    return None;
                }
                // Version 2 (ที่ Lightroom เขียนให้วงกลมปกติ): Flipped = ปรับข้างใน · ไม่มี Version = ข้างในเสมอ และขอบนุ่มครึ่งเดียว
                let versioned = attr(a, "Version").is_some();
                let inside = !versioned || attr(a, "Flipped") == Some("true");
                let feather = num(a, "Feather").unwrap_or(50.0) * if versioned { 1.0 } else { 0.5 };
                let area = Area::Radial {
                    center: [(left + right) / 2.0, (top + bottom) / 2.0],
                    radius,
                    // มุมของ Lightroom หมุนทางตรงข้าม
                    angle: (-num(a, "Angle").unwrap_or(0.0)).clamp(-360.0, 360.0),
                    feather: feather.clamp(0.0, 100.0),
                };
                return Some((area, flip == inside));
            }
            _ => {}
        }
    }
    let plain = |a: &&str| {
        attr(a, "What") == Some("Mask/Image")
            && attr(a, "MaskActive") != Some("false")
            && num(a, "MaskValue").is_none_or(|v| v == 1.0)
            && num(a, "MaskBlendMode").is_none_or(|v| v == 0.0)
    };
    if areas.is_empty() || !areas.iter().all(plain) {
        return None;
    }
    let inverted = |a: &str| attr(a, "MaskInverted") == Some("true");
    fn sub(a: &str) -> Option<&str> {
        attr(a, "MaskSubType")
    }
    fn cat(a: &str) -> Option<&str> {
        attr(a, "MaskSubCategoryID")
    }
    match areas {
        [a] if sub(a) == Some("1") => return Some((Area::Subject { map: None }, inverted(a))),
        // Select Sky (DECISIONS ข้อ 44)
        [a] if sub(a) == Some("2") => return Some((Area::Sky { map: None }, inverted(a))),
        [a] if sub(a) == Some("0") && cat(a) == Some("22") => return Some((Area::Subject { map: None }, !inverted(a))),
        _ => {}
    }
    // ส่วนของคน: ทุกส่วนต้องเป็นส่วนที่ทำได้และไม่กลับด้าน
    let mut parts = Vec::new();
    for a in areas {
        let part = match (sub(a), cat(a)) {
            (Some("3"), Some("5")) => Part::Hair,
            (Some("3"), Some("2")) => Part::FaceSkin,
            (Some("3"), Some("4")) => Part::BodySkin,
            (Some("3"), Some("11")) => Part::Clothes,
            _ => return None,
        };
        if inverted(a) {
            return None;
        }
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    Some((Area::People { parts, map: None }, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ย่อจากโครงของ preset จริงที่ส่งออกจาก Lightroom Classic (ค่าแบบ "more white skin")
    const LIGHTROOM: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
   crs:PresetType="Normal"
   crs:WhiteBalance="As Shot"
   crs:Exposure2012="+0.25"
   crs:Contrast2012="-8"
   crs:Highlights2012="-12"
   crs:Shadows2012="+11"
   crs:Whites2012="+21"
   crs:Blacks2012="+23"
   crs:Texture="-21"
   crs:Clarity2012="-7"
   crs:Dehaze="0"
   crs:Vibrance="+14"
   crs:Saturation="+13"
   crs:ParametricShadows="-5"
   crs:ParametricDarks="+4"
   crs:ParametricLights="+12"
   crs:ParametricHighlights="0"
   crs:ParametricShadowSplit="25"
   crs:ParametricMidtoneSplit="50"
   crs:ParametricHighlightSplit="75"
   crs:Sharpness="0"
   crs:LuminanceSmoothing="11"
   crs:HueAdjustmentOrange="+3"
   crs:SaturationAdjustmentRed="+32"
   crs:SaturationAdjustmentGreen="-33"
   crs:LuminanceAdjustmentOrange="+42"
   crs:SplitToningShadowHue="220"
   crs:SplitToningShadowSaturation="12"
   crs:ColorGradeMidtoneHue="40"
   crs:ColorGradeMidtoneSat="8"
   crs:ColorGradeBlending="70"
   crs:SplitToningBalance="-15"
   crs:PostCropVignetteAmount="-18"
   crs:PostCropVignetteMidpoint="35"
   crs:LocalExposure2012="0">
   <crs:Name>
    <rdf:Alt>
     <rdf:li xml:lang="x-default">more white skin 85</rdf:li>
    </rdf:Alt>
   </crs:Name>
   <crs:Look>
    <rdf:Description crs:Name="Adobe Portrait" crs:Amount="1"/>
   </crs:Look>
   <crs:ToneCurvePV2012>
    <rdf:Seq>
     <rdf:li>2, 11</rdf:li>
     <rdf:li>60, 60</rdf:li>
     <rdf:li>138, 145</rdf:li>
     <rdf:li>255, 255</rdf:li>
    </rdf:Seq>
   </crs:ToneCurvePV2012>
   <crs:ToneCurvePV2012Red>
    <rdf:Seq>
     <rdf:li>0, 0</rdf:li>
     <rdf:li>255, 255</rdf:li>
    </rdf:Seq>
   </crs:ToneCurvePV2012Red>
   <crs:MaskGroupBasedCorrections>
    <rdf:Seq><rdf:li><rdf:Description crs:What="Correction" crs:CorrectionName="Smoothen Face" crs:LocalExposure2012="0"/></rdf:li></rdf:Seq>
   </crs:MaskGroupBasedCorrections>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

    #[test]
    fn reads_what_we_can_and_lists_what_we_cannot() {
        let p = parse_lightroom(LIGHTROOM).unwrap();
        let a = &p.adjust;
        assert_eq!(p.name.as_deref(), Some("more white skin 85"));
        assert_eq!(
            (a.exposure, a.contrast, a.highlights, a.shadows, a.whites, a.blacks),
            (0.25, -8.0, -12.0, 11.0, 21.0, 23.0)
        );
        assert_eq!((a.vibrance, a.saturation, a.temperature), (14.0, 13.0, 0.0), "As Shot = ไม่ปรับสมดุลแสงขาว");
        assert_eq!((a.texture, a.clarity, a.dehaze), (-21.0, -7.0, 0.0));
        assert_eq!((a.hue[1], a.sat[0], a.sat[3], a.lum[1]), (3.0, 32.0, -33.0, 42.0));
        assert_eq!(a.parametric, [-5.0, 4.0, 12.0, 0.0]);
        assert_eq!(a.parametric_split, None, "จุดแบ่งค่าเริ่มต้น");
        assert_eq!(a.curve, vec![[2.0, 11.0], [60.0, 60.0], [138.0, 145.0], [255.0, 255.0]]);
        assert!(a.curve_red.is_empty(), "เส้นตรง = ไม่ปรับ");
        assert_eq!((a.grading.shadows.hue, a.grading.shadows.sat, a.grading.midtones.sat), (220.0, 12.0, 8.0));
        assert_eq!((a.grading.blending, a.grading.balance), (70.0, -15.0));
        assert_eq!((a.vignette.amount, a.vignette.midpoint, a.vignette.feather), (-18.0, 35.0, 50.0));
        assert!(a.validate().is_ok());
        assert_eq!(a.denoise, crate::adjust::Denoise { luminance: 11.0, detail: 50.0, color: 0.0 });
        assert_eq!(p.unsupported, ["Profile “Adobe Portrait”", "Mask “Smoothen Face”"]);
    }

    #[test]
    fn noise_reduction_is_imported_and_the_sliders_we_lack_are_listed_when_they_matter() {
        // ค่าตั้งต้นของ Lightroom สำหรับ RAW: ลดนอยส์สี 25 (Detail 50, Smoothness 50) — นำเข้า ไม่มีอะไรต้องบอก
        let p = parse_lightroom(
            r#"<x crs:LuminanceSmoothing="0" crs:ColorNoiseReduction="25" crs:ColorNoiseReductionDetail="50" crs:ColorNoiseReductionSmoothness="50"/>"#,
        )
        .unwrap();
        assert_eq!(p.adjust.denoise, crate::adjust::Denoise { luminance: 0.0, detail: 50.0, color: 25.0 });
        assert!(p.unsupported.is_empty(), "{:?}", p.unsupported);
        // ตั้งเอง: ความสว่าง + รายละเอียด นำเข้า · แถบที่แอปไม่มีบอกไว้เมื่อไม่ใช่ค่าตั้งต้น
        let p = parse_lightroom(
            r#"<x crs:LuminanceSmoothing="40" crs:LuminanceNoiseReductionDetail="70" crs:LuminanceNoiseReductionContrast="20" crs:ColorNoiseReduction="300" crs:ColorNoiseReductionDetail="80" crs:ColorNoiseReductionSmoothness="50"/>"#,
        )
        .unwrap();
        assert_eq!(p.adjust.denoise, crate::adjust::Denoise { luminance: 40.0, detail: 70.0, color: 100.0 });
        assert_eq!(p.unsupported, ["ลดนอยส์: Contrast 20", "ลดนอยส์สี: Detail 80"]);
        assert!(p.adjust.validate().is_ok());
        // ไม่ได้ลดนอยส์: แถบย่อยที่ค้างค่าไว้ไม่มีผล ไม่ต้องบอก
        let p = parse_lightroom(r#"<x crs:LuminanceSmoothing="0" crs:ColorNoiseReduction="0" crs:LuminanceNoiseReductionContrast="20" crs:ColorNoiseReductionDetail="80"/>"#).unwrap();
        assert!(!p.adjust.denoise.is_active() && p.unsupported.is_empty());
        // Denoise แบบ AI ของ Lightroom ยังทำตามไม่ได้ — บอกไว้
        let p = parse_lightroom(
            r#"<x crs:LuminanceSmoothing="0"><crs:Filters><rdf:li>Filter/Title/Denoise</rdf:li></crs:Filters></x>"#,
        )
        .unwrap();
        assert_eq!(p.unsupported, ["Denoise (AI)"]);
    }

    #[test]
    fn sharpening_is_imported_with_lightroom_defaults_for_missing_values() {
        let p = parse_lightroom(r#"<x crs:Sharpness="40" crs:SharpenRadius="+1.0" crs:SharpenDetail="25"/>"#).unwrap();
        assert_eq!(p.adjust.sharpen, crate::adjust::Sharpen { amount: 40.0, radius: 1.0, detail: 25.0, masking: 0.0 });
        assert!(p.unsupported.is_empty(), "{:?}", p.unsupported);
        // ค่าเกินช่วงถูกหนีบ · Sharpness 0 = ไม่ทำ
        let big =
            parse_lightroom(r#"<x crs:Sharpness="200" crs:SharpenRadius="9" crs:SharpenEdgeMasking="70"/>"#).unwrap();
        assert_eq!(
            (big.adjust.sharpen.amount, big.adjust.sharpen.radius, big.adjust.sharpen.masking),
            (150.0, 3.0, 70.0)
        );
        assert!(!parse_lightroom(r#"<x crs:Sharpness="0"/>"#).unwrap().adjust.sharpen.is_active());
    }

    /// ค่าตั้งต้นของ RAW (DECISIONS ข้อ 50) = ค่าที่ Lightroom เขียนให้ RAW ที่ไม่ได้แตะแผง Detail
    /// (ค่าจริงจาก JPEG ที่ Lightroom ส่งออก: 40 / +1.0 / 25 / 0 และ 0 / 25 / 50 / 50)
    #[test]
    fn the_raw_start_equals_what_lightroom_writes_for_an_untouched_raw() {
        let p = parse_lightroom(
            r#"<x crs:Sharpness="40" crs:SharpenRadius="+1.0" crs:SharpenDetail="25" crs:SharpenEdgeMasking="0"
                 crs:LuminanceSmoothing="0" crs:ColorNoiseReduction="25" crs:ColorNoiseReductionDetail="50"
                 crs:ColorNoiseReductionSmoothness="50"/>"#,
        )
        .unwrap();
        assert!(p.unsupported.is_empty(), "{:?}", p.unsupported);
        let start = crate::raw::start_settings();
        assert_eq!(p.adjust, start.adjust);
        assert!(start.validate().is_ok() && !start.is_identity() && !start.from_raw);
        assert!(start.is_geometry_identity() && !start.has_masks());
    }

    /// โครงเดียวกับ Mask ที่ Lightroom Classic เขียนลง preset: การปรับหนึ่งชุด + บริเวณของมัน
    fn correction(name: &str, locals: &str, areas: &str) -> String {
        format!(
            r#"<rdf:li><rdf:Description crs:What="Correction" crs:CorrectionAmount="0.9" crs:CorrectionActive="true"
       crs:CorrectionName="{name}" crs:CorrectionSyncID="SYNC{name}" {locals}>
      <crs:CorrectionMasks><rdf:Seq>{areas}</rdf:Seq></crs:CorrectionMasks></rdf:Description></rdf:li>"#
        )
    }

    /// บริเวณแบบที่ Lightroom Classic เขียนจริง: attribute อยู่บน `<rdf:li …/>` เอง
    fn area(what: &str, extra: &str) -> String {
        format!(
            r#"<rdf:li
         crs:What="{what}" crs:MaskActive="true" crs:MaskBlendMode="0" crs:MaskInverted="false" crs:MaskValue="1" {extra}/>"#
        )
    }

    /// แบบห่อด้วย `<rdf:Description>` ก็อ่านได้
    fn wrapped_area(what: &str, extra: &str) -> String {
        format!(r#"<rdf:li><rdf:Description crs:What="{what}" crs:MaskActive="true" {extra}/></rdf:li>"#)
    }

    #[test]
    fn subject_masks_are_imported_and_other_masks_are_listed() {
        let subject = area("Mask/Image", r#"crs:MaskName="Subject 1" crs:MaskSubType="1""#);
        let sky = wrapped_area("Mask/Image", r#"crs:MaskName="Sky 1" crs:MaskSubType="2""#);
        let brush = area("Mask/Paint", "");
        let xmp = format!(
            r#"<x crs:Exposure2012="+0.30"><crs:MaskGroupBasedCorrections><rdf:Seq>{}{}{}{}{}</rdf:Seq></crs:MaskGroupBasedCorrections></x>"#,
            correction(
                "Mask 1",
                r#"crs:LocalTexture="-0.35" crs:LocalClarity2012="-0.15" crs:LocalSharpness="0""#,
                &subject
            ),
            correction("Sky", r#"crs:LocalDehaze="0.2""#, &sky),
            correction("Brush", r#"crs:LocalExposure2012="0.25""#, &brush),
            correction("Subject and sky", r#"crs:LocalTexture="-0.2""#, &format!("{subject}{sky}")),
            correction("Lit subject", r#"crs:LocalExposure2012="0.125" crs:LocalLuminanceNoise="0.3""#, &subject),
        );
        let p = parse_lightroom(&xmp).unwrap();
        assert_eq!(p.adjust.exposure, 0.3, "ค่าหลักไม่ปนกับค่าของ Mask");
        assert_eq!(p.masks.len(), 3, "{:?}", p.masks);
        let m = &p.masks[0];
        assert!(matches!(m.area, crate::masks::Area::Subject { map: None }));
        assert_eq!((m.id.as_str(), m.amount, m.invert), ("lr-SYNCMask 1", 90.0, false));
        assert!((m.adjust.texture + 35.0).abs() < 1e-9 && (m.adjust.clarity + 15.0).abs() < 1e-9);
        assert!(m.adjust.validate().is_ok());
        // Select Sky (DECISIONS ข้อ 44)
        assert!(matches!(p.masks[1].area, crate::masks::Area::Sky { map: None }) && !p.masks[1].invert);
        assert!((p.masks[1].adjust.dehaze - 20.0).abs() < 1e-9);
        assert!((p.masks[2].adjust.exposure - 0.5).abs() < 1e-9, "ค่าแสงของ Mask เป็นสัดส่วนของ ±4 stop");
        assert_eq!(p.unsupported, ["Mask “Brush”", "Mask “Subject and sky”", "Mask “Lit subject”: ลดนอยส์"]);
    }

    #[test]
    fn people_parts_and_background_masks_are_imported() {
        use crate::masks::Area;
        use crate::parts::Part;
        let part = |cat: &str, name: &str| {
            area("Mask/Image", &format!(r#"crs:MaskName="{name}" crs:MaskSubType="3" crs:MaskSubCategoryID="{cat}""#))
        };
        let background =
            area("Mask/Image", r#"crs:MaskName="Background 1" crs:MaskSubType="0" crs:MaskSubCategoryID="22""#);
        let xmp = format!(
            r#"<x crs:Exposure2012="0"><crs:MaskGroupBasedCorrections><rdf:Seq>{}{}{}{}</rdf:Seq></crs:MaskGroupBasedCorrections></x>"#,
            correction("Clothes", r#"crs:LocalSaturation="0.25" crs:LocalContrast2012="0.3""#, &part("11", "Clothes")),
            correction(
                "Skin",
                r#"crs:LocalTexture="-0.4""#,
                &format!("{}{}", part("2", "Facial Skin"), part("4", "Body Skin"))
            ),
            correction("Background", r#"crs:LocalExposure2012="-0.125""#, &background),
            correction(
                "Eyes",
                r#"crs:LocalExposure2012="0.1""#,
                &format!("{}{}", part("8", "Eye Sclera"), part("3", "Iris"))
            ),
        );
        let p = parse_lightroom(&xmp).unwrap();
        assert_eq!(p.masks.len(), 3, "{:?}", p.masks);
        assert!(matches!(&p.masks[0].area, Area::People { parts, .. } if parts == &[Part::Clothes]));
        assert!((p.masks[0].adjust.saturation - 25.0).abs() < 1e-9 && (p.masks[0].adjust.contrast - 30.0).abs() < 1e-9);
        assert!(matches!(&p.masks[1].area, Area::People { parts, .. } if parts == &[Part::FaceSkin, Part::BodySkin]));
        assert!(matches!(p.masks[2].area, Area::Subject { .. }) && p.masks[2].invert, "ฉากหลัง = ตัวคนกลับด้าน");
        assert_eq!(p.unsupported, ["Mask “Eyes”"], "ตาแยกไม่ได้");
    }

    #[test]
    fn linear_and_radial_gradients_are_imported() {
        use crate::masks::Area;
        let linear = area("Mask/Gradient", r#"crs:ZeroX="0.5" crs:ZeroY="0.6" crs:FullX="0.5" crs:FullY="0.1""#);
        // วงกลมแบบที่ Lightroom เขียน (Version 2): Flipped = ปรับข้างใน
        let radial = area(
            "Mask/CircularGradient",
            r#"crs:Top="0.2" crs:Left="0.3" crs:Bottom="0.8" crs:Right="0.7" crs:Angle="30" crs:Midpoint="50" crs:Roundness="0" crs:Feather="40" crs:Flipped="true" crs:Version="2""#,
        );
        let outside = area(
            "Mask/CircularGradient",
            r#"crs:Top="0.2" crs:Left="0.3" crs:Bottom="0.8" crs:Right="0.7" crs:Angle="0" crs:Feather="60" crs:Flipped="false" crs:Version="2""#,
        );
        // แบบเก่า (ไม่มี Version): ข้างในเสมอ ขอบนุ่มครึ่งเดียว
        let old = area(
            "Mask/CircularGradient",
            r#"crs:Top="0.1" crs:Left="0.1" crs:Bottom="0.5" crs:Right="0.5" crs:Feather="80""#,
        );
        let square = area(
            "Mask/CircularGradient",
            r#"crs:Top="0.2" crs:Left="0.3" crs:Bottom="0.8" crs:Right="0.7" crs:Roundness="-60" crs:Version="2""#,
        );
        let xmp = format!(
            r#"<x crs:Exposure2012="0"><crs:MaskGroupBasedCorrections><rdf:Seq>{}{}{}{}{}</rdf:Seq></crs:MaskGroupBasedCorrections></x>"#,
            correction("Sky gradient", r#"crs:LocalExposure2012="-0.25""#, &linear),
            correction("Spot", r#"crs:LocalExposure2012="0.125""#, &radial),
            correction("Vignette", r#"crs:LocalExposure2012="-0.25""#, &outside),
            correction("Old", r#"crs:LocalExposure2012="0.125""#, &old),
            correction("Square", r#"crs:LocalExposure2012="0.125""#, &square),
        );
        let p = parse_lightroom(&xmp).unwrap();
        assert_eq!(p.masks.len(), 4, "{:?}", p.masks);
        assert!(matches!(p.masks[0].area, Area::Linear { full: [0.5, 0.1], zero: [0.5, 0.6] }) && !p.masks[0].invert);
        let Area::Radial { center, radius, angle, feather } = p.masks[1].area else { panic!("{:?}", p.masks[1]) };
        assert!((center[0] - 0.5).abs() < 1e-9 && (center[1] - 0.5).abs() < 1e-9);
        assert!((radius[0] - 0.2).abs() < 1e-9 && (radius[1] - 0.3).abs() < 1e-9);
        assert_eq!((angle, feather, p.masks[1].invert), (-30.0, 40.0, false), "มุมกลับทาง · ปรับข้างใน");
        assert!(p.masks[2].invert, "Flipped=false = ปรับข้างนอก");
        assert!(matches!(p.masks[3].area, Area::Radial { feather, .. } if feather == 40.0) && !p.masks[3].invert);
        assert_eq!(p.unsupported, ["Mask “Square”"], "วงกลมสี่เหลี่ยมมนยังทำไม่ได้");
    }

    #[test]
    fn masks_switched_off_in_lightroom_are_skipped() {
        let subject = area("Mask/Image", r#"crs:MaskSubType="1""#);
        let off = correction("Off", r#"crs:LocalTexture="-0.5""#, &subject)
            .replace(r#"crs:CorrectionActive="true""#, r#"crs:CorrectionActive="false""#);
        let p = parse_lightroom(&format!("<x crs:Exposure2012=\"0\"><crs:MaskGroupBasedCorrections><rdf:Seq>{off}</rdf:Seq></crs:MaskGroupBasedCorrections></x>")).unwrap();
        assert!(p.masks.is_empty() && p.unsupported.is_empty(), "{:?} {:?}", p.masks, p.unsupported);
    }

    #[test]
    fn rejects_files_that_are_not_presets() {
        assert_eq!(parse_lightroom("<x:xmpmeta></x:xmpmeta>").err().unwrap().code, "UNSUPPORTED_FORMAT");
        // preset ขาวดำ
        let bw = parse_lightroom(r#"<x crs:ConvertToGrayscale="True" crs:Exposure2012="+9.00"/>"#).unwrap();
        assert_eq!((bw.adjust.saturation, bw.adjust.exposure), (-100.0, 3.0), "เกินช่วงถูกหนีบ");
    }
}
