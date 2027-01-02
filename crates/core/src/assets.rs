//! เสิร์ฟภาพให้ UI ด้วย ID ทึบ (Blueprint 7.3): ไม่มี path จากฝั่ง UI และไม่เปิดสิทธิ์อ่านทั้งดิสก์
//!   thumb/{photoId} · photo/{photoId} · full/{photoId} · original/{photoId} · rawframe/{photoId} · face/{faceId}
//!   · draft/{previewId}/{draftId} · watermark/{watermarkId}
//! รูปที่แต่งแล้ว: thumb/photo/full เป็นภาพที่แต่ง ส่วน original เป็นไฟล์ต้นฉบับเสมอ (ใช้ในหน้าแต่งภาพ)
//! · full = ภาพเต็มขนาดสำหรับดูที่ 100% ในตัวดูภาพ ([`full`])
//! · rawframe = ภาพจากไฟล์ RAW คู่ในกรอบของ JPEG (ต้นทางของหน้าแต่งภาพเมื่อแต่งจาก RAW — DECISIONS ข้อ 26)

use crate::error::{AppError, Result};
use crate::{media, App};
use rusqlite::OptionalExtension;
use sha2::Digest;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct Asset {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

fn jpeg(bytes: Vec<u8>) -> Asset {
    Asset { bytes, mime: "image/jpeg" }
}

pub fn resolve(app: &App, request_path: &str) -> Result<Asset> {
    let path = request_path.split('?').next().unwrap_or("").trim_matches('/');
    let mut parts = path.split('/');
    let (kind, id, extra) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next());
    if id.is_empty() || parts.next().is_some() {
        return Err(AppError::invalid("คำขอรูปไม่ถูกต้อง"));
    }
    match (kind, extra) {
        ("thumb", None) => thumb(app, id),
        ("photo", None) => {
            // อ่านค่าที่แต่งให้เสร็จก่อน (ปล่อยฐานข้อมูล) เพราะ edited() ต้องใช้ฐานข้อมูลอีก
            let stored = crate::edit::load(&app.db(), id)?;
            match stored {
                Some(stored) => edited(app, id, &stored, "view"),
                None => unedited(app, id),
            }
        }
        ("full", None) => full(app, id),
        ("original", None) => original(app, id),
        ("rawframe", None) => raw_frame(app, id),
        ("face", None) => face(app, id),
        ("watermark", None) => Ok(Asset {
            bytes: crate::watermark::image_bytes(&app.db(), id)?.ok_or_else(|| AppError::not_found("ลายน้ำ"))?,
            mime: "image/png",
        }),
        ("sample", None) => {
            let bytes: Vec<u8> = app
                .db()
                .query_row("SELECT thumbnail FROM person_reference_samples WHERE id = ?1", [id], |r| r.get(0))
                .optional()?
                .ok_or_else(|| AppError::not_found("ใบหน้าตัวอย่าง"))?;
            Ok(jpeg(bytes))
        }
        ("facequery", None) => Ok(jpeg(crate::face_search::preview(app, id)?)),
        ("draft", Some(draft_id)) => {
            let session = app
                .previews
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(id)
                .cloned()
                .ok_or_else(|| AppError::not_found("ผลตรวจโฟลเดอร์"))?;
            Ok(jpeg(session.sample_jpeg(draft_id)?.as_ref().clone()))
        }
        _ => Err(AppError::invalid("คำขอรูปไม่ถูกต้อง")),
    }
}

/// รุ่นของสีที่ล้างจาก RAW — เปลี่ยนวิธีล้างจนสีของภาพเปลี่ยนเมื่อไร เพิ่มเลขนี้ (คู่กับ `START_VERSION` ของ pair.rs)
/// · 2 = สีพื้นฐานต่อรุ่นกล้อง (DECISIONS ข้อ 77)
const RAW_COLORS: &str = "raw-colors-2";

