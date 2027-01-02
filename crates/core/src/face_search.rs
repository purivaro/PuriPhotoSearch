//! ค้นด้วยใบหน้าตัวอย่าง (Blueprint S07 / 11.6 — DECISIONS ข้อ 47)
//!
//! ตัวอย่างมาจากสองทาง: ไฟล์ภาพนอกคลังที่ผู้ใช้เลือก (ตรวจหาใบหน้าในหน่วยความจำ ไม่เขียนอะไรลงคลังหรือดิสก์)
//! หรือใบหน้าหนึ่งใบในคลัง · ผลคือรูปที่มีใบหน้าคล้ายตัวอย่าง เก็บใน `temp.face_hits` ของการเชื่อมต่อ UI
//! ให้ `catalog::query_photos` กรองด้วย `faceSearch` — ตัวกรองกิจกรรม/วันที่ เลือกทั้งหมด และส่งออก จึงใช้ของเดิมได้
//! มีผลค้นครั้งละชุดเดียว: ค้นใหม่แล้ว token เดิมไม่ตรงกับแถวใด (ผลว่าง) ไม่ใช่กลายเป็น "ไม่กรอง"

use crate::catalog::{fill_covers, PersonRef, PERSON_COVER_SQL};
use crate::error::{AppError, Result};
use crate::faces::BBox;
use crate::review::{dot, level, normalize, CLOSE_MIN, MIN_DETECTION_SCORE, SUGGEST_MIN};
use crate::{ai, db, media, util, App};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// ด้านยาวของภาพตัวอย่างที่ส่งให้หน้าจอ
const PREVIEW_EDGE: u32 = 1280;
const MAX_SAMPLE_BYTES: u64 = 80 * 1024 * 1024;
/// ใบหน้าตัวอย่างที่ด้านสั้นของกรอบเล็กกว่านี้ (พิกเซลของภาพเต็ม) เล็กเกินจะเทียบได้แม่น — ยังค้นได้ แต่เตือน
const SMALL_FACE_PX: f64 = 48.0;
/// จำนวนผลค้นล่าสุดที่เก็บไว้ใน `temp.face_hits` — ต้องมากกว่าจำนวนการค้นที่ซ้อนกันได้จริง (ผู้ใช้กดเปลี่ยนใบหน้าในภาพหมู่รัว ๆ):
/// ถ้าผลที่หน้าจอกำลังแสดงถูกทิ้งเพราะการค้นอื่นที่เสร็จทีหลัง จะได้ "พบ N รูป" เหนือตารางว่าง · แถวเล็ก (รูปละแถวต่อการค้น)
const KEPT_SEARCHES: i64 = 16;

/// ภาพตัวอย่างนอกคลังของรอบนี้: อยู่ในหน่วยความจำจนกว่าจะเลือกภาพใหม่หรือปิดแอป
#[derive(Default)]
pub struct State {
    sample: Option<Arc<Sample>>,
}

struct Sample {
    id: String,
    filename: String,
    preview: Vec<u8>,
    width: u32,
    height: u32,
    space: &'static str,
    faces: Vec<SampleFace>,
}

