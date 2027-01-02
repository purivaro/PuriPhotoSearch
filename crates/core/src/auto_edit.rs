//! แต่งให้เลย (DECISIONS ข้อ 79): แต่งทุกรูปที่ยังไม่ได้แต่งของกิจกรรมด้วยคลิกเดียว
//!
//! preset ที่ผู้ใช้ตั้งเป็นตัวโปรด → แสงตามใบหน้าของแต่ละรูป ([`crate::preview::auto_values`] เริ่มจากค่าของ preset ไม่ล้างทิ้ง) →
//! แสงขาวของรูปกลางแดดที่กล้องตั้งค่าตายตัวไว้อุ่นเกิน ([`daylight_temperature`])
//!
//! - **ไม่ทับงานของผู้ใช้:** ข้ามรูปที่แต่งไว้แล้ว และรูปที่แต่งมาจาก Lightroom แล้ว
//! - **ได้ทั้งชุดหรือไม่ได้เลย:** คิดค่าครบทุกรูปก่อน แล้วบันทึกใน transaction เดียว · ยกเลิกกลางทาง = ไม่มีรูปไหนเปลี่ยน
//! - **เลิกทำทั้งชุดได้:** จดเป็นรายการเดียวใน `operations` · รูปที่ผู้ใช้แต่งต่อหลังจากนั้นไม่ถูกย้อน
//!
//! งานเบื้องหลังใช้ชนิด `cull` ของตาราง `jobs` (ชนิดในตารางมีรายชื่อตายตัว) แยกด้วย `dedup_key` แบบเดียวกับโมเดลแยกตัวคน —
//! [`jobs`] บอก UI ว่าเป็นชนิด `auto_edit`

use crate::adjust::Profile;
use crate::ai::FaceAnalyzer;
use crate::edit::{self, EditParts, EditSettings};
use crate::error::{AppError, Result};
use crate::faces::BBox;
use crate::jobs::{self, Control, JobCtx, JobSnapshot, Outcome, ACTIVE_STATES};
use crate::pair::{self, RawEdit};
use crate::preset::{self, Preset};
use crate::split::UNDO_KIND;
use crate::{db, media, raw, util, App};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// ชนิดของรายการใน `operations`
pub(crate) const KIND: &str = "auto_edit";
const JOB_PREFIX: &str = "auto_edit:";
/// ด้านยาวของภาพที่ใช้วัดแสง (ใบหน้าของรูปหมู่ยังมีพิกเซลพอ)
const MEASURE_EDGE: u32 = 1280;

pub(crate) fn is_job(dedup_key: Option<&str>) -> bool {
    dedup_key.is_some_and(|k| k.starts_with(JOB_PREFIX))
}

const EVENT_PHOTOS: &str = "FROM event_photos ep
  JOIN photos p ON p.id = ep.photo_id
  JOIN photo_revisions r ON r.id = p.current_revision_id
  JOIN photo_locations l ON l.photo_id = p.id
  WHERE ep.event_id = ?1 AND l.available = 1 AND r.width > 0 AND r.height > 0
    AND NOT EXISTS (SELECT 1 FROM photo_edits pe WHERE pe.photo_id = p.id)";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoEditStatus {
    /// preset ตัวโปรด (None = ยังไม่ได้เลือก)
    pub preset: Option<PresetRef>,
    /// รูปที่ยังไม่ได้แต่งในแอปและพร้อมแต่ง (รวมรูปที่แต่งมาจาก Lightroom ซึ่งรู้ตอนอ่านไฟล์)
    pub unedited: i64,
    /// งานล่าสุดของกิจกรรมนี้ ทั้งที่ยังทำอยู่และที่จบแล้ว
    pub job: Option<JobSnapshot>,
    /// ครั้งล่าสุดที่ยังเลิกทำได้
    pub last: Option<LastRun>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastRun {
    pub operation_id: String,
    pub preset_name: String,
    /// รูปที่ยังเป็นอย่างที่แต่งไว้ครั้งนั้น = รูปที่การเลิกทำจะคืน
    pub edited: i64,
    pub created_at: String,
}