/// ภาพใน cache ที่สร้างจาก RAW ด้วยสีรุ่นก่อน (DECISIONS ข้อ 77) — เรียกครั้งเดียวตอนเปิดคลัง ก่อนเสิร์ฟภาพใด ๆ
/// · ภาพที่ใช้แต่งต่อ (ภาพตั้งต้นของ RAW คู่ ฉากหลังและส่วนที่เติมไว้) ลบทิ้ง: ปะลงบนภาพสีใหม่แล้วเห็นรอยต่อ
/// · ภาพที่แสดง (ภาพย่อ ตัวดูภาพ ภาพที่แต่งแล้ว) ยังเก็บไว้: ไฟล์ที่เก่ากว่าไฟล์ [`RAW_COLORS`] ถูกสร้างใหม่ตอนขอดู ([`outdated`])
///   ถ้าสร้างไม่ได้ (ไดรฟ์ไม่ได้ต่อ) ยังแสดงภาพเดิม
pub(crate) fn refresh_raw_colors(conn: &rusqlite::Connection, cache_dir: &Path) -> Result<()> {
    let marker = cache_dir.join(RAW_COLORS);
    if marker.exists() {
        return Ok(());
    }
    let mut stmt = conn
        .prepare("SELECT r.id, l.filename FROM photo_revisions r JOIN photo_locations l ON l.photo_id = r.photo_id")?;
    let raw: std::collections::HashSet<String> = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .filter_map(|row| row.ok().filter(|(_, name)| crate::raw::is_raw_path(Path::new(name))).map(|(id, _)| id))
        .collect();
    let files = |dir: PathBuf| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    for path in files(cache_dir.join("raw")).chain(files(cache_dir.join("subject")).flat_map(files)) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let filled = name.find("-fill").or(name.find("-rm-")).is_some_and(|at| raw.contains(&name[..at]));
        if name.ends_with("-frame") || name.ends_with("-raw") || filled {
            std::fs::remove_file(&path)?;
        }
    }
    media::write_cache_file(&marker, b"")
}

/// ไฟล์ใน cache สร้างก่อนสีของ RAW เปลี่ยน (ดูจากเวลาของไฟล์ — ใช้กับภาพที่มาจาก RAW เท่านั้น)
fn outdated(cache_dir: &Path, file: &Path) -> bool {
    let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    matches!((time(&cache_dir.join(RAW_COLORS)), time(file)), (Some(since), Some(made)) if made < since)
}

fn original(app: &App, photo_id: &str) -> Result<Asset> {
    file_or_raw(app, photo_id, RawView::Base)
}

/// รูปที่ยังไม่แต่งตามที่ตัวดูภาพแสดง: ไฟล์ของรูป · ไฟล์ RAW = ภาพที่ค่าตั้งต้นของ RAW (ความคมและลดนอยส์สี — DECISIONS ข้อ 50)
/// แบบเดียวกับไฟล์ที่จะส่งออก
fn unedited(app: &App, photo_id: &str) -> Result<Asset> {
    file_or_raw(app, photo_id, RawView::Start)
}

