//! โฟลเดอร์และชื่อไฟล์ของสำเนาที่ส่งออก (DECISIONS ข้อ 93)
//! ชื่อไฟล์ประกอบจากส่วนที่ผู้ใช้เรียงเอง: ข้อความ · ชื่อโฟลเดอร์งาน · วันที่ถ่าย · ชื่อไฟล์เดิม · เลขรัน

use crate::error::{AppError, Result};
use serde::Deserialize;
use std::collections::HashSet;

/// โฟลเดอร์ใต้ปลายทางที่จะวางสำเนา
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Folder {
    /// วางที่ปลายทางตรง ๆ
    #[default]
    None,
    /// ชื่อเดียวกับโฟลเดอร์ที่เก็บรูปของงานนั้น (รูปจากหลายงาน = โฟลเดอร์ละงาน)
    Source,
    Custom {
        name: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateFormat {
    /// 700101 (ปี พ.ศ. สองหลัก)
    BeShort,
    /// 25700101
    BeFull,
    /// 20270101
    CeFull,
    /// 2027-01-01
    CeDash,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Part {
    Text {
        text: String,
    },
    Folder,
    /// ไม่รู้วันที่ถ่าย = เว้นส่วนนี้
    Date {
        format: DateFormat,
    },
    Original,
    /// เติม 0 ข้างหน้าให้ครบ `digits` หลัก
    Number {
        digits: usize,
        start: u32,
    },
}

/// เลขรันไล่ตามอะไร
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    #[default]
    Taken,
    Name,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Naming {
    pub parts: Vec<Part>,
    #[serde(default)]
    pub separator: String,
    #[serde(default)]
    pub order: Order,
}

const MAX_PARTS: usize = 6;
const MAX_STEM: usize = 160;

/// อักขระที่ใช้ในชื่อไฟล์/โฟลเดอร์ไม่ได้ (macOS และ Windows)
pub(crate) fn forbidden(c: char) -> bool {
    c.is_control() || r#"/\:*?"<>|"#.contains(c)
}

/// ข้อความที่ใช้ในชื่อไฟล์ได้: อักขระต้องห้ามเป็นช่องว่าง ช่องว่างซ้ำเหลือหนึ่ง
fn clean(text: &str) -> String {
    let text: String = text.chars().map(|c| if forbidden(c) { ' ' } else { c }).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `2027-01-01T…` → วันที่ตามรูปแบบ (None = ไม่รู้วันที่ถ่าย)
fn date_text(taken_at: Option<&str>, format: DateFormat) -> Option<String> {
    let day = taken_at?.get(..10)?;
    let (y, m, d) = (day.get(..4)?.parse::<u32>().ok()?, day.get(5..7)?, day.get(8..10)?);
    Some(match format {
        DateFormat::BeShort => format!("{:02}{m}{d}", (y + 543) % 100),
        DateFormat::BeFull => format!("{}{m}{d}", y + 543),
        DateFormat::CeFull => format!("{y}{m}{d}"),
        DateFormat::CeDash => format!("{y}-{m}-{d}"),
    })
}

/// ข้อมูลของรูปหนึ่งรูปที่ใช้ประกอบชื่อ
pub(crate) struct Photo<'a> {
    /// ชื่อไฟล์เดิมไม่รวมนามสกุล
    pub stem: &'a str,
    pub folder: &'a str,
    pub taken_at: Option<&'a str>,
}

impl Naming {
    pub(crate) fn validate(&self, photos: usize) -> Result<()> {
        if self.parts.is_empty() || self.parts.len() > MAX_PARTS {
            return Err(AppError::invalid("เลือกส่วนประกอบของชื่อไฟล์อย่างน้อยหนึ่งส่วน"));
        }
        if self.separator.chars().count() > 3 || self.separator.chars().any(forbidden) {
            return Err(AppError::invalid("ตัวคั่นในชื่อไฟล์ใช้ไม่ได้"));
        }
        for part in &self.parts {
            match part {
                Part::Number { digits, .. } if !(1..=6).contains(digits) => {
                    return Err(AppError::invalid("เลขรันใช้ได้ 1 ถึง 6 หลัก"));
                }
                Part::Text { text } if clean(text).is_empty() => {
                    return Err(AppError::invalid("ใส่ข้อความในชื่อไฟล์ หรือเอาส่วนข้อความออก"));
                }
                _ => {}
            }
        }
        if photos > 1 && !self.parts.iter().any(|p| matches!(p, Part::Original | Part::Number { .. })) {
            return Err(AppError::invalid("ใส่เลขรันหรือชื่อไฟล์เดิมในชื่อด้วย ไม่อย่างนั้นทุกไฟล์จะชื่อเดียวกัน"));
        }
        Ok(())
    }

    /// ตัวออกชื่อของโฟลเดอร์หนึ่งโฟลเดอร์ที่จะมี `count` ไฟล์ · `existing` = ชื่อไฟล์ที่มีอยู่แล้ว (ตัวพิมพ์เล็ก)
    pub(crate) fn namer(&self, count: usize, existing: &HashSet<String>) -> Namer<'_> {
        // เลขเกินจำนวนหลักที่เลือก: เพิ่มหลักให้ทั้งชุด ไฟล์จึงเรียงถูกเสมอ
        let number = self.parts.iter().find_map(|p| match *p {
            Part::Number { digits, start } => {
                Some((digits.max((start as usize + count.saturating_sub(1)).to_string().len()), start))
            }
            _ => None,
        });
        let used = existing.iter().map(|n| n.rsplit_once('.').map_or(n.as_str(), |(s, _)| s).to_string()).collect();
        Namer { naming: self, width: number.map_or(0, |n| n.0), next: number.map_or(0, |n| n.1), used, first: None }
    }
}

pub(crate) struct Namer<'a> {
    naming: &'a Naming,
    width: usize,
    next: u32,
    /// ชื่อ (ไม่รวมนามสกุล ตัวพิมพ์เล็ก) ที่มีในโฟลเดอร์แล้ว — เลขที่ใช้แล้วถูกข้าม
    used: HashSet<String>,
    /// เลขแรกที่ใช้จริง
    pub first: Option<u32>,
}

impl Namer<'_> {
    /// ชื่อไฟล์ไม่รวมนามสกุล · มีเลขรัน = ไม่ซ้ำกับไฟล์ในโฟลเดอร์ (ไม่มีเลขรัน: ผู้เรียกกันชื่อชนเอง)
    pub(crate) fn stem(&mut self, photo: &Photo) -> Result<String> {
        loop {
            let parts: Vec<String> = self
                .naming
                .parts
                .iter()
                .filter_map(|part| match part {
                    Part::Text { text } => Some(clean(text)),
                    Part::Folder => Some(clean(photo.folder)),
                    Part::Date { format } => date_text(photo.taken_at, *format),
                    Part::Original => Some(photo.stem.to_string()),
                    Part::Number { .. } => Some(format!("{:0width$}", self.next, width = self.width)),
                })
                .filter(|s| !s.is_empty())
                .collect();
            let joined = parts.join(&self.naming.separator);
            let stem = joined.trim_matches([' ', '.']);
            if stem.is_empty() {
                // มีแต่วันที่ และรูปนี้ไม่รู้วันที่ถ่าย
                return Ok(photo.stem.to_string());
            }
            if stem.chars().count() > MAX_STEM {
                return Err(AppError::invalid("ชื่อไฟล์ยาวเกินไป ลดข้อความลง หรือเอาบางส่วนออก"));
            }
            if self.width == 0 {
                return Ok(stem.to_string());
            }
            let number = self.next;
            self.next = number.checked_add(1).ok_or_else(|| AppError::invalid("เลขรันเริ่มต้นมากเกินไป"))?;
            if self.used.insert(stem.to_lowercase()) {
                self.first.get_or_insert(number);
                return Ok(stem.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(stem: &str) -> Photo<'_> {
        Photo { stem, folder: "700101 ตักบาตร", taken_at: Some("2027-01-01T06:30:00") }
    }

    fn naming(json: serde_json::Value) -> Naming {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn parts_are_joined_in_the_chosen_order() {
        let n = naming(serde_json::json!({ "separator": "_", "parts": [
            { "kind": "date", "format": "be_short" }, { "kind": "text", "text": " งาน: เช้า " },
            { "kind": "number", "digits": 3, "start": 1 }, { "kind": "original" } ] }));
        n.validate(2).unwrap();
        let mut namer = n.namer(2, &HashSet::new());
        assert_eq!(namer.stem(&photo("PURI4496")).unwrap(), "700101_งาน เช้า_001_PURI4496");
        assert_eq!(namer.stem(&Photo { taken_at: None, ..photo("PURI4500") }).unwrap(), "งาน เช้า_002_PURI4500");
        for (format, want) in [("be_full", "25700101"), ("ce_full", "20270101"), ("ce_dash", "2027-01-01")] {
            let n = naming(serde_json::json!({ "parts": [{ "kind": "date", "format": format }] }));
            assert_eq!(n.namer(1, &HashSet::new()).stem(&photo("a")).unwrap(), want);
            assert_eq!(n.namer(1, &HashSet::new()).stem(&Photo { taken_at: None, ..photo("a") }).unwrap(), "a");
        }
    }

    #[test]
    fn numbers_skip_files_already_there_and_grow_when_digits_run_out() {
        let n = naming(
            serde_json::json!({ "separator": "-", "parts": [{ "kind": "folder" }, { "kind": "number", "digits": 2, "start": 99 }] }),
        );
        let there = HashSet::from(["700101 ตักบาตร-100.heic".to_string()]);
        let mut namer = n.namer(3, &there);
        let names: Vec<String> = (0..3).map(|_| namer.stem(&photo("x")).unwrap()).collect();
        assert_eq!(names, ["700101 ตักบาตร-099", "700101 ตักบาตร-101", "700101 ตักบาตร-102"]);
        assert_eq!(namer.first, Some(99));
    }

    #[test]
    fn names_that_cannot_work_are_refused() {
        let text = serde_json::json!({ "parts": [{ "kind": "text", "text": "งาน" }] });
        assert!(naming(text.clone()).validate(1).is_ok(), "รูปเดียวไม่ต้องมีเลข");
        assert!(naming(text).validate(2).is_err(), "หลายรูปชื่อเดียวกันหมด");
        for bad in [
            serde_json::json!({ "parts": [] }),
            serde_json::json!({ "parts": [{ "kind": "text", "text": " / " }, { "kind": "original" }] }),
            serde_json::json!({ "parts": [{ "kind": "number", "digits": 0, "start": 1 }] }),
            serde_json::json!({ "separator": "/", "parts": [{ "kind": "original" }] }),
        ] {
            assert!(naming(bad.clone()).validate(1).is_err(), "{bad}");
        }
        let long = naming(
            serde_json::json!({ "parts": [{ "kind": "text", "text": "ก".repeat(200) }, { "kind": "original" }] }),
        );
        assert!(long.namer(1, &HashSet::new()).stem(&photo("a")).is_err());
    }
}