/// `operations.summary`
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    event_id: String,
    event_title: String,
    preset_name: String,
    /// (รูป, `edit_id` ที่รายการนี้บันทึก) — รูปที่ `edit_id` เปลี่ยนไปแล้ว = ผู้ใช้แต่งต่อ
    edits: Vec<(String, String)>,
}

pub fn status(app: &App, event_id: &str) -> Result<AutoEditStatus> {
    let conn = app.db();
    let unedited = conn.query_row(&format!("SELECT COUNT(*) {EVENT_PHOTOS}"), [event_id], |r| r.get(0))?;
    let job: Option<String> = conn
        .query_row(
            "SELECT id FROM jobs WHERE dedup_key = ?1 ORDER BY created_at DESC, id DESC LIMIT 1",
            [format!("{JOB_PREFIX}{event_id}")],
            |r| r.get(0),
        )
        .optional()?;
    let last = conn
        .query_row(
            "SELECT o.id, json_extract(o.summary, '$.presetName'), o.created_at,
                    (SELECT COUNT(*) FROM json_each(o.summary, '$.edits') j
                       JOIN photo_edits pe ON pe.photo_id = json_extract(j.value, '$[0]')
                        AND pe.edit_id = json_extract(j.value, '$[1]'))
             FROM operations o
             WHERE o.kind = ?1 AND json_extract(o.summary, '$.eventId') = ?2
               AND NOT EXISTS (SELECT 1 FROM operations u WHERE u.kind = ?3
                                 AND json_extract(u.summary, '$.operationId') = o.id)
             ORDER BY o.id DESC LIMIT 1",
            params![KIND, event_id, UNDO_KIND],
            |r| {
                Ok(LastRun {
                    operation_id: r.get(0)?,
                    preset_name: r.get(1)?,
                    created_at: r.get(2)?,
                    edited: r.get(3)?,
                })
            },
        )
        .optional()?
        .filter(|l| l.edited > 0);
    Ok(AutoEditStatus {
        preset: preset::favorite(&conn)?.map(|p| PresetRef { id: p.id, name: p.name }),
        unedited,
        job: job.map(|id| jobs::get(&conn, &id)).transpose()?,
        last,
    })
}