fn file_or_raw(app: &App, photo_id: &str, view: RawView) -> Result<Asset> {
    let path = PathBuf::from(crate::catalog::photo_path(&app.db(), photo_id)?);
    if crate::raw::is_raw_path(&path) {
        return raw_view(app, photo_id, &path, view);
    }
    // ไฟล์ที่เคยเห็นแล้วว่าเป็น HEIC: ใช้ภาพที่แปลงไว้ (เปิดดูได้แม้ไดรฟ์ไม่ได้ต่อ)
    let converted = converted_path(app, photo_id)?;
    if let Ok(bytes) = std::fs::read(&converted) {
        return Ok(jpeg(bytes));
    }
    let bytes = std::fs::read(&path)?;
    if !crate::heic::is_heic_bytes(&bytes) {
        return Ok(Asset { bytes, mime: media::mime_for(&path) });
    }
    let img = media::decode_upright(&bytes, crate::edit::VIEW_EDGE)?;
    let edge = crate::edit::VIEW_EDGE;
    let img = if img.width().max(img.height()) > edge {
        img.resize(edge, edge, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let bytes = media::encode_jpeg(&img, 92)?;
    let _ = media::write_cache_file(&converted, &bytes);
    Ok(jpeg(bytes))
}

/// JPEG ด้านยาว [`crate::edit::VIEW_EDGE`] ของรูป HEIC สำหรับ UI (WebView ของ Windows เปิดไฟล์ HEIC ไม่ได้ — DECISIONS ข้อ 106)
/// · ตามเนื้อหาของไฟล์ ไม่ใช่นามสกุล: โทรศัพท์และโปรแกรมส่งรูปบางตัวตั้งชื่อไฟล์ HEIC เป็น .jpg
fn converted_path(app: &App, photo_id: &str) -> Result<PathBuf> {
    let revision_id: String =
        app.db().query_row("SELECT current_revision_id FROM photos WHERE id = ?1", [photo_id], |r| r.get(0))?;
    Ok(app.cache_dir.join("heic").join(format!("{revision_id}.jpg")))
}

/// ภาพของรูป RAW สำหรับ UI
#[derive(Clone, Copy, PartialEq)]
enum RawView {
    /// โทนตั้งต้น ไม่ปรับอะไร — "ต้นฉบับ" และต้นทางของตัวอย่างสดในหน้าแต่งภาพ (ค่าที่แต่งทำทับบนภาพนี้)
    Base,
    /// โทนตั้งต้น + ค่าตั้งต้นของ RAW — รูปที่ยังไม่แต่งในตัวดูภาพ
    Start,
}

/// ภาพของรูป RAW สำหรับ UI: JPEG ด้านยาว [`crate::edit::VIEW_EDGE`] (WebView เปิดไฟล์ RAW ไม่ได้) — ภาพตั้งต้นเป็น "ต้นฉบับ"
/// และต้นทางของตัวอย่างสดในหน้าแต่งภาพ (DECISIONS ข้อ 25) · ภาพที่ค่าตั้งต้นของ RAW เป็นภาพที่ตัวดูภาพแสดงเมื่อยังไม่แต่ง (ข้อ 50)
/// · เก็บใน cache ตาม revision · ล้างไฟล์ครั้งเดียวได้ทั้งสองภาพ
fn raw_view(app: &App, photo_id: &str, path: &Path, view: RawView) -> Result<Asset> {
    let revision_id: String =
        app.db().query_row("SELECT current_revision_id FROM photos WHERE id = ?1", [photo_id], |r| r.get(0))?;
    let file = |view: RawView| {
        let name = if view == RawView::Base { "view" } else { "start" };
        app.cache_dir.join("raw").join(format!("{revision_id}-{name}.jpg"))
    };
    let current = |view: RawView| file(view).is_file() && !outdated(&app.cache_dir, &file(view));
    if current(view) {
        if let Ok(bytes) = std::fs::read(file(view)) {
            return Ok(jpeg(bytes));
        }
    }
    let original = match media::read_file(path) {
        Ok(bytes) => bytes,
        // ต้นฉบับไม่พร้อม (ไดรฟ์ไม่ได้ต่อ): แสดงภาพที่สร้างด้วยสีรุ่นก่อน · รูปที่เคยเปิดดูก่อนมีค่าตั้งต้น (ข้อ 50)
        // มีแต่ภาพตั้งต้นใน cache — แสดงภาพนั้นแทนเหมือนที่เคยแสดง (ไม่เก็บเป็นภาพที่ค่าตั้งต้น ต่อไดรฟ์แล้วจึงสร้างของจริง)
        Err(_) => {
            let kept = std::fs::read(file(view)).or_else(|_| std::fs::read(file(RawView::Base)));
            return kept.map(jpeg).map_err(|_| AppError::source_unavailable());
        }
    };
    let (base, start) = crate::raw::start_views(&original, crate::edit::VIEW_EDGE)?;
    let mut wanted = None;
    for (kind, img) in [(RawView::Base, base), (RawView::Start, start)] {
        // ภาพตั้งต้นที่เก็บไว้แล้วไม่เขียนทับ (ตัวอย่างสดของหน้าแต่งภาพที่เปิดอยู่ใช้ไฟล์นั้น)
        if kind != view && current(kind) {
            continue;
        }
        let bytes = media::encode_jpeg(&image::DynamicImage::ImageRgb8(img), 92)?;
        let _ = media::write_cache_file(&file(kind), &bytes);
        if kind == view {
            wanted = Some(bytes);
        }
    }
    wanted.map(jpeg).ok_or_else(|| AppError::internal("ไม่ได้ภาพของรูป RAW"))
}

/// ต้นทางของหน้าแต่งภาพเมื่อแต่งจาก RAW คู่: ภาพจาก RAW ในกรอบของ JPEG โทนตั้งต้น ด้านยาว [`crate::edit::VIEW_EDGE`]
/// (ตัวอย่างสดถอดกลับเป็นแสงเชิงเส้นแบบเดียวกับรูป RAW) · เก็บใน cache ตาม revision ไฟล์ RAW และกรอบ
fn raw_frame(app: &App, photo_id: &str) -> Result<Asset> {
    crate::pair::ensure_start(app, photo_id)?;
    let (base, revision_id) = raw_frame_base(&app.db(), photo_id)?;
    Ok(jpeg(raw_frame_bytes(&app.cache_dir, &base, &revision_id)?))
}

/// ไฟล์ RAW คู่และกรอบของรูป (อ่านฐานข้อมูลอย่างเดียว — ถอดไฟล์ทีหลังโดยไม่ถือฐานข้อมูล)
pub(crate) fn raw_frame_base(
    conn: &rusqlite::Connection,
    photo_id: &str,
) -> Result<(Box<crate::pair::RawBase>, String)> {
    let base = match crate::pair::raw_edit(conn, photo_id)? {
        crate::pair::RawEdit::Ready(base) => base,
        crate::pair::RawEdit::Unusable(why) => return Err(AppError::new("SOURCE_UNAVAILABLE", why)),
        crate::pair::RawEdit::None => return Err(AppError::not_found("ไฟล์ RAW คู่")),
    };
    let revision_id: String =
        conn.query_row("SELECT current_revision_id FROM photos WHERE id = ?1", [photo_id], |r| r.get(0))?;
    Ok((base, revision_id))
}

/// JPEG ของภาพจาก RAW คู่ในกรอบของ JPEG โทนตั้งต้น (ต้นทางของหน้าแต่งภาพ และภาพตั้งต้นของตัวผอม)
pub(crate) fn raw_frame_bytes(cache_dir: &Path, base: &crate::pair::RawBase, revision_id: &str) -> Result<Vec<u8>> {
    let stamp = media::stamp(&base.raw_path).map_err(|_| AppError::source_unavailable())?;
    let frame = serde_json::to_vec(&base.frame)?;
    let key = &crate::util::hex(&sha2::Sha256::digest(&frame))[..12];
    let cached = cache_dir.join("raw").join(format!("{revision_id}-{}-{}-{key}-frame.jpg", stamp.size, stamp.mtime_ns));
    if let Ok(bytes) = std::fs::read(&cached) {
        return Ok(bytes);
    }
    let raw = media::read_file(&base.raw_path).map_err(|_| AppError::source_unavailable())?;
    let plain = crate::edit::EditSettings { from_raw: true, ..Default::default() };
    let img = crate::pair::render(&raw, base, &plain, crate::edit::VIEW_EDGE)?;
    let bytes = media::encode_jpeg(&image::DynamicImage::ImageRgb8(img), 92)?;
    let _ = media::write_cache_file(&cached, &bytes);
    Ok(bytes)
}

/// ภาพที่แต่งแล้ว: ภาพย่อ หรือภาพสำหรับตัวดูภาพ (เก็บใน cache ตามรหัสการแต่ง) · `full` = เต็มขนาด จำไว้ในหน่วยความจำ ([`full`])
fn edited(app: &App, photo_id: &str, stored: &crate::edit::Stored, kind: &str) -> Result<Asset> {
    let full = kind == "full";
    let cached = crate::edit::cache_path(&app.cache_dir, photo_id, &stored.edit_id, kind);
    let key = format!("{photo_id}-{}", stored.edit_id);
    let source = || crate::catalog::photo_path(&app.db(), photo_id).map(PathBuf::from);
    let hit = if full { recall(&key) } else { std::fs::read(&cached).ok() };
    // ภาพที่แต่งจาก RAW ด้วยสีรุ่นก่อน: สร้างใหม่ — สร้างได้ไม่ครบ (ไดรฟ์ไม่ได้ต่อ ยังไม่ได้เติมส่วนที่ลบ) แสดงภาพเดิมไปก่อน
    let recolor = hit.is_some()
        && !full
        && outdated(&app.cache_dir, &cached)
        && (stored.settings.from_raw || crate::raw::is_raw_path(&source()?));
    let earlier = match hit {
        Some(bytes) if !recolor => return Ok(jpeg(bytes)),
        earlier => earlier,
    };
    let mut settings = stored.settings.clone();
    if settings.from_raw {
        // ค่าเริ่มต้นของรูปคู่เพิ่งคิดใหม่ = ค่าแสงที่แต่งไว้เลื่อนตามแล้ว ([`crate::pair::ensure_start`]) จึงอ่านใหม่
        crate::pair::ensure_start(app, photo_id)?;
        if let Some(now) = crate::edit::load(&app.db(), photo_id)?.filter(|now| now.edit_id == stored.edit_id) {
            settings = now.settings;
        }
    }
    // ภาพเต็มขนาดวาดทีละภาพ ([`FULL_TURN`]) · ได้คิวแล้วดูอีกครั้ง เผื่อคำขอก่อนหน้าวาดรูปเดียวกันให้แล้ว
    let _turn = full.then(full_turn);
    if let Some(bytes) = full.then(|| recall(&key)).flatten() {
        return Ok(jpeg(bytes));
    }
    let (edge, quality) = match kind {
        "thumb" => (media::THUMB_EDGE, 82),
        "full" => (u32::MAX, FULL_QUALITY),
        _ => (crate::edit::VIEW_EDGE, 90),
    };
    // Mask ตัวคน (DECISIONS ข้อ 40): ภาพสำหรับตัวดูภาพคิดภาพน้ำหนักเลยถ้ายังไม่มี (ราว 7 วินาที ครั้งเดียวต่อรูป)
    // ภาพย่อใช้เฉพาะที่คิดไว้แล้ว (ตารางรูปไม่ต้องรอ) — ยังไม่มีภาพน้ำหนัก = ภาพที่ได้ยังไม่มีผลของ Mask นั้น ไม่เก็บลง cache
    let complete = crate::subject::prepare(app, photo_id, &mut settings, kind != "thumb");
    let earlier = match earlier {
        Some(bytes) if !complete => return Ok(jpeg(bytes)),
        earlier => earlier,
    };
    let store = |bytes: &[u8]| {
        if complete && full {
            remember(&key, bytes);
        } else if complete {
            let _ = media::write_cache_file(&cached, bytes);
        }
    };
    let stored = crate::edit::Stored { edit_id: stored.edit_id.clone(), settings };
    let stored = &stored;
    if stored.settings.from_raw {
        let raw = { crate::pair::raw_edit(&app.db(), photo_id)? };
        if let crate::pair::RawEdit::Ready(base) = raw {
            if let Ok(raw_bytes) = media::read_file(&base.raw_path) {
                // เต็มขนาด = ขนาดของ JPEG ที่แต่งแล้ว แบบเดียวกับไฟล์ที่ส่งออก (แม้ RAW จะละเอียดกว่า JPEG ที่ส่งออกไว้)
                let edge = if full {
                    let (w, h) = crate::edit::Geometry::new(base.jpeg.0, base.jpeg.1, &stored.settings).output_size();
                    w.max(h)
                } else {
                    edge
                };
                let img = crate::pair::render(&raw_bytes, &base, &stored.settings, edge)?;
                let bytes = media::encode_jpeg(&image::DynamicImage::ImageRgb8(img), quality)?;
                store(&bytes);
                return Ok(jpeg(bytes));
            }
        }
        if let Some(bytes) = earlier {
            return Ok(jpeg(bytes));
        }
        // ไฟล์ RAW คู่ไม่พร้อม: แสดง JPEG ตามเดิม (ค่าที่แต่งเป็นของ RAW ใช้กับ JPEG ไม่ได้) — ไม่เก็บลง cache
        return if kind == "thumb" { plain_thumb(app, photo_id) } else { original(app, photo_id) };
    }
    let source = source()?;
    let profile = profile_of(&source);
    let bytes = match media::read_file(&source) {
        Ok(original) => crate::edit::preview_jpeg(&original, &stored.settings, edge, quality, profile)?,
        // ภาพเต็มขนาดต้องเป็นพิกเซลจริง: ต้นฉบับไม่พร้อม = บอกตามจริง ไม่ส่งภาพที่ขยายจากภาพย่อมาแทน
        Err(_) if full => return Err(AppError::source_unavailable()),
        Err(_) if earlier.is_some() => return Ok(jpeg(earlier.unwrap_or_default())),
        // ต้นฉบับไม่พร้อม (ไดรฟ์ไม่ได้ต่อ): แต่งจากภาพย่อของแอปแทน ภาพเล็กลงแต่ตัด/หมุนถูก — ไม่เก็บลง cache
        Err(_) => {
            let thumb = plain_thumb(app, photo_id)?;
            return Ok(jpeg(crate::edit::preview_jpeg(&thumb.bytes, &stored.settings, edge, quality, profile)?));
        }
    };
    store(&bytes);
    Ok(jpeg(bytes))
}

/// คุณภาพ JPEG ของภาพเต็มขนาด = ของไฟล์ที่ส่งออก (ภาพเดียวกัน เข้ารหัสเหมือนกัน — ดูที่ 100% คือดูไฟล์ที่จะได้)
const FULL_QUALITY: u8 = media::EXPORT_QUALITY;
/// ภาพเต็มขนาดจำได้กี่ภาพ (ภาพละราว 5–15 MB)
const FULL_KEEP: usize = 4;
/// ภาพเต็มขนาดที่จำไว้ ตามรูปและรุ่นของการแต่ง/ไฟล์ (ใช้ล่าสุดอยู่ท้าย)
static FULL: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());
/// คิววาดภาพเต็มขนาด: RAW 24 ล้านพิกเซลใช้หน่วยความจำราว 1 GB ระหว่างวาด — ไล่รูปเร็ว ๆ ที่ 100% แล้วหลายภาพวาดซ้อนกัน
/// หน่วยความจำจะพุ่ง จึงวาดทีละภาพ (ภาพของรูปถัดไปรอภาพก่อนหน้าเสร็จ)
static FULL_TURN: Mutex<()> = Mutex::new(());

fn full_turn() -> std::sync::MutexGuard<'static, ()> {
    FULL_TURN.lock().unwrap_or_else(|e| e.into_inner())
}

