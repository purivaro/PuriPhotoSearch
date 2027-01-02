-- งานแต่งภาพ · โฟลเดอร์กิจกรรม · ส่งออกเป็นกิจกรรม (DECISIONS ข้อ 102–104)

-- kind = 'edit' คือ "งานแต่งภาพ": โฟลเดอร์ที่เปิดมาคัดและแต่ง (มักเป็น RAW) แล้วส่งออกไปเป็นกิจกรรม
-- ใช้แถวแบบเดียวกับกิจกรรม การคัด แต่ง และย้ายโฟลเดอร์จึงทำงานเหมือนกัน แต่ไม่นับเป็นกิจกรรม รูปของบุคคล หรือผลค้นหา
ALTER TABLE events ADD COLUMN kind TEXT NOT NULL DEFAULT 'event' CHECK (kind IN ('event', 'edit'));
-- ของงานแต่งภาพเท่านั้น: ทำเสร็จเมื่อไร และกิจกรรมที่ได้จากการส่งออกครั้งล่าสุด
ALTER TABLE events ADD COLUMN finished_at TEXT;
ALTER TABLE events ADD COLUMN output_event_id TEXT REFERENCES events(id) ON DELETE SET NULL;

-- ลายนิ้วมือของรายการไฟล์ในโฟลเดอร์ตอนสแกนครั้งล่าสุด (ชื่อ ขนาด เวลาแก้ไข ของไฟล์ที่แอปอ่านได้)
-- ต่างจากที่เห็นตอนนี้ = มีรูปเพิ่มหรือเปลี่ยน ให้สแกนใหม่ · NULL = สแกนก่อนมีคอลัมน์นี้
ALTER TABLE event_source_bindings ADD COLUMN listing TEXT;

-- งานส่งออกที่จะกลายเป็นกิจกรรม (JSON ของ event_export::Target) · NULL = ส่งออกสำเนาตามปกติ
ALTER TABLE export_runs ADD COLUMN event_target TEXT;
-- การแต่งที่ใช้สร้างสำเนานี้ (JSON ของ edit::EditSettings · '{}' = ไม่ได้แต่ง): ผู้ใช้แต่งต่อหลังส่งออกได้ จึงต้องจำของ
-- ตอนส่งออกไว้ หาตำแหน่งใบหน้าบนสำเนา และรู้ว่ารูปใดแต่งเพิ่มหลังส่งออก · NULL = ส่งออกก่อนมีคอลัมน์นี้
ALTER TABLE export_items ADD COLUMN edit TEXT;
-- หาว่าไฟล์หนึ่งเป็นสำเนาที่แอปส่งออกหรือไม่ เริ่มจากขนาดไฟล์ (นิพจน์ต้องตรงกับที่ใช้ใน carry.rs)
CREATE INDEX ix_export_items_size ON export_items(COALESCE(output_bytes, source_bytes)) WHERE status = 'copied';

-- รูปในคลังที่แอปสร้างจากรูปอื่นในคลัง (สำเนาที่ส่งออก): ใช้พาชื่อคนตามไป และไม่ส่งออกรูปเดิมซ้ำ
-- แยกจากประวัติส่งออก เพราะประวัติอ้างตำแหน่งไฟล์ ซึ่งเปลี่ยนได้เมื่อผู้ใช้เปลี่ยนชื่อโฟลเดอร์
-- รูปต้นทางอาจไม่อยู่ในคลังแล้ว จึงไม่ผูก foreign key
CREATE TABLE photo_origins (
  photo_id           TEXT PRIMARY KEY REFERENCES photos(id) ON DELETE CASCADE,
  source_photo_id    TEXT NOT NULL,
  source_revision_id TEXT NOT NULL,
  edit               TEXT,          -- เหมือน export_items.edit
  created_at         TEXT NOT NULL  -- เวลาที่ส่งออก
) WITHOUT ROWID;
CREATE INDEX ix_photo_origins_source ON photo_origins(source_photo_id);

-- v_confirmed_all = ใบหน้าที่ยืนยันแล้วทุกใบที่ยังอยู่ในคลัง รวมงานแต่งภาพ (ให้ AI รู้จักคน · ชื่อบนรูปที่เปิดดู)
-- v_confirmed     = เฉพาะกิจกรรม — ทุกจำนวนและการค้นตามบุคคลใช้ตัวนี้ รูปในงานแต่งภาพจึงไม่ถูกนับซ้ำกับสำเนาที่ส่งออก
DROP VIEW v_confirmed;
CREATE VIEW v_confirmed_all AS
SELECT a.person_id, p.id AS photo_id, ep.event_id, f.id AS face_id, f.photo_revision_id AS revision_id
FROM face_assignments a
JOIN faces f ON f.id = a.face_id AND f.status = 'active'
JOIN photos p ON p.current_revision_id = f.photo_revision_id AND p.catalog_state = 'active'
JOIN event_photos ep ON ep.photo_id = p.id
JOIN events e ON e.id = ep.event_id AND e.catalog_state = 'active'
WHERE a.revoked_at IS NULL;
CREATE VIEW v_confirmed AS
SELECT a.person_id, p.id AS photo_id, ep.event_id, f.id AS face_id, f.photo_revision_id AS revision_id
FROM face_assignments a
JOIN faces f ON f.id = a.face_id AND f.status = 'active'
JOIN photos p ON p.current_revision_id = f.photo_revision_id AND p.catalog_state = 'active'
JOIN event_photos ep ON ep.photo_id = p.id
JOIN events e ON e.id = ep.event_id AND e.catalog_state = 'active' AND e.kind = 'event'
WHERE a.revoked_at IS NULL;