/// เริ่มแต่งทุกรูปที่ยังไม่ได้แต่งของกิจกรรม (หรือคืนงานเดิมที่ยังทำอยู่) — None = ไม่มีรูปที่ยังไม่ได้แต่ง
/// · งานต่อคิวหลังงานเตรียมข้อมูลของกิจกรรม จึงกดได้ทันทีหลังนำเข้า ใบหน้าหาเสร็จก่อนแล้วค่อยแต่ง
pub fn start(app: &App, event_id: &str) -> Result<Option<JobSnapshot>> {
    let id = {
        let conn = app.db();
        let title: String = conn
            .query_row("SELECT title FROM events WHERE id = ?1 AND catalog_state = 'active'", [event_id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| AppError::not_found("กิจกรรม"))?;
        let preset = preset::favorite(&conn)?.ok_or_else(|| AppError::invalid("เลือก preset ที่จะใช้กับ “แต่งให้เลย” ก่อน"))?;
        let dedup = format!("{JOB_PREFIX}{event_id}");
        let active: Option<String> = conn
            .query_row(
                &format!("SELECT id FROM jobs WHERE dedup_key = ?1 AND state IN {ACTIVE_STATES}"),
                [&dedup],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = active {
            conn.execute("UPDATE jobs SET state = 'queued' WHERE id = ?1 AND state IN ('paused', 'blocked')", [&id])?;
            id
        } else {
            let total: i64 = conn.query_row(&format!("SELECT COUNT(*) {EVENT_PHOTOS}"), [event_id], |r| r.get(0))?;
            if total == 0 {
                return Ok(None);
            }
            let (id, now) = (util::new_id(), util::now());
            conn.execute(
                "INSERT INTO jobs(id, kind, state, stage, title, event_id, dedup_key, total, total_known, created_at, updated_at)
                 VALUES (?1, 'cull', 'queued', 'light', ?2, ?3, ?4, ?5, 1, ?6, ?6)",
                params![id, title_prefix(&preset) + &title, event_id, dedup, total, now],
            )?;
            db::bump_revision(&conn)?;
            id
        }
    };
    app.worker.wake();
    app.notify(&["jobs"]);
    Ok(Some(jobs::get(&app.db(), &id)?))
}

fn title_prefix(preset: &Preset) -> String {
    format!("แต่งด้วย “{}”: ", preset.name)
}

struct Item {
    photo_id: String,
    path: PathBuf,
    filename: String,
    faces: Vec<BBox>,
    /// ยังไม่เคยหาใบหน้า ("แต่งก่อน สแกนทีหลัง"): หาเองเฉพาะตอนคิดแสง ไม่บันทึกลงคลัง
    unscanned: bool,
}

/// ผลของรูปหนึ่ง: ค่าที่คิดได้ หรือ None = แต่งมาจาก Lightroom แล้ว ไม่แตะ
type Edited = Option<EditSettings>;

pub(crate) fn run(ctx: &JobCtx) -> Result<Outcome> {
    let conn = ctx.conn;
    let event_id = ctx.job.event_id.clone().ok_or_else(|| AppError::internal("งานแต่งภาพไม่ได้ระบุกิจกรรม"))?;
    let preset =
        preset::favorite(conn)?.ok_or_else(|| AppError::invalid("preset ที่เลือกไว้ถูกลบไปแล้ว เลือกใหม่แล้วกดอีกครั้ง"))?;
    ctx.stage("light")?;
    // ตัวโปรดอาจเปลี่ยนระหว่างรอคิว: ชื่องานบอก preset ที่ใช้จริง
    conn.execute(
        "UPDATE jobs SET title = ?2 || (SELECT title FROM events WHERE id = ?3) WHERE id = ?1",
        params![ctx.job.id, title_prefix(&preset), event_id],
    )?;
    let mut items: Vec<Item> = conn
        .prepare(&format!(
            "SELECT p.id, l.os_path, l.filename, r.face_status = 'not_analyzed' {EVENT_PHOTOS} ORDER BY l.filename_key"
        ))?
        .query_map([&event_id], |r| {
            Ok(Item {
                photo_id: r.get(0)?,
                path: PathBuf::from(r.get::<_, String>(1)?),
                filename: r.get(2)?,
                faces: vec![],
                unscanned: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    // ค่ายังไม่ถูกบันทึกจนกว่าจะครบ: ทำต่อหลังพักหรือเปิดแอปใหม่ = คิดใหม่ตั้งแต่รูปแรก
    let total = items.len() as i64;
    let (mut done, mut failed, mut skipped) = (0i64, 0i64, 0i64);
    conn.execute("DELETE FROM job_errors WHERE job_id = ?1", [&ctx.job.id])?;
    ctx.progress(total, 0, 0, 0, true)?;
    let mut edits: Vec<(String, EditSettings)> = Vec::with_capacity(items.len());
    let analyzer = if items.iter().any(|it| it.unscanned) { ctx.ai().analyzer() } else { None };
    let threads = std::thread::available_parallelism().map(|n| n.get() / 2).unwrap_or(2).clamp(1, 6);
    for chunk in items.chunks_mut(threads) {
        let c = ctx.control()?;
        if c != Control::Continue {
            return Ok(JobCtx::outcome_for(c));
        }
        // ค่าเริ่มต้นของรูปคู่ RAW (อ่านไฟล์ครั้งแรกครั้งเดียว) คิดพร้อมกัน แล้วเก็บทีละรูป
        let starts: Vec<Option<pair::StartWork>> =
            chunk.iter().map(|it| pair::start_work(conn, &it.photo_id)).collect::<Result<_>>()?;
        for (it, computed) in chunk.iter().zip(each(&starts, |w| Ok(w.as_ref().and_then(pair::StartWork::compute)))) {
            if let Some(start) = computed? {
                start.store(conn, &it.photo_id)?;
            }
        }
        let mut works = Vec::with_capacity(chunk.len());
        for it in chunk.iter_mut() {
            it.faces = crate::preview::face_boxes(conn, &it.photo_id)?;
            works.push((&*it, edit::origin(conn, &it.photo_id, None)?, pair::raw_edit(conn, &it.photo_id)?));
        }
        let results =
            each(&works, |(it, origin, raw)| develop(it, &origin.current(None), raw, &preset, analyzer.as_deref()));
        for ((it, origin, _), result) in works.iter().zip(results) {
            match result {
                Ok(Some(settings)) => {
                    edits.extend(origin.to_store(settings).map(|s| (it.photo_id.clone(), s)));
                    done += 1;
                }
                Ok(None) => skipped += 1,
                Err(e) => {
                    ctx.error(Some(&it.photo_id), &it.filename, &e)?;
                    failed += 1;
                }
            }
        }
        ctx.progress(total, done, failed, skipped, true)?;
    }
    let c = ctx.control()?;
    if c != Control::Continue {
        return Ok(JobCtx::outcome_for(c));
    }
    save(conn, &event_id, &preset, edits)?;
    Ok(Outcome::Done)
}

/// ทำงานของทุกชิ้นพร้อมกัน ผลเรียงตามเดิม
fn each<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> Result<R> + Sync) -> Vec<Result<R>> {
    std::thread::scope(|s| {
        let work = &work;
        let handles: Vec<_> = items.iter().map(|it| s.spawn(move || work(it))).collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| Err(AppError::internal("แต่งรูปนี้ไม่สำเร็จ (ตัวประมวลผลภาพหยุดทำงาน)"))))
            .collect()
    })
}

/// ค่าที่แต่งของรูปหนึ่ง (ยังไม่บันทึก)
fn develop(
    it: &Item,
    current: &EditSettings,
    raw: &RawEdit,
    preset: &Preset,
    analyzer: Option<&dyn FaceAnalyzer>,
) -> Result<Edited> {
    let (img, info) = if raw::is_raw_path(&it.path) {
        let (img, info) = raw::base_image(&read(&it.path)?, MEASURE_EDGE)?;
        (img, Some(info))
    } else {
        // ส่งออกมาจาก Lightroom แล้ว = แต่งเสร็จแล้ว ใส่ preset ซ้ำจะเป็นการแต่งทับงานของผู้ใช้
        if pair::read_jpeg_xmp(&it.path).and_then(|x| pair::Lightroom::from_xmp(&x)).is_some() {
            return Ok(None);
        }
        match raw {
            RawEdit::Ready(base) => {
                let bytes = read(&base.raw_path)?;
                let plain = EditSettings { from_raw: true, ..Default::default() };
                (pair::render(&bytes, base, &plain, MEASURE_EDGE)?, Some(raw::info(&bytes)?))
            }
            _ => (media::decode_upright(&read(&it.path)?, MEASURE_EDGE)?.into_rgb8(), None),
        }
    };
    let found = analyzer.filter(|_| it.unscanned).and_then(|a| find_faces(a, &img));
    let faces = found.as_deref().unwrap_or(&it.faces);
    let profile = if info.is_some() { Profile::Raw } else { Profile::Display };
    let parts = EditParts {
        geometry: false,
        light: true,
        color: true,
        masks: false,
        retouch: false,
        makeup: false,
        add_masks: !preset.masks.is_empty(),
        filter: false,
    };
    let from = EditSettings { adjust: preset.adjust.clone(), masks: preset.masks.clone(), ..Default::default() };
    let boxes: Vec<[f64; 4]> = faces.iter().map(|b| [b.x, b.y, b.w, b.h]).collect();
    let mut next = parts.merge(current.clone(), &from, &boxes, &[]);
    // preset ที่ไม่ได้ตั้งความคมหรือลดนอยส์: คงค่าตั้งต้นของ RAW ไว้ ไม่ให้ภาพนุ่มลงทั้งงาน
    if !preset.adjust.sharpen.is_active() {
        next.adjust.sharpen = current.adjust.sharpen;
    }
    if !preset.adjust.denoise.is_active() {
        next.adjust.denoise = current.adjust.denoise;
    }
    // preset ที่ตั้งแสงขาวมาเอง = ผู้ใช้เลือกแล้ว
    if (next.adjust.temperature, next.adjust.tint) == (0.0, 0.0) {
        next.adjust.temperature = info.as_ref().map_or(0.0, daylight_temperature);
    }
    let light = crate::preview::auto_values(&img, faces, &next.adjust, profile);
    (next.adjust.exposure, next.adjust.shadows) = (light.exposure, light.shadows);
    (next.adjust.whites, next.adjust.blacks) = (light.whites, light.blacks);
    next.validate()?;
    Ok(Some(next))
}

/// หาใบหน้าไม่ได้ = ใช้แสงของทั้งภาพ ไม่ทำให้รูปนี้แต่งไม่สำเร็จ
fn find_faces(analyzer: &dyn FaceAnalyzer, img: &image::RgbImage) -> Option<Vec<BBox>> {
    let mut jpeg = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 92).encode_image(img).ok()?;
    Some(analyzer.analyze(&jpeg.into_inner()).ok()?.into_iter().map(|f| f.bbox).collect())
}

fn read(path: &Path) -> Result<Vec<u8>> {
    media::read_file(path).map_err(|_| AppError::source_unavailable())
}

/// อุณหภูมิสีของรูปกลางแดดที่กล้องตั้งแสงขาวตายตัวไว้อุ่นเกินแสงจริง (0 = ไม่ต้องแก้)
///
/// กล้องวัดแสงขาวอัตโนมัติเก็บไว้ในไฟล์ทุกรูปแม้ผู้ใช้ตั้งค่าตายตัว ([`raw::RawInfo::auto_temperature`]) — ใช้ค่านั้นเฉพาะเมื่อ
/// กล้องเห็นว่าควรเย็นลงชัด และสว่างแบบกลางแจ้งกลางวัน · ในร่มและแสงเย็นที่ผู้ใช้อยากให้อุ่นไม่แตะ · ค่อย ๆ เพิ่มตามทั้งสองเงื่อนไข
/// รูปที่ถ่ายต่อกันจึงไม่กระโดด · ไม่ทำให้อุ่นขึ้นเลย · ตัวเลขวัดกับงานที่เจ้าของผลิตภัณฑ์แต่งใน Lightroom (DECISIONS ข้อ 79)
fn daylight_temperature(info: &raw::RawInfo) -> f64 {
    let (Some(auto), Some(light)) = (info.auto_temperature, info.shot.exposure_value()) else { return 0.0 };
    let ramp = |v: f64, from: f64, to: f64| ((v - from) / (to - from)).clamp(0.0, 1.0);
    let t = auto * ramp(-auto, 15.0, 30.0) * ramp(light, 10.5, 11.5);
    // `+ 0.0`: ไม่ให้ได้ −0
    t.round().clamp(-100.0, 0.0) + 0.0
}

/// บันทึกทุกรูปพร้อมกัน และจดเป็นรายการเดียว · รูปที่ผู้ใช้แต่งระหว่างที่งานทำอยู่ = ของผู้ใช้ ไม่ทับ
fn save(conn: &Connection, event_id: &str, preset: &Preset, edits: Vec<(String, EditSettings)>) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    let now = util::now();
    let mut saved = Vec::with_capacity(edits.len());
    for (photo_id, settings) in edits {
        let edit_id = util::new_id();
        let n = tx.execute(
            "INSERT INTO photo_edits(photo_id, edit_id, settings, updated_at)
             SELECT id, ?2, ?3, ?4 FROM photos WHERE id = ?1 ON CONFLICT(photo_id) DO NOTHING",
            params![photo_id, edit_id, serde_json::to_string(&settings)?, now],
        )?;
        if n > 0 {
            saved.push((photo_id, edit_id));
        }
    }
    if !saved.is_empty() {
        let event_title = tx.query_row("SELECT title FROM events WHERE id = ?1", [event_id], |r| r.get(0))?;
        let record = Record { event_id: event_id.into(), event_title, preset_name: preset.name.clone(), edits: saved };
        tx.execute(
            "INSERT INTO operations(id, kind, summary, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![util::new_id(), KIND, serde_json::to_string(&record)?, now],
        )?;
    }
    db::bump_revision(&tx)?;
    tx.commit()?;
    Ok(())
}

/// เลิกทำทั้งชุด (ใน transaction ของ [`crate::split::undo`]): รูปที่ยังเป็นอย่างที่รายการนี้แต่งไว้กลับเป็นยังไม่ได้แต่ง ·
/// รูปที่ผู้ใช้แต่งต่อคงไว้ — คืนการแต่งที่ลบ (รูป, `edit_id`) และจำนวนรูปที่คงไว้
pub(crate) fn undo(tx: &Connection, summary: &str) -> Result<(Vec<(String, String)>, usize)> {
    let record: Record = serde_json::from_str(summary)?;
    let total = record.edits.len();
    let mut removed = Vec::with_capacity(total);
    for (photo_id, edit_id) in record.edits {
        if tx.execute("DELETE FROM photo_edits WHERE photo_id = ?1 AND edit_id = ?2", params![photo_id, edit_id])? > 0 {
            removed.push((photo_id, edit_id));
        }
    }
    if removed.is_empty() {
        return Err(AppError::new("VERSION_CONFLICT", "ทุกรูปในชุดนี้ถูกแต่งต่อหรือเปลี่ยนกลับไปแล้ว จึงไม่มีรูปให้เลิกทำ"));
    }
    let kept = total - removed.len();
    Ok((removed, kept))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(auto: Option<f64>, time: (u32, u32), f: (u32, u32), iso: u16) -> raw::RawInfo {
        raw::RawInfo {
            width: 1,
            height: 1,
            exif: Default::default(),
            make: String::new(),
            model: String::new(),
            shot: raw::Shot { exposure_time: Some(time), fnumber: Some(f), iso: Some(iso), ..Default::default() },
            white_xy: None,
            auto_temperature: auto,
            lens: None,
        }
    }

    #[test]
    fn only_daylight_pictures_the_camera_saw_as_too_warm_get_cooler() {
        let noon = |auto| daylight_temperature(&shot(auto, (1, 1000), (28, 10), 100)); // EV 13
        assert_eq!(noon(Some(-40.0)), -40.0);
        assert_eq!(noon(Some(-10.0)), 0.0, "ต่างเล็กน้อย = ความตั้งใจของผู้ถ่าย");
        assert_eq!(noon(Some(30.0)), 0.0, "ไม่ทำให้อุ่นขึ้น");
        assert_eq!(noon(None), 0.0, "กล้องไม่ได้บอก");
        assert!((-22.0..-10.0).contains(&noon(Some(-22.5))), "ค่อย ๆ เพิ่ม");
        assert_eq!(noon(Some(-400.0)), -100.0, "ไม่เกินช่วงของแถบ");
        // ในร่มหรือเย็นมาก: แสงน้อย
        assert_eq!(daylight_temperature(&shot(Some(-40.0), (1, 125), (28, 10), 800)), 0.0);
        let mut unknown = shot(Some(-40.0), (1, 1000), (28, 10), 100);
        unknown.shot.iso = None;
        assert_eq!(daylight_temperature(&unknown), 0.0, "ไม่รู้ความสว่างจริง");
    }
}