fn recall(key: &str) -> Option<Vec<u8>> {
    let mut kept = FULL.lock().unwrap_or_else(|e| e.into_inner());
    let i = kept.iter().position(|(k, _)| k == key)?;
    let hit = kept.remove(i);
    let bytes = hit.1.clone();
    kept.push(hit);
    Some(bytes)
}

fn remember(key: &str, bytes: &[u8]) {
    let mut kept = FULL.lock().unwrap_or_else(|e| e.into_inner());
    kept.retain(|(k, _)| k != key);
    kept.push((key.to_string(), bytes.to_vec()));
    if kept.len() > FULL_KEEP {
        kept.remove(0);
    }
}

/// ภาพเต็มขนาดสำหรับดูที่ 100% ในตัวดูภาพ: ภาพ `photo` ของรูปที่แต่งแล้วและรูป RAW ย่อเหลือด้านยาว
/// [`crate::edit::VIEW_EDGE`] ขยายดูความคมและนอยส์จริงไม่ได้ · ใช้สูตรเดียวกับภาพ `photo` โดยไม่ย่อ = พิกเซลของไฟล์ที่ส่งออกเต็มขนาด
/// · ไม่เขียนลงดิสก์ (ภาพละหลาย MB และดูทีละรูปตอนคัดรูป) จำ [`FULL_KEEP`] ภาพล่าสุดไว้ในหน่วยความจำ ย้อนไปมาระหว่างรูปที่ถ่ายรัวได้ทันที
/// · HEIC = ไฟล์ทั้งไฟล์แปลงเป็น JPEG · รูปอื่น (JPEG ฯลฯ ที่ยังไม่แต่ง) = ไฟล์ต้นฉบับ ซึ่งเต็มขนาดอยู่แล้ว
fn full(app: &App, photo_id: &str) -> Result<Asset> {
    // อ่านค่าที่แต่งให้เสร็จก่อน (ปล่อยฐานข้อมูล) เพราะ edited() ต้องใช้ฐานข้อมูลอีก
    let stored = crate::edit::load(&app.db(), photo_id)?;
    if let Some(stored) = stored {
        return edited(app, photo_id, &stored, "full");
    }
    let path = PathBuf::from(crate::catalog::photo_path(&app.db(), photo_id)?);
    // ไฟล์ HEIC มีภาพที่แปลงไว้แล้วเสมอ: ตัวดูภาพขอภาพ `photo` ก่อนขอเต็มขนาด
    let raw = crate::raw::is_raw_path(&path);
    if !raw && !crate::heic::is_heic_path(&path) && !converted_path(app, photo_id)?.is_file() {
        return unedited(app, photo_id);
    }
    let revision_id: String =
        app.db().query_row("SELECT current_revision_id FROM photos WHERE id = ?1", [photo_id], |r| r.get(0))?;
    let key = format!("{photo_id}-{revision_id}");
    if let Some(bytes) = recall(&key) {
        return Ok(jpeg(bytes));
    }
    let _turn = full_turn();
    if let Some(bytes) = recall(&key) {
        return Ok(jpeg(bytes));
    }
    let original = media::read_file(&path).map_err(|_| AppError::source_unavailable())?;
    let img = if raw {
        // รูป RAW ที่ยังไม่แต่ง = ภาพที่ค่าตั้งต้นของ RAW (DECISIONS ข้อ 50) แบบเดียวกับไฟล์ที่ส่งออก
        image::DynamicImage::ImageRgb8(crate::raw::render(&original, &crate::raw::start_settings(), u32::MAX)?)
    } else {
        media::decode_upright(&original, u32::MAX)?
    };
    let bytes = media::encode_jpeg(&img, FULL_QUALITY)?;
    remember(&key, &bytes);
    Ok(jpeg(bytes))
}

