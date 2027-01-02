//! บุคคล กลุ่ม ปักหมุด เปิดล่าสุด และดูข้อมูลเร็ว (Blueprint หมวด 6.5, 11.7)
//! ชื่อไม่ใช่ key: บุคคลชื่อซ้ำกันได้ ทุกอย่างอ้างด้วย ID

use crate::catalog::{self, PersonRef, PhotoResult, SearchParams, PERSON_COVER_SQL};
use crate::error::{AppError, Result};
use crate::import::{remember, replay};
use crate::{db, util, App};
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const MAX_NAME_CHARS: usize = 120;
const RECENT_KEEP: i64 = 50;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSummary {
    pub id: String,
    pub name: String,
    pub member_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonSummary {
    #[serde(flatten)]
    pub person: PersonRef,
    pub nickname: Option<String>,
    pub confirmed_photo_count: i64,
    /// รูปที่ AI จัดให้คนนี้และยังไม่มีคำยืนยันของคนนี้ในรูปนั้น (0 จนกว่า `review::ensure_matches` จะถูกเรียก)
    pub ai_photo_count: i64,
    pub pinned: bool,
    pub groups: Vec<GroupRef>,
    pub archived: bool,
    pub record_version: i64,
    /// รูปของคนนี้ (ยืนยันแล้ว + AI จัดให้) ที่ยังไม่ได้แต่งในแอป — มีเฉพาะรายชื่อบนหน้าหลัก (แต่งตามคน — DECISIONS ข้อ 32)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unedited_photo_count: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonEventCount {
    pub event_id: String,
    pub title: String,
    pub event_date: Option<String>,
    pub photo_count: i64,
    pub cover_photo_id: Option<String>,
    /// รุ่นของภาพย่อ และส่วนของรูปปกที่การ์ดต้องไม่ตัดออก (ใบหน้าในรูป) — แบบเดียวกับการ์ดกิจกรรม
    pub cover_version: Option<String>,
    pub cover_focus: Option<crate::catalog::CoverFocus>,
    /// ไฟล์ของรูปปกบนการ์ดนี้ไม่อยู่ที่เดิมแล้ว (ตรวจสด) — โฟลเดอร์หายทั้งโฟลเดอร์ก็เป็นจริงด้วย ผู้เรียกดู `sourceAvailable` ของกิจกรรมประกอบ
    pub cover_file_missing: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoappearanceItem {
    pub person: PersonSummary,
    pub shared_photo_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonDetail {
    #[serde(flatten)]
    pub summary: PersonSummary,
    pub aliases: Vec<String>,
    pub notes: String,
    pub confirmed_event_count: i64,
    pub has_confirmed_faces: bool,
    pub events: Vec<PersonEventCount>,
    pub coappearances: Vec<CoappearanceItem>,
    /// รูปที่ผู้ใช้แจ้งว่าไม่ใช่คนนี้ (คืนได้จากหน้ารายละเอียดบุคคล)
    pub rejected_photo_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickView {
    pub person: PersonSummary,
    pub confirmed_event_count: i64,
    pub has_confirmed_faces: bool,
    pub notes: String,
    pub recent_photos: Vec<PhotoResult>,
    pub coappearances: Vec<CoappearanceItem>,
    pub scope: &'static str,
    pub data_revision: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomePeople {
    pub tab: String,
    pub pinned: Vec<PersonSummary>,
    pub recent: Vec<PersonSummary>,
}

/// จำนวนรูป = COUNT(DISTINCT photo) จากใบหน้าที่ยืนยันแล้วและยังมีผล — คนเดียวหลายหน้าในภาพเดียวนับครั้งเดียว
fn person_select() -> String {
    format!(
        "SELECT pe.id, pe.display_name, {PERSON_COVER_SQL}, pe.nickname,
           (SELECT COUNT(DISTINCT v.photo_id) FROM v_confirmed v WHERE v.person_id = pe.id),
           EXISTS(SELECT 1 FROM pinned_persons pp WHERE pp.person_id = pe.id),
           pe.catalog_state = 'archived', pe.record_version,
           (SELECT COUNT(DISTINCT m.revision_id) FROM temp.ai_matches m WHERE m.person_id = pe.id AND m.in_job = 0 AND NOT EXISTS (
              SELECT 1 FROM v_confirmed v WHERE v.person_id = pe.id AND v.revision_id = m.revision_id))
         FROM persons pe"
    )
}

fn person_from_row(r: &rusqlite::Row) -> rusqlite::Result<PersonSummary> {
    Ok(PersonSummary {
        person: PersonRef::new(r.get(0)?, r.get(1)?, r.get(2)?),
        nickname: r.get(3)?,
        confirmed_photo_count: r.get(4)?,
        ai_photo_count: r.get(8)?,
        pinned: r.get(5)?,
        groups: vec![],
        archived: r.get(6)?,
        record_version: r.get(7)?,
        unedited_photo_count: None,
    })
}

fn attach_groups(conn: &Connection, people: &mut [PersonSummary]) -> Result<()> {
    if people.is_empty() {
        return Ok(());
    }
    let mut map: HashMap<String, Vec<GroupRef>> = HashMap::new();
    let mut stmt = conn.prepare("SELECT pg.person_id, g.id, g.name FROM person_groups pg JOIN groups g ON g.id = pg.group_id ORDER BY g.name_key")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, GroupRef { id: r.get(1)?, name: r.get(2)? })))? {
        let (person_id, group) = row?;
        map.entry(person_id).or_default().push(group);
    }
    for p in people {
        p.groups = map.remove(&p.person.id).unwrap_or_default();
    }
    Ok(())
}

fn query_people(conn: &Connection, tail: &str, args: Vec<Value>) -> Result<Vec<PersonSummary>> {
    let sql = format!("{} {tail}", person_select());
    let mut people: Vec<PersonSummary> =
        conn.prepare(&sql)?.query_map(params_from_iter(args), person_from_row)?.collect::<rusqlite::Result<_>>()?;
    attach_groups(conn, &mut people)?;
    Ok(people)
}

pub fn summary(conn: &Connection, person_id: &str) -> Result<PersonSummary> {
    query_people(conn, "WHERE pe.id = ?1", vec![Value::Text(person_id.to_string())])?
        .pop()
        .ok_or_else(|| AppError::not_found("บุคคล"))
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ListArgs {
    pub text: Option<String>,
    pub include_archived: bool,
    pub group_id: Option<String>,
    pub pinned_only: bool,
}

pub fn list(conn: &Connection, a: &ListArgs) -> Result<Vec<PersonSummary>> {
    let mut sql = String::from("WHERE 1 = 1");
    let mut args: Vec<Value> = vec![];
    if !a.include_archived {
        sql.push_str(" AND pe.catalog_state = 'active'");
    }
    if let Some(t) = a.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        args.push(Value::Text(util::like_pattern(t)));
        let n = args.len();
        sql.push_str(&format!(
            " AND (pe.name_key LIKE ?{n} ESCAPE '\\' OR pe.nickname LIKE ?{n} ESCAPE '\\'
               OR EXISTS(SELECT 1 FROM person_aliases pa WHERE pa.person_id = pe.id AND pa.alias_key LIKE ?{n} ESCAPE '\\'))"
        ));
    }
    if let Some(g) = &a.group_id {
        args.push(Value::Text(g.clone()));
        sql.push_str(&format!(
            " AND EXISTS(SELECT 1 FROM person_groups pg WHERE pg.person_id = pe.id AND pg.group_id = ?{})",
            args.len()
        ));
    }
    if a.pinned_only {
        sql.push_str(" AND EXISTS(SELECT 1 FROM pinned_persons pp WHERE pp.person_id = pe.id)");
    }
    sql.push_str(" ORDER BY pe.name_key, pe.id");
    query_people(conn, &sql, args)
}

/// คนที่ปรากฏร่วมในภาพกับ A: นับรูปไม่ซ้ำจากใบหน้ายืนยันแล้วเท่านั้น ไม่รวม A เองและคนที่เก็บไว้
pub fn coappearances(conn: &Connection, person_id: &str, limit: i64) -> Result<Vec<CoappearanceItem>> {
    let counts: Vec<(String, i64)> = conn
        .prepare(
            "SELECT b.person_id, COUNT(DISTINCT b.photo_id) AS n
             FROM v_confirmed a JOIN v_confirmed b ON b.photo_id = a.photo_id AND b.person_id <> a.person_id
             JOIN persons pe ON pe.id = b.person_id AND pe.catalog_state = 'active'
             WHERE a.person_id = ?1 GROUP BY b.person_id ORDER BY n DESC, pe.name_key, pe.id LIMIT ?2",
        )?
        .query_map(params![person_id, limit], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    counts
        .into_iter()
        .map(|(id, n)| Ok(CoappearanceItem { person: summary(conn, &id)?, shared_photo_count: n }))
        .collect()
}

/// รูปของบุคคลหนึ่ง (?1) แยกตามกิจกรรม: ที่ยืนยันแล้ว รวมกับที่ AI จัดให้ (`temp.ai_matches`) — ไม่รวมรูปในงานแต่งภาพ
const PERSON_PHOTOS_CTE: &str = "WITH mine(photo_id, event_id) AS (
       SELECT v.photo_id, v.event_id FROM v_confirmed v WHERE v.person_id = ?1
       UNION
       SELECT p.id, ep.event_id FROM temp.ai_matches m
       JOIN photos p ON p.current_revision_id = m.revision_id AND p.catalog_state = 'active'
       JOIN event_photos ep ON ep.photo_id = p.id
       JOIN events e ON e.id = ep.event_id AND e.catalog_state = 'active' AND e.kind = 'event'
       WHERE m.person_id = ?1)";

/// แบบเดียวกัน เฉพาะในกิจกรรมหรืองานแต่งภาพที่ระบุ (?2)
const PERSON_PHOTOS_IN_EVENT_CTE: &str = "WITH mine(photo_id, event_id) AS (
       SELECT v.photo_id, v.event_id FROM v_confirmed_all v WHERE v.person_id = ?1 AND v.event_id = ?2
       UNION
       SELECT p.id, ep.event_id FROM temp.ai_matches m
       JOIN photos p ON p.current_revision_id = m.revision_id AND p.catalog_state = 'active'
       JOIN event_photos ep ON ep.photo_id = p.id AND ep.event_id = ?2
       WHERE m.person_id = ?1)";