struct SampleFace {
    bbox: BBox,
    weak: bool,
    vector: Vec<f32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceQuery {
    query_id: String,
    filename: String,
    /// path ของ asset (`facequery/{id}`) — ภาพย่อจากหน่วยความจำ
    preview_asset: String,
    width: u32,
    height: u32,
    faces: Vec<QueryFace>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct QueryFace {
    index: usize,
    bbox: BBox,
    /// เล็กหรือไม่ชัด: ผลอาจคลาดเคลื่อน
    weak: bool,
}

impl Sample {
    fn describe(&self) -> FaceQuery {
        FaceQuery {
            query_id: self.id.clone(),
            filename: self.filename.clone(),
            preview_asset: format!("facequery/{}", self.id),
            width: self.width,
            height: self.height,
            faces: self
                .faces
                .iter()
                .enumerate()
                .map(|(index, f)| QueryFace { index, bbox: f.bbox, weak: f.weak })
                .collect(),
        }
    }
}

fn model_not_ready(app: &App) -> AppError {
    let reason = ai::status(app).map(|s| s.reason).unwrap_or_default();
    AppError::new("MODEL_NOT_READY", format!("ยังค้นด้วยใบหน้าไม่ได้: {reason}")).next("install_model")
}

fn current(app: &App, query_id: &str) -> Result<Arc<Sample>> {
    app.face_search.lock().unwrap_or_else(|e| e.into_inner()).sample.clone().filter(|s| s.id == query_id).ok_or_else(
        || AppError::new("QUERY_EXPIRED", "ภาพตัวอย่างนี้ไม่อยู่แล้ว (แอปเก็บไว้เฉพาะระหว่างที่ค้น ไม่บันทึกลงคลัง) เลือกภาพตัวอย่างอีกครั้ง"),
    )
}

/// ตรวจหาใบหน้าในไฟล์ภาพที่ผู้ใช้เลือก แล้วเก็บไว้ในหน่วยความจำให้เลือกหนึ่งใบไปค้น — ไม่แตะคลังและไม่เขียนดิสก์
pub fn prepare(app: &App, path: &str) -> Result<FaceQuery> {
    let analyzer = app.ai.analyzer().ok_or_else(|| model_not_ready(app))?;
    let space = app.ai.space().ok_or_else(|| model_not_ready(app))?;
    let unsupported =
        || AppError::new("UNSUPPORTED_FORMAT", "เปิดภาพนี้ไม่ได้ ภาพตัวอย่างต้องเป็นไฟล์ JPEG HEIC หรือ PNG ที่ไม่เสียหาย");
    let p = Path::new(path);
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !media::SUPPORTED_EXTS.contains(&ext.as_str()) {
        return Err(unsupported());
    }
    let meta = std::fs::metadata(p).map_err(|_| AppError::new("SOURCE_UNAVAILABLE", "ไม่พบไฟล์ภาพตัวอย่าง"))?;
    if !meta.is_file() {
        return Err(unsupported());
    }
    if meta.len() > MAX_SAMPLE_BYTES {
        return Err(AppError::new("UNSUPPORTED_FORMAT", "ไฟล์ภาพตัวอย่างใหญ่เกินไป (เกิน 80 MB)"));
    }
    let bytes = std::fs::read(p)?;
    let upright = media::decode_upright(&bytes, PREVIEW_EDGE).map_err(|_| unsupported())?;
    let (width, height) = media::upright_dimensions(&bytes).unwrap_or((upright.width(), upright.height()));
    let shown = if upright.width().max(upright.height()) > PREVIEW_EDGE {
        upright.thumbnail(PREVIEW_EDGE, PREVIEW_EDGE)
    } else {
        upright
    };
    let mut preview = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut preview, 85)
        .encode_image(&shown.into_rgb8())
        .map_err(AppError::internal)?;

    // ไม่ถือฐานข้อมูลระหว่างที่โมเดลทำงาน: หน้าจออื่นยังตอบได้
    let found = analyzer.analyze(&bytes)?;
    if found.is_empty() {
        return Err(AppError::new("NO_FACE", "ไม่พบใบหน้าในภาพนี้ ลองภาพที่เห็นหน้าตรง ชัด และใบหน้าไม่เล็กเกินไป"));
    }
    let faces = found
        .into_iter()
        .map(|f| {
            let short = (f.bbox.w * f64::from(width)).min(f.bbox.h * f64::from(height));
            SampleFace {
                bbox: f.bbox,
                weak: f64::from(f.score) < MIN_DETECTION_SCORE || short < SMALL_FACE_PX,
                vector: normalize(f.embedding),
            }
        })
        .collect();
    let sample = Arc::new(Sample {
        id: util::new_id(),
        filename: util::file_name(p),
        preview: preview.into_inner(),
        width,
        height,
        space,
        faces,
    });
    let out = sample.describe();
    app.face_search.lock().unwrap_or_else(|e| e.into_inner()).sample = Some(sample);
    Ok(out)
}

/// ภาพตัวอย่างที่เตรียมไว้ (สำหรับกลับมาเลือกใบหน้าอื่น); QUERY_EXPIRED เมื่อไม่อยู่แล้ว
pub fn get(app: &App, query_id: &str) -> Result<FaceQuery> {
    Ok(current(app, query_id)?.describe())
}

/// ภาพย่อของภาพตัวอย่าง (asset `facequery/{id}`) จากหน่วยความจำ
pub fn preview(app: &App, query_id: &str) -> Result<Vec<u8>> {
    Ok(current(app, query_id)?.preview.clone())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunArgs {
    /// ภาพตัวอย่างนอกคลัง (จาก [`prepare`]) + ใบหน้าที่ผู้ใช้เลือก
    pub query_id: Option<String>,
    pub face_index: Option<usize>,
    /// หรือใบหน้าหนึ่งใบในคลัง
    pub face_id: Option<String>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Source {
    #[serde(rename_all = "camelCase")]
    ExternalReference { query_id: String, filename: String, preview_asset: String, face_index: usize, bbox: BBox },
    #[serde(rename_all = "camelCase")]
    CatalogFace {
        face_id: String,
        photo_id: String,
        filename: String,
        /// ชื่อที่ยืนยันแล้วของใบหน้าตัวอย่าง (ถ้ามี)
        person: Option<PersonRef>,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HitPerson {
    person: PersonRef,
    photos: i64,
    /// true = ผู้ใช้ยืนยันชื่อแล้ว · false = AI เสนอ (ยังไม่มีใครยืนยัน)
    confirmed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SearchCoverage {
    /// ใบหน้าในคลังที่นำมาเทียบ
    searched_faces: i64,
    /// รูปที่ยังไม่ได้วิเคราะห์ใบหน้า (ยังค้นไม่ถึง)
    pending_photos: i64,
    /// ใบหน้าที่วิเคราะห์ไว้ด้วยตัววิเคราะห์รุ่นอื่น เทียบกับตัวอย่างนี้ไม่ได้
    incompatible_faces: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceSearch {
    /// ใส่ใน `query_photos.faceSearch`; ใช้ได้จนกว่าจะค้นครั้งถัดไปหรือปิดแอป
    token: String,
    source: Source,
    /// ใบหน้าตัวอย่างเล็กหรือไม่ชัด
    weak_query: bool,
    photos: i64,
    close_photos: i64,
    /// ชื่อของใบหน้าที่พบ: ยืนยันแล้วกับที่ AI เสนอแยกกัน
    people: Vec<HitPerson>,
    unnamed_photos: i64,
    coverage: SearchCoverage,
    data_revision: i64,
}

struct Hit {
    revision_id: String,
    face_id: String,
    score: f32,
}

/// ใบหน้าที่คล้ายที่สุดของแต่ละรูป (cosine ≥ [`SUGGEST_MIN`]) และจำนวนใบหน้าที่นำมาเทียบ
/// ใบหน้าที่ตัวตรวจไม่มั่นใจ (คะแนนต่ำกว่า [`MIN_DETECTION_SCORE`]) ไม่นำมาเทียบ เหมือนกติกาเสนอชื่อ (DECISIONS ข้อ 9)
fn scan(conn: &Connection, space: &str, query: &[f32]) -> Result<(HashMap<String, Hit>, i64)> {
    let mut stmt = conn.prepare(
        "SELECT p.id, f.photo_revision_id, f.id, fe.vector
         FROM faces f
         JOIN photos p ON p.current_revision_id = f.photo_revision_id AND p.catalog_state = 'active'
         JOIN face_embeddings fe ON fe.face_id = f.id AND fe.space = ?1
         WHERE f.status = 'active' AND COALESCE(f.score, 1) >= ?2
           AND EXISTS (SELECT 1 FROM event_photos ep JOIN events e ON e.id = ep.event_id
                       WHERE ep.photo_id = p.id AND e.catalog_state = 'active' AND e.kind = 'event')",
    )?;
    let mut rows = stmt.query(params![space, MIN_DETECTION_SCORE])?;
    let mut best: HashMap<String, Hit> = HashMap::new();
    let mut searched = 0i64;
    while let Some(row) = rows.next()? {
        searched += 1;
        let vector = normalize(ai::from_blob(row.get_ref(3)?.as_blob().map_err(AppError::internal)?));
        if vector.len() != query.len() {
            continue;
        }
        let score = dot(query, &vector);
        if score < SUGGEST_MIN {
            continue;
        }
        let photo_id: String = row.get(0)?;
        let face_id: String = row.get(2)?;
        // คะแนนเท่ากัน: ใช้ใบหน้าที่ id น้อยกว่า ผลจึงเหมือนเดิมทุกครั้ง
        let better = best.get(&photo_id).is_none_or(|h| score > h.score || (score == h.score && face_id < h.face_id));
        if better {
            best.insert(photo_id, Hit { revision_id: row.get(1)?, face_id, score });
        }
    }
    Ok((best, searched))
}

fn coverage(conn: &Connection, space: &str, searched_faces: i64) -> Result<SearchCoverage> {
    let pending_photos = conn.query_row(
        "SELECT COUNT(*) FROM photos p JOIN photo_revisions r ON r.id = p.current_revision_id
         WHERE p.catalog_state = 'active' AND r.face_status = 'not_analyzed'
           AND EXISTS (SELECT 1 FROM event_photos ep JOIN events e ON e.id = ep.event_id
                       WHERE ep.photo_id = p.id AND e.catalog_state = 'active' AND e.kind = 'event')",
        [],
        |r| r.get(0),
    )?;
    let incompatible_faces = conn.query_row(
        "SELECT COUNT(*) FROM faces f
         JOIN photos p ON p.current_revision_id = f.photo_revision_id AND p.catalog_state = 'active'
         WHERE f.status = 'active'
           AND EXISTS (SELECT 1 FROM face_embeddings x WHERE x.face_id = f.id)
           AND NOT EXISTS (SELECT 1 FROM face_embeddings x WHERE x.face_id = f.id AND x.space = ?1)",
        [space],
        |r| r.get(0),
    )?;
    Ok(SearchCoverage { searched_faces, pending_photos, incompatible_faces })
}

/// เวกเตอร์ของใบหน้าในคลัง: ที่วิเคราะห์ไว้แล้ว หรือ (กรอบที่วาดเอง) สร้างจากภาพครอปตอนนี้โดยไม่บันทึก
fn catalog_query(app: &App, face_id: &str) -> Result<(Source, Vec<f32>, &'static str)> {
    let space = app.ai.space().ok_or_else(|| model_not_ready(app))?;
    let found = {
        let conn = app.db();
        let sql = format!(
            "SELECT p.id, l.filename,
                    (SELECT x.vector FROM face_embeddings x WHERE x.face_id = f.id AND x.space = ?2),
                    pe.id, pe.display_name, {PERSON_COVER_SQL}
             FROM faces f
             JOIN photos p ON p.current_revision_id = f.photo_revision_id AND p.catalog_state = 'active'
             JOIN photo_locations l ON l.photo_id = p.id
             LEFT JOIN face_assignments a ON a.face_id = f.id AND a.revoked_at IS NULL
             LEFT JOIN persons pe ON pe.id = a.person_id
             WHERE f.id = ?1 AND f.status = 'active'"
        );
        conn.query_row(&sql, params![face_id, space], |r| {
            let person = match r.get::<_, Option<String>>(3)? {
                Some(id) => Some(PersonRef::new(id, r.get(4)?, r.get(5)?)),
                None => None,
            };
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<Vec<u8>>>(2)?, person))
        })
        .optional()?
    };
    let (photo_id, filename, blob, person) = found.ok_or_else(|| AppError::not_found("ใบหน้า"))?;
    let vector = match blob {
        Some(blob) => ai::from_blob(&blob),
        None => {
            let unusable =
                || AppError::new("NO_FACE", "ใช้ใบหน้านี้ค้นไม่ได้: ตัววิเคราะห์อ่านใบหน้าจากกรอบนี้ไม่ออก ลองใบหน้าที่เห็นชัดกว่านี้");
            let analyzer = app.ai.analyzer().ok_or_else(|| model_not_ready(app))?;
            let crop = crate::assets::resolve(app, &format!("face/{face_id}"))?;
            analyzer.embed_crop(&crop.bytes)?.ok_or_else(unusable)?
        }
    };
    Ok((Source::CatalogFace { face_id: face_id.to_string(), photo_id, filename, person }, normalize(vector), space))
}

fn people_of_hits(conn: &Connection, token: &str) -> Result<Vec<HitPerson>> {
    let mut out = vec![];
    for (join, confirmed) in [
        ("JOIN face_assignments a ON a.face_id = h.face_id AND a.revoked_at IS NULL JOIN persons pe ON pe.id = a.person_id", true),
        ("JOIN temp.ai_matches m ON m.face_id = h.face_id JOIN persons pe ON pe.id = m.person_id", false),
    ] {
        let sql = format!(
            "SELECT pe.id, pe.display_name, {PERSON_COVER_SQL}, COUNT(*) AS n
             FROM temp.face_hits h {join} WHERE h.token = ?1 GROUP BY pe.id ORDER BY n DESC, pe.name_key, pe.id"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([token], |r| {
            Ok(HitPerson { person: PersonRef::new(r.get(0)?, r.get(1)?, r.get(2)?), photos: r.get(3)?, confirmed })
        })?;
        for row in rows {
            out.push(row?);
        }
    }
    Ok(out)
}

/// ค้นรูปที่มีใบหน้าคล้ายตัวอย่าง แล้วเก็บผลให้ `query_photos` ใช้ผ่าน token ที่คืน
pub fn run(app: &App, args: &RunArgs) -> Result<FaceSearch> {
    let (source, query, space, weak_query) = match (&args.query_id, &args.face_id) {
        (Some(query_id), None) => {
            let sample = current(app, query_id)?;
            let index = args.face_index.ok_or_else(|| AppError::invalid("เลือกใบหน้าในภาพตัวอย่างก่อนค้น"))?;
            let face = sample.faces.get(index).ok_or_else(|| AppError::invalid("ไม่มีใบหน้านี้ในภาพตัวอย่าง"))?;
            let source = Source::ExternalReference {
                query_id: sample.id.clone(),
                filename: sample.filename.clone(),
                preview_asset: format!("facequery/{}", sample.id),
                face_index: index,
                bbox: face.bbox,
            };
            (source, face.vector.clone(), sample.space, face.weak)
        }
        (None, Some(face_id)) => {
            let (source, vector, space) = catalog_query(app, face_id)?;
            (source, vector, space, false)
        }
        _ => return Err(AppError::invalid("เลือกภาพตัวอย่างหรือใบหน้าในคลังอย่างใดอย่างหนึ่ง")),
    };
    if app.ai.space().is_some_and(|active| active != space) {
        // ตัววิเคราะห์ถูกเปลี่ยนรุ่นหลังเตรียมภาพตัวอย่าง: เวกเตอร์เทียบข้ามรุ่นไม่ได้
        return Err(AppError::new("QUERY_EXPIRED", "ตัววิเคราะห์ใบหน้าเปลี่ยนรุ่นแล้ว เลือกภาพตัวอย่างอีกครั้ง"));
    }

    // อ่านเวกเตอร์ทั้งคลังด้วยการเชื่อมต่อแยก: หน้าจออื่นไม่ต้องรอ
    let (hits, searched) = {
        let reader = db::connect(&app.db_path)?;
        scan(&reader, space, &query)?
    };
    // ชื่อที่ AI เสนอของใบหน้าที่พบ มาจากตารางเดียวกับหน้าอื่น
    crate::review::ensure_matches(app)?;

    // ผลเก็บแยกตาม token และเก็บไว้ไม่กี่ชุดล่าสุด: การค้นสองครั้งที่ซ้อนกัน (ผู้ใช้เปลี่ยนใบหน้าระหว่างที่ครั้งก่อนยังไม่เสร็จ)
    // เสร็จสลับลำดับกันได้โดยผลของอีกครั้งไม่หาย — token เป็น UUIDv7 จึงเรียงตามเวลาได้
    let token = util::new_id();
    let conn = app.db();
    let tx = conn.unchecked_transaction()?;
    {
        let mut insert = tx.prepare(
            "INSERT INTO temp.face_hits(photo_id, revision_id, token, face_id, score) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for (photo_id, hit) in &hits {
            insert.execute(params![photo_id, hit.revision_id, token, hit.face_id, f64::from(hit.score)])?;
        }
    }
    tx.execute(
        "DELETE FROM temp.face_hits WHERE token NOT IN
           (SELECT token FROM temp.face_hits GROUP BY token ORDER BY token DESC LIMIT ?1)",
        [KEPT_SEARCHES],
    )?;
    tx.commit()?;

    let people = people_of_hits(&conn, &token)?;
    let photos = hits.len() as i64;
    let named: i64 = people.iter().map(|p| p.photos).sum();
    Ok(FaceSearch {
        token,
        source,
        weak_query,
        photos,
        close_photos: hits.values().filter(|h| h.score >= CLOSE_MIN).count() as i64,
        unnamed_photos: photos - named,
        people,
        coverage: coverage(&conn, space, searched)?,
        data_revision: db::data_revision(&conn)?,
    })
}

/// ป้ายของรูปในผลค้น: ใบหน้าที่ตรงกับตัวอย่าง ระดับความใกล้เคียง และชื่อของใบหน้านั้น (ยืนยันแล้ว / AI เสนอ)
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceMatch {
    pub face_id: String,
    /// close = ใกล้เคียงมาก · check = ควรตรวจสอบ (ไม่ใช่โอกาสถูกเป็นร้อยละ)
    pub level: &'static str,
    pub person: Option<PersonRef>,
    pub suggested: Option<PersonRef>,
}

/// ป้ายของรูปชุดหนึ่ง (photo id → ป้าย) ตามผลค้นของ `token`
pub(crate) fn matches_for(conn: &Connection, token: &str, photo_ids: &[String]) -> Result<HashMap<String, FaceMatch>> {
    if photo_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let marks = vec!["?"; photo_ids.len()].join(", ");
    let sql = format!(
        "SELECT h.photo_id, h.face_id, h.score,
                pe.id, pe.display_name, sp.id, sp.display_name
         FROM temp.face_hits h
         LEFT JOIN face_assignments a ON a.face_id = h.face_id AND a.revoked_at IS NULL
         LEFT JOIN persons pe ON pe.id = a.person_id
         LEFT JOIN temp.ai_matches m ON m.face_id = h.face_id
         LEFT JOIN persons sp ON sp.id = m.person_id
         WHERE h.token = ? AND h.photo_id IN ({marks})"
    );
    let mut stmt = conn.prepare(&sql)?;
    let args = std::iter::once(token.to_string()).chain(photo_ids.iter().cloned());
    let rows = stmt.query_map(rusqlite::params_from_iter(args), |r| {
        let person = |at: usize| -> rusqlite::Result<Option<PersonRef>> {
            Ok(match r.get::<_, Option<String>>(at)? {
                Some(id) => Some(PersonRef::new(id, r.get(at + 1)?, None)),
                None => None,
            })
        };
        Ok((
            r.get::<_, String>(0)?,
            FaceMatch {
                face_id: r.get(1)?,
                level: level(r.get::<_, f64>(2)? as f32),
                person: person(3)?,
                suggested: person(5)?,
            },
        ))
    })?;
    let mut found: HashMap<String, FaceMatch> = rows.collect::<rusqlite::Result<_>>()?;
    fill_covers(conn, found.values_mut().flat_map(|m| m.person.iter_mut().chain(m.suggested.iter_mut())))?;
    Ok(found)
}