/// ชนิดของภาพต้นทางจากนามสกุลไฟล์ (ภาพ 8 บิตของรูป RAW เช่นภาพย่อ ต้องแต่งด้วยสูตรของ RAW)
pub(crate) fn profile_of(path: &Path) -> crate::adjust::Profile {
    if crate::raw::is_raw_path(path) {
        crate::adjust::Profile::Raw
    } else {
        crate::adjust::Profile::Display
    }
}

/// ไฟล์ต้นฉบับ หรือภาพย่อเดิมของแอป (หมุนตั้งตรงแล้ว ยังไม่แต่ง) เมื่อต้นฉบับไม่พร้อม — สำหรับคำนวณจากภาพก่อนแต่ง
pub(crate) fn source_or_plain_thumb(app: &App, photo_id: &str) -> Result<Vec<u8>> {
    let source = PathBuf::from(crate::catalog::photo_path(&app.db(), photo_id)?);
    match media::read_file(&source) {
        Ok(bytes) => Ok(bytes),
        Err(_) => Ok(plain_thumb(app, photo_id)?.bytes),
    }
}

fn thumb(app: &App, photo_id: &str) -> Result<Asset> {
    let stored = crate::edit::load(&app.db(), photo_id)?;
    if let Some(stored) = stored {
        // ภาพย่อของรูปที่แต่ง: ถ้ายังไม่เคยสร้าง อ่านต้นฉบับ (หรือภาพย่อเดิมเมื่อต้นฉบับไม่พร้อม)
        return edited(app, photo_id, &stored, "thumb");
    }
    plain_thumb(app, photo_id)
}