/// ตาราง `mine` ของรูปที่จะส่งออกแยกตามบุคคล: ทั้งคลัง หรือในกิจกรรม/งานแต่งภาพเดียว (ผู้เรียกผูก ?1 = บุคคล, ?2 = กิจกรรมหรือ NULL)
pub(crate) fn person_photos_cte(in_event: bool) -> &'static str {
    if in_event {
        PERSON_PHOTOS_IN_EVENT_CTE
    } else {
        PERSON_PHOTOS_CTE
    }
}

fn event_count(conn: &Connection, person_id: &str) -> Result<i64> {
    Ok(conn.query_row(&format!("{PERSON_PHOTOS_CTE} SELECT COUNT(DISTINCT event_id) FROM mine"), [person_id], |r| {
        r.get(0)
    })?)
}

pub fn get(conn: &Connection, person_id: &str) -> Result<PersonDetail> {
    let summary = summary(conn, person_id)?;
    let aliases = conn
        .prepare("SELECT alias FROM person_aliases WHERE person_id = ?1 ORDER BY alias_key")?
        .query_map([person_id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let notes: String = conn.query_row("SELECT notes FROM persons WHERE id = ?1", [person_id], |r| r.get(0))?;
    let events = conn
        .prepare(&format!(
            "{PERSON_PHOTOS_CTE}
             SELECT x.*, (SELECT l.os_path FROM photo_locations l WHERE l.photo_id = x.cover) FROM (
               SELECT e.id, e.title, e.event_date, COUNT(DISTINCT mine.photo_id), MIN(mine.photo_id) AS cover
               FROM mine JOIN events e ON e.id = mine.event_id GROUP BY e.id) x
             ORDER BY x.event_date IS NULL, x.event_date DESC, x.id DESC"
        ))?
        .query_map([person_id], |r| {
            let cover_path: Option<String> = r.get(5)?;
            Ok(PersonEventCount {
                event_id: r.get(0)?,
                title: r.get(1)?,
                event_date: r.get(2)?,
                photo_count: r.get(3)?,
                cover_photo_id: r.get(4)?,
                cover_version: None,
                cover_focus: None,
                cover_file_missing: cover_path.is_some_and(|p| crate::catalog::file_gone(&p)),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let events = events
        .into_iter()
        .map(|mut event: PersonEventCount| {
            if let Some(photo_id) = &event.cover_photo_id {
                (event.cover_version, event.cover_focus) = crate::catalog::cover_details(conn, photo_id)?;
            }
            Ok(event)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(PersonDetail {
        has_confirmed_faces: summary.confirmed_photo_count > 0,
        confirmed_event_count: events.len() as i64,
        coappearances: coappearances(conn, person_id, 24)?,
        rejected_photo_count: conn.query_row(
            &format!(
                "SELECT COUNT(DISTINCT p.id) FROM face_rejections x JOIN faces f ON f.id = x.face_id AND f.status = 'active'
                 JOIN photos p ON p.current_revision_id = f.photo_revision_id AND p.catalog_state = 'active'
                 JOIN event_photos ep ON ep.photo_id = p.id
                 JOIN events e ON e.id = ep.event_id AND e.catalog_state = 'active' AND e.kind = 'event'
                 WHERE x.person_id = ?1 AND {}",
                crate::catalog::REJECTION_OPEN
            ),
            [person_id],
            |r| r.get(0),
        )?,
        summary,
        aliases,
        notes,
        events,
    })
}

pub fn quick_view(conn: &Connection, person_id: &str) -> Result<QuickView> {
    let person = summary(conn, person_id)?;
    let notes: String = conn.query_row("SELECT notes FROM persons WHERE id = ?1", [person_id], |r| r.get(0))?;
    let recent = catalog::query_photos(
        conn,
        &SearchParams {
            person_ids: vec![person_id.to_string()],
            limit: Some(4),
            include_suggested: true,
            ..Default::default()
        },
    )?;
    Ok(QuickView {
        confirmed_event_count: event_count(conn, person_id)?,
        has_confirmed_faces: person.confirmed_photo_count > 0,
        notes,
        recent_photos: recent.items,
        coappearances: coappearances(conn, person_id, 8)?,
        scope: "all_events",
        data_revision: recent.data_revision,
        person,
    })
}

pub(crate) fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::invalid("ชื่อบุคคลต้องไม่ว่าง"));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(AppError::invalid(format!("ชื่อบุคคลยาวได้ไม่เกิน {MAX_NAME_CHARS} ตัวอักษร")));
    }
    Ok(name.to_string())
}

/// สร้างระเบียนบุคคล (ใช้ร่วมกับการตั้งชื่อจากใบหน้า)
pub(crate) fn insert_person(conn: &Connection, name: &str) -> Result<String> {
    let name = clean_name(name)?;
    let id = util::new_id();
    conn.execute(
        "INSERT INTO persons(id, display_name, name_key, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![id, name, util::text_key(&name), util::now()],
    )?;
    Ok(id)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveArgs {
    pub person_id: Option<String>,
    pub expected_version: Option<i64>,
    pub request_id: String,
    pub display_name: String,
    pub nickname: Option<String>,
    pub notes: Option<String>,
    pub aliases: Option<Vec<String>>,
    pub group_ids: Option<Vec<String>>,
}

pub fn save(app: &App, a: SaveArgs) -> Result<PersonDetail> {
    let detail = {
        let mut conn = app.db();
        if let Some(id) = replay::<String>(&conn, &a.request_id)? {
            return get(&conn, &id);
        }
        let name = clean_name(&a.display_name)?;
        let tx = conn.transaction()?;
        let id = match &a.person_id {
            Some(id) => {
                let current: i64 = tx
                    .query_row("SELECT record_version FROM persons WHERE id = ?1", [id], |r| r.get(0))
                    .optional()?
                    .ok_or_else(|| AppError::not_found("บุคคล"))?;
                if Some(current) != a.expected_version {
                    return Err(AppError::version_conflict());
                }
                tx.execute(
                    "UPDATE persons SET display_name = ?2, name_key = ?3, record_version = record_version + 1 WHERE id = ?1",
                    params![id, name, util::text_key(&name)],
                )?;
                id.clone()
            }
            None => insert_person(&tx, &name)?,
        };
        if a.person_id.is_none() || a.nickname.is_some() {
            let nick = a.nickname.as_deref().map(str::trim).filter(|n| !n.is_empty());
            if nick.is_some_and(|n| n.chars().count() > MAX_NAME_CHARS) {
                return Err(AppError::invalid("ชื่อเล่นยาวเกินไป"));
            }
            tx.execute("UPDATE persons SET nickname = ?2 WHERE id = ?1", params![id, nick])?;
        }
        if let Some(notes) = &a.notes {
            if notes.chars().count() > 5000 {
                return Err(AppError::invalid("หมายเหตุยาวได้ไม่เกิน 5,000 ตัวอักษร"));
            }
            tx.execute("UPDATE persons SET notes = ?2 WHERE id = ?1", params![id, notes])?;
        }
        if let Some(aliases) = &a.aliases {
            tx.execute("DELETE FROM person_aliases WHERE person_id = ?1", [&id])?;
            for alias in aliases.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).take(20) {
                if alias.chars().count() > MAX_NAME_CHARS {
                    return Err(AppError::invalid("ชื่ออื่นยาวเกินไป"));
                }
                tx.execute(
                    "INSERT OR IGNORE INTO person_aliases(person_id, alias, alias_key) VALUES (?1, ?2, ?3)",
                    params![id, alias, util::text_key(alias)],
                )?;
            }
        }
        if let Some(groups) = &a.group_ids {
            tx.execute("DELETE FROM person_groups WHERE person_id = ?1", [&id])?;
            for g in groups {
                let ok = tx.execute(
                    "INSERT OR IGNORE INTO person_groups(person_id, group_id) SELECT ?1, id FROM groups WHERE id = ?2",
                    params![id, g],
                )?;
                if ok == 0
                    && !tx
                        .query_row("SELECT EXISTS(SELECT 1 FROM groups WHERE id = ?1)", [g], |r| r.get::<_, bool>(0))?
                {
                    return Err(AppError::not_found("กลุ่ม"));
                }
            }
        }
        remember(&tx, &a.request_id, "save_person", &id)?;
        db::bump_revision(&tx)?;
        tx.commit()?;
        get(&conn, &id)?
    };
    app.notify(&["people"]);
    Ok(detail)
}

fn mutate(app: &App, person_id: &str, f: impl FnOnce(&Connection) -> Result<()>) -> Result<PersonSummary> {
    let s = {
        let conn = app.db();
        summary(&conn, person_id)?;
        f(&conn)?;
        db::bump_revision(&conn)?;
        summary(&conn, person_id)?
    };
    app.notify(&["people"]);
    Ok(s)
}

/// เก็บบุคคลออกจากรายชื่อหลัก โดยคงชื่อและคำยืนยันในภาพไว้ (ไม่ใช่การลบ)
pub fn set_archived(app: &App, person_id: &str, archived: bool) -> Result<PersonSummary> {
    mutate(app, person_id, |conn| {
        conn.execute(
            "UPDATE persons SET catalog_state = ?2, record_version = record_version + 1 WHERE id = ?1",
            params![person_id, if archived { "archived" } else { "active" }],
        )?;
        // บุคคลที่เก็บแล้วต้องไม่ถูกเสนอชื่อ: คิวตรวจสอบที่ออกไปแล้วใช้ไม่ได้
        db::bump_decision(conn)
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonFace {
    pub face_id: String,
    pub photo_id: String,
    pub filename: String,
    pub event_title: String,
}

/// ใบหน้าที่ยืนยันแล้วของบุคคล ให้เลือกเป็นรูปหลัก (DECISIONS ข้อ 92): หน้าที่เห็นชัดและใหญ่ในรูปมาก่อน
pub fn confirmed_faces(conn: &Connection, person_id: &str) -> Result<Vec<PersonFace>> {
    Ok(conn
        .prepare(&format!(
            "SELECT f.id, v.photo_id, l.filename, e.title FROM v_confirmed v
             JOIN faces f ON f.id = v.face_id JOIN photo_revisions r ON r.id = v.revision_id
             JOIN photo_locations l ON l.photo_id = v.photo_id JOIN events e ON e.id = v.event_id
             WHERE v.person_id = ?1
             ORDER BY {} DESC, COALESCE(f.score, 0.7) * MIN(f.bbox_h * r.height, 500) DESC, f.id",
            crate::faces::CLEAR_FACE
        ))?
        .query_map([person_id], |r| {
            Ok(PersonFace { face_id: r.get(0)?, photo_id: r.get(1)?, filename: r.get(2)?, event_title: r.get(3)? })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn set_cover(app: &App, person_id: &str, face_id: &str) -> Result<PersonSummary> {
    mutate(app, person_id, |conn| {
        let ok: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM v_confirmed WHERE person_id = ?1 AND face_id = ?2)",
            params![person_id, face_id],
            |r| r.get(0),
        )?;
        if !ok {
            return Err(AppError::invalid("เลือกรูปหลักได้เฉพาะใบหน้าที่ยืนยันแล้วของบุคคลนี้"));
        }
        conn.execute(
            "UPDATE persons SET cover_face_id = ?2, record_version = record_version + 1 WHERE id = ?1",
            params![person_id, face_id],
        )?;
        Ok(())
    })
}

/// ปักหมุดเป็น preference ที่ผู้ใช้เลือกเอง: ไม่เพิ่มจำนวนรูป ไม่ยืนยันอะไร และจำข้ามการเปิดแอป
pub fn set_pinned(app: &App, person_id: &str, pinned: bool) -> Result<PersonSummary> {
    mutate(app, person_id, |conn| {
        if pinned {
            conn.execute(
                "INSERT OR IGNORE INTO pinned_persons(person_id, position, created_at)
                 VALUES (?1, (SELECT COALESCE(MAX(position), 0) + 1 FROM pinned_persons), ?2)",
                params![person_id, util::now()],
            )?;
        } else {
            conn.execute("DELETE FROM pinned_persons WHERE person_id = ?1", [person_id])?;
        }
        Ok(())
    })
}

/// บันทึก "เปิดล่าสุด" — UI เรียกเฉพาะเมื่อผู้ใช้ตั้งใจเปิดดู ไม่เรียกจาก hover/prefetch
pub fn record_view(app: &App, person_id: &str) -> Result<()> {
    mutate(app, person_id, |conn| {
        conn.execute(
            "INSERT INTO recent_person_views(person_id, last_viewed_at) VALUES (?1, ?2)
             ON CONFLICT(person_id) DO UPDATE SET last_viewed_at = excluded.last_viewed_at",
            params![person_id, util::now()],
        )?;
        conn.execute(
            "DELETE FROM recent_person_views WHERE person_id NOT IN
               (SELECT person_id FROM recent_person_views ORDER BY last_viewed_at DESC LIMIT ?1)",
            [RECENT_KEEP],
        )?;
        Ok(())
    })
    .map(|_| ())
}

pub fn set_home_tab(app: &App, tab: &str) -> Result<()> {
    if !matches!(tab, "pinned" | "recent") {
        return Err(AppError::invalid("แท็บไม่ถูกต้อง"));
    }
    app.db().execute(
        "INSERT INTO ui_preferences(key, value) VALUES ('home_people_tab', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [tab],
    )?;
    Ok(())
}

pub fn home_people(conn: &Connection, limit: Option<i64>) -> Result<HomePeople> {
    let limit = limit.unwrap_or(12).clamp(1, 60);
    let pinned = query_people(
        conn,
        "JOIN pinned_persons pp ON pp.person_id = pe.id WHERE pe.catalog_state = 'active' ORDER BY pp.position, pe.id LIMIT ?1",
        vec![Value::Integer(limit)],
    )?;
    let recent = query_people(
        conn,
        "JOIN recent_person_views rv ON rv.person_id = pe.id WHERE pe.catalog_state = 'active' ORDER BY rv.last_viewed_at DESC, pe.id LIMIT ?1",
        vec![Value::Integer(limit)],
    )?;
    let (mut pinned, mut recent) = (pinned, recent);
    attach_unedited(conn, &mut pinned)?;
    attach_unedited(conn, &mut recent)?;
    let saved: Option<String> = conn
        .query_row("SELECT value FROM ui_preferences WHERE key = 'home_people_tab'", [], |r| r.get(0))
        .optional()?;
    // ยังไม่เคยเลือก: ใช้ปักหมุดเมื่อมีรายการ มิฉะนั้นเปิดล่าสุด (Blueprint 6.5)
    let tab = saved.unwrap_or_else(|| if pinned.is_empty() { "recent".into() } else { "pinned".into() });
    Ok(HomePeople { tab, pinned, recent })
}

/// รูปของแต่ละคนที่ยังไม่แต่ง (ยืนยันแล้ว + ที่ AI จัดให้ — ผู้เรียกต้องเรียก `review::ensure_matches` ก่อน)
fn attach_unedited(conn: &Connection, people: &mut [PersonSummary]) -> Result<()> {
    let mut stmt = conn.prepare(
        "SELECT COUNT(*) FROM (
           SELECT v.photo_id FROM v_confirmed v WHERE v.person_id = ?1
           UNION
           SELECT p.id FROM temp.ai_matches m
             JOIN photos p ON p.current_revision_id = m.revision_id AND p.catalog_state = 'active'
             JOIN event_photos ep ON ep.photo_id = p.id
             JOIN events e ON e.id = ep.event_id AND e.catalog_state = 'active' AND e.kind = 'event'
           WHERE m.person_id = ?1) x
         WHERE NOT EXISTS (SELECT 1 FROM photo_edits ed WHERE ed.photo_id = x.photo_id)",
    )?;
    for person in people {
        person.unedited_photo_count = Some(stmt.query_row([&person.person.id], |r| r.get(0))?);
    }
    Ok(())
}

// ───────────────────────── กลุ่ม ─────────────────────────

pub fn list_groups(conn: &Connection) -> Result<Vec<GroupSummary>> {
    Ok(conn
        .prepare(
            "SELECT g.id, g.name, (SELECT COUNT(*) FROM person_groups pg JOIN persons pe ON pe.id = pg.person_id
               WHERE pg.group_id = g.id AND pe.catalog_state = 'active')
             FROM groups g ORDER BY g.name_key, g.id",
        )?
        .query_map([], |r| Ok(GroupSummary { id: r.get(0)?, name: r.get(1)?, member_count: r.get(2)? }))?
        .collect::<rusqlite::Result<_>>()?)
}

/// ชื่อกลุ่มหลัง trim: ต้องไม่ว่าง ยาวไม่เกิน 80 ตัวอักษร และไม่ซ้ำกับกลุ่มอื่นในคลัง (ไม่สนตัวพิมพ์/ช่องว่าง — `name_key`)
fn clean_group_name(conn: &Connection, name: &str, except: Option<&str>) -> Result<(String, String)> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(AppError::invalid("ชื่อกลุ่มต้องไม่ว่างและยาวไม่เกิน 80 ตัวอักษร"));
    }
    let key = util::text_key(name);
    let taken: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM groups WHERE name_key = ?1 AND id IS NOT ?2)",
        params![key, except],
        |r| r.get(0),
    )?;
    if taken {
        return Err(AppError::invalid("มีกลุ่มชื่อนี้อยู่แล้ว"));
    }
    Ok((name.to_string(), key))
}

fn group_summary(conn: &Connection, group_id: &str) -> Result<GroupSummary> {
    list_groups(conn)?.into_iter().find(|g| g.id == group_id).ok_or_else(|| AppError::not_found("กลุ่ม"))
}

pub fn create_group(app: &App, name: &str) -> Result<GroupSummary> {
    let group = {
        let conn = app.db();
        let (name, key) = clean_group_name(&conn, name, None)?;
        let id = util::new_id();
        conn.execute(
            "INSERT INTO groups(id, name, name_key, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id, name, key, util::now()],
        )?;
        db::bump_revision(&conn)?;
        GroupSummary { id, name, member_count: 0 }
    };
    app.notify(&["people", "groups"]);
    Ok(group)
}

/// เปลี่ยนชื่อกลุ่ม: สมาชิกไม่เปลี่ยน (คนในกลุ่มเห็นชื่อใหม่ทุกหน้า เพราะผูกกันด้วย ID)
pub fn rename_group(app: &App, group_id: &str, name: &str) -> Result<GroupSummary> {
    let group = {
        let conn = app.db();
        group_summary(&conn, group_id)?;
        let (name, key) = clean_group_name(&conn, name, Some(group_id))?;
        conn.execute("UPDATE groups SET name = ?2, name_key = ?3 WHERE id = ?1", params![group_id, name, key])?;
        db::bump_revision(&conn)?;
        group_summary(&conn, group_id)?
    };
    app.notify(&["people", "groups"]);
    Ok(group)
}

/// ลบกลุ่ม = ลบเฉพาะความเป็นสมาชิกของกลุ่มนั้น บุคคลและรูปยังอยู่
pub fn delete_group(app: &App, group_id: &str) -> Result<()> {
    {
        let mut conn = app.db();
        let tx = conn.transaction()?;
        // สมาชิกภาพเป็นส่วนหนึ่งของข้อมูลบุคคล (หน้าแก้บุคคลบันทึกกลุ่มทั้งชุด): ฉบับที่เปิดค้างไว้ต้องบันทึกทับไม่ได้
        tx.execute(
            "UPDATE persons SET record_version = record_version + 1
             WHERE id IN (SELECT person_id FROM person_groups WHERE group_id = ?1)",
            [group_id],
        )?;
        if tx.execute("DELETE FROM groups WHERE id = ?1", [group_id])? == 0 {
            return Err(AppError::not_found("กลุ่ม"));
        }
        db::bump_revision(&tx)?;
        tx.commit()?;
    }
    app.notify(&["people", "groups"]);
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupMembersResult {
    pub group: GroupSummary,
    /// คนที่เพิ่ม/นำออกในครั้งนี้
    pub changed: Vec<String>,
    /// เพิ่ม: เป็นสมาชิกอยู่แล้ว · นำออก: ไม่ได้เป็นสมาชิก — ไม่มีอะไรเปลี่ยน (สั่งซ้ำได้ ผลเท่าเดิม)
    pub unchanged: Vec<String>,
    /// ไม่พบบุคคลนี้ในคลัง
    pub missing: Vec<String>,
}

/// เพิ่ม (`add`) หรือนำออก (`!add`) หลายคนจากกลุ่มเดียว — แตะเฉพาะความสัมพันธ์กับกลุ่มนี้ ไม่แตะกลุ่มอื่น ชื่อ ใบหน้า หรือรูป
/// · บอกผลรายคน (เปลี่ยน · เหมือนเดิม · ไม่พบ) เพื่อให้ UI บอกได้ว่าใครสำเร็จ ใครไม่สำเร็จ
pub fn set_group_members(app: &App, group_id: &str, person_ids: &[String], add: bool) -> Result<GroupMembersResult> {
    if person_ids.len() > 10_000 {
        return Err(AppError::invalid("เลือกบุคคลได้ครั้งละไม่เกิน 10,000 คน"));
    }
    let result = {
        let mut conn = app.db();
        let tx = conn.transaction()?;
        let exists: bool =
            tx.query_row("SELECT EXISTS(SELECT 1 FROM groups WHERE id = ?1)", [group_id], |r| r.get(0))?;
        if !exists {
            return Err(AppError::not_found("กลุ่ม"));
        }
        let (mut changed, mut unchanged, mut missing) = (vec![], vec![], vec![]);
        let mut seen = std::collections::HashSet::new();
        for id in person_ids.iter().filter(|id| seen.insert(id.as_str())) {
            let person: bool =
                tx.query_row("SELECT EXISTS(SELECT 1 FROM persons WHERE id = ?1)", [id], |r| r.get(0))?;
            if !person {
                missing.push(id.clone());
                continue;
            }
            let n = if add {
                tx.execute(
                    "INSERT OR IGNORE INTO person_groups(person_id, group_id) VALUES (?1, ?2)",
                    params![id, group_id],
                )?
            } else {
                tx.execute("DELETE FROM person_groups WHERE person_id = ?1 AND group_id = ?2", params![id, group_id])?
            };
            if n == 0 {
                unchanged.push(id.clone());
            } else {
                // หน้าแก้บุคคลที่เปิดค้างไว้ (บันทึกกลุ่มทั้งชุด) ต้องไม่ทับสมาชิกภาพที่เพิ่งเปลี่ยนเงียบ ๆ
                tx.execute("UPDATE persons SET record_version = record_version + 1 WHERE id = ?1", [id])?;
                changed.push(id.clone());
            }
        }
        if !changed.is_empty() {
            db::bump_revision(&tx)?;
        }
        tx.commit()?;
        GroupMembersResult { group: group_summary(&conn, group_id)?, changed, unchanged, missing }
    };
    if !result.changed.is_empty() {
        app.notify(&["people", "groups"]);
    }
    Ok(result)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeResult {
    /// บุคคลที่เหลืออยู่หลังรวม
    pub person_id: String,
    /// จำนวนบุคคลที่ถูกรวมเข้ามา (และถูกลบออกจากรายชื่อ)
    pub merged: usize,
    /// ใช้กับ `undo_operation` (ว่างในผลที่เก็บไว้ก่อนรุ่นที่ย้อนการรวมได้)
    #[serde(default)]
    pub operation_id: String,
}

pub(crate) const MERGE_KIND: &str = "merge_persons";

/// ข้อมูลของบุคคลที่เก็บไว้ ที่การรวมเขียนทับได้ — เก็บทั้งก่อนและหลังรวม ย้อนเฉพาะช่องที่ยังเป็นค่าที่การรวมเขียนไว้
#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct TargetFields {
    nickname: Option<String>,
    notes: String,
    cover_face_id: Option<String>,
    recent: Option<String>,
}

impl TargetFields {
    fn read(conn: &Connection, id: &str) -> Result<Self> {
        Ok(conn.query_row(
            "SELECT nickname, notes, cover_face_id,
                    (SELECT last_viewed_at FROM recent_person_views WHERE person_id = persons.id)
             FROM persons WHERE id = ?1",
            [id],
            |r| Ok(Self { nickname: r.get(0)?, notes: r.get(1)?, cover_face_id: r.get(2)?, recent: r.get(3)? }),
        )?)
    }
}

/// บุคคลที่ถูกรวมเข้ามา: ทั้งแถวของเขา และสิ่งที่การรวมย้ายหรือเพิ่มให้คนที่เก็บไว้เพราะเขา
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MergedPerson {
    id: String,
    display_name: String,
    name_key: String,
    nickname: Option<String>,
    notes: String,
    cover_face_id: Option<String>,
    catalog_state: String,
    record_version: i64,
    created_at: String,
    /// คำยืนยันทุกแถวที่ย้ายเจ้าของ รวมแถวที่ถอนไปแล้ว (ประวัติของคนนี้ ไม่ใช่ของคนที่เก็บไว้)
    assignments: Vec<String>,
    samples: Vec<String>,
    /// คำแจ้ง "ไม่ใช่" ของคนนี้เอง (ใบหน้า, เวลา) — หายไปพร้อมแถวบุคคล
    rejections: Vec<(String, String)>,
    /// ใบหน้าที่คำแจ้งของคนนี้ถูกคัดลอกให้คนที่เก็บไว้ (ที่เขายังไม่มีอยู่เอง)
    rejections_added: Vec<String>,
    /// คำแจ้งของคนที่เก็บไว้ที่ถูกลบล้าง เพราะรับใบหน้านั้นมาเป็นของตัวเอง (ใบหน้า, เวลา)
    rejections_removed: Vec<(String, String)>,
    groups: Vec<String>,
    groups_added: Vec<String>,
    /// (ชื่ออื่น, คีย์)
    aliases: Vec<(String, String)>,
    aliases_added: Vec<(String, String)>,
    /// (ตำแหน่ง, เวลาที่ปัก)
    pin: Option<(i64, String)>,
    recent: Option<String>,
    legacy_ids: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MergeUndo {
    before: TargetFields,
    after: TargetFields,
    /// หมุดที่คนที่เก็บไว้ได้จากการรวม (ตำแหน่ง, เวลาที่ปัก) — ไม่มีเมื่อเขาปักอยู่ก่อนแล้ว
    pin_added: Option<(i64, String)>,
    people: Vec<MergedPerson>,
}

/// `operations.summary` ของการรวม: ชื่ออยู่ชั้นบนให้รายการประวัติอ่านได้โดยไม่ต้องแตะข้อมูลย้อน (ซึ่งใหญ่ตามจำนวนรูปของคน)
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MergeRecord {
    target: String,
    sources: Vec<String>,
    #[serde(default)]
    target_name: String,
    #[serde(default)]
    source_names: Vec<String>,
    /// ไม่มีในการรวมที่ทำก่อนรุ่นที่ย้อนได้
    #[serde(default)]
    undo: Option<MergeUndo>,
}

fn strings<P: rusqlite::Params>(conn: &Connection, sql: &str, args: P) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(args, |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(rows)
}

fn pairs<P: rusqlite::Params>(conn: &Connection, sql: &str, args: P) -> Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(args, |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// รวมบุคคลที่ซ้ำกัน (`sources`) เข้ากับ `target` — มีรหัสคำขอกันกดซ้ำ และเก็บข้อมูลพอให้ย้อนได้ด้วย `undo_operation`
///
/// ย้ายมาที่ `target`: คำยืนยันใบหน้า (รวมที่เพิกถอนแล้ว เพื่อให้ประวัติยังชี้คนที่มีอยู่), ใบหน้าตัวอย่าง, คำปฏิเสธข้อเสนอ,
/// กลุ่ม, ชื่ออื่น (ชื่อของคนที่ถูกรวมที่ต่างจากของ `target` กลายเป็นชื่ออื่น), ชื่อเล่น/ภาพตัวแทน/บันทึก เมื่อ `target` ยังไม่มี,
/// การปักหมุด, การเปิดล่าสุด และการจับคู่กับรุ่น Python (นำเข้าซ้ำจะไม่สร้างคนที่รวมไปแล้วกลับมา)
pub fn merge(app: &App, target: &str, sources: &[String], request_id: &str) -> Result<MergeResult> {
    if let Some(prev) = replay::<MergeResult>(&app.db(), request_id)? {
        return Ok(prev);
    }
    let mut ids: Vec<&str> = sources.iter().map(String::as_str).filter(|id| *id != target).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Err(AppError::invalid("เลือกบุคคลอื่นอย่างน้อยหนึ่งคนเพื่อรวม"));
    }
    let result = {
        let mut conn = app.db();
        let tx = conn.transaction()?;
        let target_name = summary(&tx, target)?.person.display_name;
        let now = util::now();
        let before = TargetFields::read(&tx, target)?;
        let mut pin_added = None;
        let mut people = vec![];
        // ทุกอย่างที่อ่านเก็บไว้ในวงนี้ อ่านก่อนคำสั่งที่เปลี่ยนมัน — ย้อนแล้วได้คืนทุกแถว (`undo_merge`)
        for source in &ids {
            let p = params![source, target];
            let mut person = tx
                .query_row(
                    "SELECT display_name, name_key, nickname, notes, cover_face_id, catalog_state, record_version, created_at
                     FROM persons WHERE id = ?1",
                    [source],
                    |r| {
                        Ok(MergedPerson {
                            id: source.to_string(),
                            display_name: r.get(0)?,
                            name_key: r.get(1)?,
                            nickname: r.get(2)?,
                            notes: r.get(3)?,
                            cover_face_id: r.get(4)?,
                            catalog_state: r.get(5)?,
                            record_version: r.get(6)?,
                            created_at: r.get(7)?,
                            assignments: vec![],
                            samples: vec![],
                            rejections: vec![],
                            rejections_added: vec![],
                            rejections_removed: vec![],
                            groups: vec![],
                            groups_added: vec![],
                            aliases: vec![],
                            aliases_added: vec![],
                            pin: None,
                            recent: None,
                            legacy_ids: vec![],
                        })
                    },
                )
                .optional()?
                .ok_or_else(|| AppError::not_found("บุคคลที่จะรวม"))?;
            person.assignments = strings(&tx, "SELECT id FROM face_assignments WHERE person_id = ?1", [source])?;
            tx.execute("UPDATE face_assignments SET person_id = ?2 WHERE person_id = ?1", p)?;
            person.samples = strings(&tx, "SELECT id FROM person_reference_samples WHERE person_id = ?1", [source])?;
            tx.execute("UPDATE person_reference_samples SET person_id = ?2 WHERE person_id = ?1", p)?;
            // "ไม่ใช่คนนี้" ของคนที่ซ้ำ ใช้กับคนที่เหลือด้วย ยกเว้นใบหน้าที่ยืนยันแล้วว่าเป็นคนที่เหลือ
            const COPIED: &str = "FROM face_rejections r WHERE r.person_id = ?1
                   AND NOT EXISTS(SELECT 1 FROM face_assignments a
                                  WHERE a.face_id = r.face_id AND a.person_id = ?2 AND a.revoked_at IS NULL)";
            person.rejections =
                pairs(&tx, "SELECT face_id, created_at FROM face_rejections WHERE person_id = ?1", [source])?;
            person.rejections_added = strings(
                &tx,
                &format!(
                    "SELECT r.face_id {COPIED}
                       AND NOT EXISTS(SELECT 1 FROM face_rejections t WHERE t.face_id = r.face_id AND t.person_id = ?2)"
                ),
                p,
            )?;
            tx.execute(
                &format!(
                    "INSERT OR IGNORE INTO face_rejections(face_id, person_id, created_at) SELECT r.face_id, ?2, r.created_at {COPIED}"
                ),
                p,
            )?;
            // และคำแจ้งเดิมของคนที่เหลือเองต่อใบหน้าที่เพิ่งรับมาเป็นของเขา (เช่นใบที่เคยย้ายออกไปให้คนที่ซ้ำ)
            const OWN_NOW: &str = "FROM face_rejections WHERE person_id = ?1
                   AND face_id IN (SELECT a.face_id FROM face_assignments a WHERE a.person_id = ?1 AND a.revoked_at IS NULL)";
            person.rejections_removed = pairs(&tx, &format!("SELECT face_id, created_at {OWN_NOW}"), [target])?;
            tx.execute(&format!("DELETE {OWN_NOW}"), [target])?;
            person.groups = strings(&tx, "SELECT group_id FROM person_groups WHERE person_id = ?1", [source])?;
            person.groups_added = strings(
                &tx,
                "SELECT group_id FROM person_groups WHERE person_id = ?1
                   AND group_id NOT IN (SELECT group_id FROM person_groups WHERE person_id = ?2)",
                p,
            )?;
            tx.execute("INSERT OR IGNORE INTO person_groups(person_id, group_id) SELECT ?2, group_id FROM person_groups WHERE person_id = ?1", p)?;
            person.aliases = pairs(&tx, "SELECT alias, alias_key FROM person_aliases WHERE person_id = ?1", [source])?;
            person.aliases_added = pairs(
                &tx,
                "SELECT alias, alias_key FROM person_aliases WHERE person_id = ?1
                   AND alias_key NOT IN (SELECT alias_key FROM person_aliases WHERE person_id = ?2)",
                p,
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO person_aliases(person_id, alias, alias_key) SELECT ?2, alias, alias_key FROM person_aliases WHERE person_id = ?1",
                p,
            )?;
            let named = tx.execute(
                "INSERT OR IGNORE INTO person_aliases(person_id, alias, alias_key)
                 SELECT ?2, ?3, ?4 WHERE ?4 <> (SELECT name_key FROM persons WHERE id = ?2)",
                params![source, target, person.display_name, person.name_key],
            )?;
            if named == 1 {
                person.aliases_added.push((person.display_name.clone(), person.name_key.clone()));
            }
            tx.execute(
                "UPDATE persons SET
                   nickname = COALESCE(nickname, ?2),
                   cover_face_id = COALESCE(cover_face_id, (SELECT cover_face_id FROM persons WHERE id = ?3)),
                   notes = CASE WHEN ?4 = '' OR instr(notes, ?4) > 0 THEN notes
                                WHEN notes = '' THEN ?4 ELSE notes || char(10) || ?4 END,
                   record_version = record_version + 1
                 WHERE id = ?1",
                params![target, person.nickname, source, person.notes.trim()],
            )?;
            person.pin = tx
                .query_row("SELECT position, created_at FROM pinned_persons WHERE person_id = ?1", [source], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()?;
            let pinned = tx.execute(
                "INSERT OR IGNORE INTO pinned_persons(person_id, position, created_at)
                 SELECT ?2, position, created_at FROM pinned_persons WHERE person_id = ?1",
                p,
            )?;
            if pinned == 1 {
                pin_added = person.pin.clone();
            }
            person.recent = tx
                .query_row("SELECT last_viewed_at FROM recent_person_views WHERE person_id = ?1", [source], |r| {
                    r.get(0)
                })
                .optional()?;
            tx.execute(
                "INSERT INTO recent_person_views(person_id, last_viewed_at)
                 SELECT ?2, last_viewed_at FROM recent_person_views WHERE person_id = ?1
                 ON CONFLICT(person_id) DO UPDATE SET last_viewed_at = max(last_viewed_at, excluded.last_viewed_at)",
                p,
            )?;
            person.legacy_ids =
                strings(&tx, "SELECT legacy_id FROM legacy_id_map WHERE kind = 'person' AND new_id = ?1", [source])?;
            tx.execute("UPDATE legacy_id_map SET new_id = ?2 WHERE kind = 'person' AND new_id = ?1", p)?;
            tx.execute("DELETE FROM persons WHERE id = ?1", [source])?;
            people.push(person);
        }
        let record = MergeRecord {
            target: target.to_string(),
            sources: ids.iter().map(|id| id.to_string()).collect(),
            target_name,
            source_names: people.iter().map(|p| p.display_name.clone()).collect(),
            undo: Some(MergeUndo { before, after: TargetFields::read(&tx, target)?, pin_added, people }),
        };
        let operation_id = util::new_id();
        tx.execute(
            "INSERT INTO operations(id, kind, summary, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![operation_id, MERGE_KIND, serde_json::to_string(&record).map_err(AppError::internal)?, now],
        )?;
        // คำยืนยันและใบหน้าตัวอย่างย้ายเจ้าของ: ผลจับคู่และคิวตรวจสอบที่ออกไปแล้วใช้ไม่ได้
        db::bump_decision(&tx)?;
        db::bump_revision(&tx)?;
        let result = MergeResult { person_id: target.to_string(), merged: ids.len(), operation_id };
        remember(&tx, request_id, MERGE_KIND, &result)?;
        tx.commit()?;
        result
    };
    app.worker.wake();
    app.notify(&["people"]);
    Ok(result)
}

/// ย้อนการรวม: คนที่ถูกรวมกลับมาเป็นคนเดิม (รหัสเดิม) พร้อมสิ่งที่เป็นของเขาตอนรวมและยังอยู่กับคนที่เก็บไว้
///
/// ย้อนตามแถว ไม่เขียนทับสิ่งที่แก้หลังรวม (DECISIONS ข้อ 58): คำยืนยัน ใบหน้าตัวอย่าง กลับไปเฉพาะแถวที่ย้ายมาและยังอยู่กับคนที่เก็บไว้ ·
/// สิ่งที่การรวมเพิ่มให้คนที่เก็บไว้ (กลุ่ม ชื่ออื่น คำแจ้ง หมุด) ถูกนำออกเมื่อยังอยู่ · ชื่อเล่น หมายเหตุ ภาพตัวแทน เปิดล่าสุด
/// กลับเป็นค่าก่อนรวมเฉพาะช่องที่ยังเป็นค่าที่การรวมเขียนไว้ · ปฏิเสธทั้งรายการเมื่อคนที่เก็บไว้ไม่อยู่แล้ว (ถูกรวมเข้าคนอื่นต่อ)
/// หรือมีการรวมเข้าคนเดียวกันครั้งหลังที่ยังไม่ได้ย้อน (ต้องย้อนจากครั้งหลังสุดก่อน — ข้อ 59)
/// คืนจำนวนคนที่กลับมา · ผู้เรียกเปิด transaction บันทึกรายการย้อน และแจ้งหน้าจอ
pub(crate) fn undo_merge(tx: &Connection, operation_id: &str, summary: &str) -> Result<usize> {
    let record: MergeRecord = serde_json::from_str(summary).map_err(AppError::internal)?;
    let Some(undo) = record.undo else {
        return Err(AppError::invalid("การรวมนี้ทำก่อนที่แอปจะเก็บข้อมูลสำหรับย้อน จึงย้อนไม่ได้"));
    };
    let target = record.target.as_str();
    let exists = |id: &str| -> Result<bool> {
        Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM persons WHERE id = ?1)", [id], |r| r.get(0))?)
    };
    if !exists(target)? {
        return Err(AppError::new(
            "VERSION_CONFLICT",
            format!("{} ถูกรวมเข้ากับคนอื่นหรือนำออกไปแล้วหลังการรวมนี้ จึงย้อนไม่ได้ ย้อนการรวมครั้งหลังก่อน", record.target_name),
        ));
    }
    for person in &undo.people {
        if exists(&person.id)? {
            return Err(AppError::new("VERSION_CONFLICT", "การรวมนี้ถูกย้อนไปแล้ว"));
        }
    }
    // ย้อนจากครั้งหลังสุดก่อนเสมอ: การรวมครั้งหลังเข้าคนเดียวกันต่อยอดจากผลของครั้งนี้ (กลุ่ม ชื่ออื่น หมายเหตุที่ซ้ำกัน)
    // ย้อนครั้งนี้ก่อนจะนำของที่คนจากครั้งหลังมีเหมือนกันออกไปด้วย
    let newer: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM operations o
           WHERE o.kind = ?1 AND o.id > ?2 AND json_extract(o.summary, '$.target') = ?3
             AND o.id NOT IN (SELECT json_extract(u.summary, '$.operationId') FROM operations u
                              WHERE u.kind = 'undo_operation'))",
        params![MERGE_KIND, operation_id, target],
        |r| r.get(0),
    )?;
    if newer {
        return Err(AppError::new(
            "VERSION_CONFLICT",
            format!("มีการรวมคนอื่นเข้ากับ {} หลังจากครั้งนี้ที่ยังไม่ได้ย้อน ย้อนการรวมครั้งหลังก่อน", record.target_name),
        ));
    }
    // ใบหน้า (และกลุ่ม) อาจถูกลบไปหลังรวม: ใส่คืนเฉพาะที่ยังมี — `INSERT OR IGNORE` ไม่ข้าม foreign key ที่ขาด
    const NOT_OWNED: &str = "EXISTS(SELECT 1 FROM faces WHERE id = ?1)
        AND NOT EXISTS(SELECT 1 FROM face_assignments a WHERE a.face_id = ?1 AND a.person_id = ?2 AND a.revoked_at IS NULL)";
    let reject = format!(
        "INSERT OR IGNORE INTO face_rejections(face_id, person_id, created_at) SELECT ?1, ?2, ?3 WHERE {NOT_OWNED}"
    );
    // ย้อนจากคนสุดท้ายที่รวม: แต่ละคนถูกเทียบกับสภาพของคนที่เก็บไว้หลังรวมคนก่อนหน้าแล้ว
    for person in undo.people.iter().rev() {
        let id = person.id.as_str();
        tx.execute(
            "INSERT INTO persons(id, display_name, name_key, nickname, notes, cover_face_id, catalog_state, record_version, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, (SELECT id FROM faces WHERE id = ?6), ?7, ?8, ?9)",
            params![
                id,
                person.display_name,
                person.name_key,
                person.nickname,
                person.notes,
                person.cover_face_id,
                person.catalog_state,
                person.record_version,
                person.created_at
            ],
        )?;
        for row in &person.assignments {
            tx.execute(
                "UPDATE face_assignments SET person_id = ?2 WHERE id = ?1 AND person_id = ?3",
                params![row, id, target],
            )?;
        }
        for row in &person.samples {
            tx.execute(
                "UPDATE person_reference_samples SET person_id = ?2 WHERE id = ?1 AND person_id = ?3",
                params![row, id, target],
            )?;
        }
        for legacy in &person.legacy_ids {
            tx.execute(
                "UPDATE legacy_id_map SET new_id = ?2 WHERE kind = 'person' AND legacy_id = ?1 AND new_id = ?3",
                params![legacy, id, target],
            )?;
        }
        for group in &person.groups_added {
            tx.execute("DELETE FROM person_groups WHERE person_id = ?1 AND group_id = ?2", params![target, group])?;
        }
        for group in &person.groups {
            tx.execute(
                "INSERT OR IGNORE INTO person_groups(person_id, group_id) SELECT ?1, id FROM groups WHERE id = ?2",
                params![id, group],
            )?;
        }
        for (alias, key) in &person.aliases_added {
            tx.execute(
                "DELETE FROM person_aliases WHERE person_id = ?1 AND alias_key = ?2 AND alias = ?3",
                params![target, key, alias],
            )?;
        }
        for (alias, key) in &person.aliases {
            tx.execute(
                "INSERT OR IGNORE INTO person_aliases(person_id, alias, alias_key) VALUES (?1, ?2, ?3)",
                params![id, alias, key],
            )?;
        }
        for face in &person.rejections_added {
            tx.execute("DELETE FROM face_rejections WHERE face_id = ?1 AND person_id = ?2", params![face, target])?;
        }
        // "ใช่คนนี้" ลบล้าง "ไม่ใช่คนนี้": ไม่ใส่คำแจ้งคืนให้ใบหน้าที่ตอนนี้เป็นของคนนั้น
        for (face, at) in &person.rejections {
            tx.execute(&reject, params![face, id, at])?;
        }
        for (face, at) in &person.rejections_removed {
            tx.execute(&reject, params![face, target, at])?;
        }
        if let Some((position, at)) = &person.pin {
            tx.execute(
                "INSERT OR IGNORE INTO pinned_persons(person_id, position, created_at) VALUES (?1, ?2, ?3)",
                params![id, position, at],
            )?;
        }
        if let Some(at) = &person.recent {
            tx.execute(
                "INSERT OR IGNORE INTO recent_person_views(person_id, last_viewed_at) VALUES (?1, ?2)",
                params![id, at],
            )?;
        }
    }
    if let Some((position, at)) = &undo.pin_added {
        tx.execute(
            "DELETE FROM pinned_persons WHERE person_id = ?1 AND position = ?2 AND created_at = ?3",
            params![target, position, at],
        )?;
    }
    let (before, after) = (&undo.before, &undo.after);
    tx.execute(
        "UPDATE persons SET
           nickname = CASE WHEN nickname IS ?2 THEN ?3 ELSE nickname END,
           notes = CASE WHEN notes = ?4 THEN ?5 ELSE notes END,
           cover_face_id = CASE WHEN cover_face_id IS ?6 THEN (SELECT id FROM faces WHERE id = ?7) ELSE cover_face_id END,
           record_version = record_version + 1
         WHERE id = ?1",
        params![target, after.nickname, before.nickname, after.notes, before.notes, after.cover_face_id, before.cover_face_id],
    )?;
    if before.recent != after.recent {
        match &before.recent {
            Some(at) => tx.execute(
                "UPDATE recent_person_views SET last_viewed_at = ?3 WHERE person_id = ?1 AND last_viewed_at IS ?2",
                params![target, after.recent, at],
            )?,
            None => tx.execute(
                "DELETE FROM recent_person_views WHERE person_id = ?1 AND last_viewed_at IS ?2",
                params![target, after.recent],
            )?,
        };
    }
    // ภาพตัวแทนต้องเป็นใบหน้าที่ยืนยันแล้วของคนนั้นเอง: ใบที่ถูกแก้หลังรวม (เอาชื่อออก ย้ายไปคนอื่น) ไม่ค้างเป็นภาพตัวแทน
    for id in std::iter::once(target).chain(undo.people.iter().map(|p| p.id.as_str())) {
        tx.execute(
            "UPDATE persons SET cover_face_id = NULL WHERE id = ?1 AND cover_face_id IS NOT NULL AND NOT EXISTS(
               SELECT 1 FROM face_assignments a
               WHERE a.face_id = persons.cover_face_id AND a.person_id = persons.id AND a.revoked_at IS NULL)",
            [id],
        )?;
    }
    Ok(undo.people.len())
}
