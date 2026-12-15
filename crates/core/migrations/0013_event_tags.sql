-- schema v13 (หลวงพี่อนุมัติ 15 ธ.ค. 2569)

-- 1) ป้ายกิจกรรม (DECISIONS ข้อ 67): ผู้ใช้สร้าง/ลบป้ายเอง แต่ละป้ายมีสี ติดได้หลายป้ายต่อกิจกรรม ใช้กรองรายการกิจกรรม
--    color = ชื่อสีจากชุดสีของแอป (`tags::COLORS`) ไม่ใช่รหัสสี — ธีมสว่าง/มืดเลือกเฉดเอง
--    name_key = ชื่อแบบไม่สนตัวพิมพ์/ช่องว่างหัวท้าย (`util::text_key`) กันป้ายชื่อซ้ำ
CREATE TABLE event_tags (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  name_key   TEXT NOT NULL UNIQUE,
  color      TEXT NOT NULL,
  created_at TEXT NOT NULL
);

-- ลบป้ายหรือลบกิจกรรม = ความเชื่อมโยงหายตาม · กิจกรรมที่นำออกจากคลังยังเก็บป้ายไว้ (นำกลับแล้วป้ายอยู่ครบ)
CREATE TABLE event_tag_links (
  event_id TEXT NOT NULL REFERENCES events(id) ON DELETE CASCADE,
  tag_id   TEXT NOT NULL REFERENCES event_tags(id) ON DELETE CASCADE,
  PRIMARY KEY (event_id, tag_id)
) WITHOUT ROWID;
CREATE INDEX ix_event_tag_links_tag ON event_tag_links(tag_id);

-- 2) กิจกรรมที่ถูกนำออกจากคลัง: ใครนำออก และเมื่อไร — สำหรับงาน "นำกิจกรรมที่โฟลเดอร์ถูกลบออกเอง" (ยังไม่มีโค้ดใช้ในรุ่นที่เพิ่มคอลัมน์นี้)
--    archived_reason: NULL = ผู้ใช้นำออกเอง (รวมที่นำออกก่อน v13) · 'folder_deleted' = แอปนำออกเองเพราะโฟลเดอร์ถูกลบ (โฟลเดอร์กลับมา แอปนำกลับให้เอง)
ALTER TABLE events ADD COLUMN archived_reason TEXT CHECK (archived_reason IN ('folder_deleted'));
ALTER TABLE events ADD COLUMN archived_at TEXT;