fn plain_thumb(app: &App, photo_id: &str) -> Result<Asset> {
    let (revision_id, source): (String, String) = app
        .db()
        .query_row(
            "SELECT p.current_revision_id, l.os_path FROM photos p JOIN photo_locations l ON l.photo_id = p.id WHERE p.id = ?1",
            [photo_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("รูป"))?;
    let cached = app.thumb_path(&revision_id);
    let source = Path::new(&source);
    // ภาพย่อของรูป RAW ที่สร้างด้วยสีรุ่นก่อน: สร้างใหม่เมื่อต้นทางพร้อม ไม่พร้อม = ภาพเดิม
    let recolor = crate::raw::is_raw_path(source) && outdated(&app.cache_dir, &cached) && source.is_file();
    if let Some(bytes) = std::fs::read(&cached).ok().filter(|_| !recolor) {
        return Ok(jpeg(bytes));
    }
    // cache ถูกล้าง: สร้างใหม่ได้เมื่อต้นทางพร้อม (ภาพย่อเป็นข้อมูลที่สร้างใหม่ได้เสมอ)
    let bytes = media::thumbnail_only(&media::read_file(source)?, media::THUMB_EDGE)?;
    let _ = media::write_cache_file(&cached, &bytes);
    Ok(jpeg(bytes))
}

fn face(app: &App, face_id: &str) -> Result<Asset> {
    let cached = app.face_crop_path(face_id);
    if let Ok(bytes) = std::fs::read(&cached) {
        return Ok(jpeg(bytes));
    }
    let (bbox, revision_id, source): ((f64, f64, f64, f64), String, String) = app
        .db()
        .query_row(
            "SELECT f.bbox_x, f.bbox_y, f.bbox_w, f.bbox_h, f.photo_revision_id, l.os_path
             FROM faces f JOIN photo_revisions r ON r.id = f.photo_revision_id JOIN photo_locations l ON l.photo_id = r.photo_id
             WHERE f.id = ?1",
            [face_id],
            |r| Ok(((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?), r.get(4)?, r.get(5)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("ใบหน้า"))?;
    if let Ok(original) = media::read_file(Path::new(&source)) {
        let bytes = media::face_crop(&original, bbox, false)?;
        let _ = media::write_cache_file(&cached, &bytes);
        return Ok(jpeg(bytes));
    }
    // ต้นทางไม่พร้อม: ครอปจากภาพย่อไปก่อน และไม่เก็บลง cache เพื่อให้ได้ภาพคมเมื่อต้นทางกลับมา
    let thumb = std::fs::read(app.thumb_path(&revision_id)).map_err(|_| AppError::source_unavailable())?;
    Ok(jpeg(media::face_crop(&thumb, bbox, true)?))
}
