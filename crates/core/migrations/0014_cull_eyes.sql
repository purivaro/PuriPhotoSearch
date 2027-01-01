-- schema v14 (หลวงพี่อนุมัติ 1 ม.ค. 2570) — AI ช่วยคัดภาพดูตาหลับ (DECISIONS ข้อ 37)

-- 1) ตาของแต่ละใบหน้าในรูป: JSON ของ `Vec<eyes::Eyes>` (กรอบใบหน้า + ตาแต่ละข้างเปิดแค่ไหน) — คำนวณใหม่ได้ ไม่ใช่ข้อมูลหลัก
--    eyes_version = รุ่นของสูตรดูตา (`eyes::VERSION`) · NULL = ยังไม่ได้ดูตา (ยังไม่มีตัวดูตา หรือวัดไว้ก่อน v14) ต่างจาก '[]' = ดูแล้วไม่มีหน้าที่ใหญ่พอ
ALTER TABLE photo_quality ADD COLUMN eyes TEXT;
ALTER TABLE photo_quality ADD COLUMN eyes_version INTEGER;

-- 2) เหตุผลใหม่ของการคัดโดย AI: eyes = มีคนตาหลับ ใบ reason_photo_id ของช่วงเดียวกันลืมตา
--    (SQLite แก้ CHECK ไม่ได้ จึงสร้างตารางใหม่แล้วย้ายทุกแถวตามเดิม)
CREATE TABLE photo_picks_v14 (
  photo_id        TEXT PRIMARY KEY REFERENCES photos(id) ON DELETE CASCADE,
  flag            TEXT NOT NULL CHECK (flag IN ('pick', 'reject')),
  updated_at      TEXT NOT NULL,
  source          TEXT NOT NULL DEFAULT 'user' CHECK (source IN ('user', 'ai')),
  reason          TEXT CHECK (reason IN ('best', 'blur', 'duplicate', 'eyes')),
  reason_photo_id TEXT
);
INSERT INTO photo_picks_v14(photo_id, flag, updated_at, source, reason, reason_photo_id)
  SELECT photo_id, flag, updated_at, source, reason, reason_photo_id FROM photo_picks;
DROP TABLE photo_picks;
ALTER TABLE photo_picks_v14 RENAME TO photo_picks;
