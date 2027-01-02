/**
 * สัญญา IPC ระหว่าง UI กับ Rust (Blueprint หมวด 12)
 *
 * ไฟล์นี้เป็นต้นฉบับฝั่ง TypeScript ของ DTO ทุกตัวที่ `puri_core::api::dispatch` คืนกลับมา
 * ฝั่ง Rust ใช้ serde `rename_all = "camelCase"` ให้ตรงกับชื่อ field ที่นี่
 * เมื่อแก้ไฟล์นี้ต้องแก้ `crates/core/src/api.rs` และ DTO ที่เกี่ยวข้องไปพร้อมกัน
 */

export type Id = string;

// ───────────────────────── ข้อผิดพลาด ─────────────────────────

export type ErrorCode =
  | 'ACCESS_DENIED'
  | 'SOURCE_UNAVAILABLE'
  | 'MODEL_NOT_READY'
  | 'UNSUPPORTED_FORMAT'
  | 'DECODE_FAILED'
  | 'DISK_FULL'
  | 'PREVIEW_STALE'
  | 'REVISION_CHANGED'
  | 'VERSION_CONFLICT'
  | 'DATABASE_CORRUPT'
  | 'LIBRARY_TOO_NEW'
  | 'LIBRARY_LOCKED'
  | 'CANCELLED'
  | 'NOT_FOUND'
  | 'INVALID_INPUT'
  | 'DESTINATION_INSIDE_SOURCE'
  /** ค้นด้วยใบหน้า: ไม่พบ/อ่านใบหน้าในภาพตัวอย่างไม่ได้ */
  | 'NO_FACE'
  /** ค้นด้วยใบหน้า: ภาพตัวอย่างไม่อยู่ในหน่วยความจำแล้ว (เลือกภาพใหม่/เปิดแอปใหม่) */
  | 'QUERY_EXPIRED'
  | 'INTERNAL';

export interface AppError {
  code: ErrorCode;
  /** ข้อความภาษาไทยที่แสดงผู้ใช้ได้ทันที */
  message: string;
  retryable: boolean;
  affectedIds?: Id[];
  nextAction?:
    | 'grant_access'
    | 'relink'
    | 'free_space'
    | 'install_model'
    | 'install_subject_model'
    | 'refresh_preview'
    | 'retry'
    | 'open_help';
}

// ───────────────────────── คลัง ─────────────────────────

export interface LibrarySummary {
  libraryId: Id;
  name: string;
  /** กิจกรรมและรูปของกิจกรรม — ไม่รวมงานแต่งภาพ */
  eventCount: number;
  photoCount: number;
  /** งานแต่งภาพที่กำลังทำ (ยังไม่เสร็จ) */
  editJobCount: number;
  /** บุคคลที่ยังไม่ถูกเก็บ (archive) */
  personCount: number;
  /** ใบหน้าที่ตรวจพบแล้วแต่ยังไม่มีชื่อที่ยืนยัน (รอตรวจสอบ) */
  unnamedFaceCount: number;
  /** เพิ่มขึ้นทุกครั้งที่ข้อมูลในคลังเปลี่ยน ใช้ตรวจว่า cache ฝั่ง UI ยังสดหรือไม่ */
  dataRevision: number;
}

export interface Capabilities {
  appVersion: string;
  schemaVersion: number;
  platform: string;
  /** นามสกุลไฟล์ที่ build นี้ถอดรหัสได้จริง เช่น ["jpg","jpeg","png","heic"] */
  imageFormats: string[];
  /** นามสกุลไฟล์ RAW ที่อ่านได้ (นำเข้าเมื่อเลือก “รวมไฟล์ RAW” ตอนเพิ่มโฟลเดอร์) */
  rawFormats: string[];
  faceAnalysis: FaceAnalysisStatus;
  /** ติดตามรูปใหม่ในโฟลเดอร์ที่เชื่อมแล้วโดยอัตโนมัติ — false ในชุดงานนี้: ต้องกด "ตรวจรูปใหม่" เอง */
  folderWatch: {
    available: boolean;
    reason: string;
  };
  /** 'native' ในแอปจริง, 'dev_path_input' เมื่อรัน UI ในเบราว์เซอร์ผ่าน dev bridge */
  folderPicker: 'native' | 'dev_path_input';
  libraryPath: string;
  cachePath: string;
}

/** สถานะตัววิเคราะห์ใบหน้า (S21) — ทุกค่ามาจากสิ่งที่ตรวจพบจริงในเครื่อง */
export interface FaceAnalysisStatus {
  /** พร้อมวิเคราะห์: มีไฟล์โมเดลที่ตรวจแล้วและ build นี้รันได้ */
  available: boolean;
  /**
   * ready = พร้อมใช้ · not_installed = ยังไม่ได้ดาวน์โหลดโมเดล (กด install_face_model ครั้งเดียว) ·
   * installing = กำลังดาวน์โหลด (ดู installJobId) · unsupported = build/เครื่องนี้รันตัววิเคราะห์ไม่ได้
   */
  state: 'ready' | 'not_installed' | 'installing' | 'unsupported';
  /** ข้อความภาษาไทยอธิบายสถานะ พร้อมแสดงผู้ใช้ */
  reason: string;
  /** ชื่อชุดโมเดล เช่น "InsightFace buffalo_l" */
  modelName: string;
  /** ขนาดที่ต้องดาวน์โหลด (MB) */
  downloadSizeMb: number;
  /** ที่มาของไฟล์ (โดเมน/โครงการ) สำหรับแสดงก่อนดาวน์โหลด */
  downloadSource: string;
  /** เงื่อนไขการใช้ของโมเดล ต้องแสดงใกล้ปุ่มดาวน์โหลด */
  licenseNote: string;
  installJobId: Id | null;
  /** โฟลเดอร์ที่เก็บไฟล์โมเดลในเครื่อง */
  modelPath: string;
}

// ───────────────────────── เพิ่มโฟลเดอร์ (S02–S03) ─────────────────────────

export type SourceMode = 'single_event' | 'child_events';

export interface EventDraft {
  draftId: Id;
  /** whole = ทั้งโฟลเดอร์ที่เลือกเป็นงานเดียว, folder = โฟลเดอร์ย่อยชั้นแรก, root_loose = รูปที่วางตรงโฟลเดอร์แม่ */
  kind: 'whole' | 'folder' | 'root_loose';
  folderName: string;
  displayPath: string;
  suggestedTitle: string;
  /** YYYY-MM-DD (ค.ศ.) หรือ null เมื่อวันที่กำกวม/ไม่มี */
  suggestedDate: string | null;
  dateSource: 'folder_name' | 'none';
  /** จำนวนไฟล์รูปที่รองรับ */
  photoCount: number;
  /** ยังไม่อยู่ในคลัง */
  newCount: number;
  /** อยู่ในคลังแล้ว (จะไม่ถูกเพิ่มซ้ำ) */
  existingCount: number;
  /** ไฟล์ภาพชนิดที่ build นี้ยังไม่รองรับ */
  unsupportedCount: number;
  /** ไฟล์ RAW ที่ไม่มี JPEG คู่ (ไม่รวมใน `photoCount` — นำเข้าเมื่อเลือกรวม RAW) และที่ยังไม่อยู่ในคลัง */
  rawCount: number;
  rawNewCount: number;
  /** ไฟล์ RAW ที่เป็นคู่ของ JPEG — รวมกับรูป JPEG เสมอ ไม่เป็นรูปแยก (DECISIONS ข้อ 26) */
  rawPairedCount: number;
  readable: boolean;
  unreadableReason: string | null;
  /** มีกิจกรรมที่ผูกกับโฟลเดอร์นี้อยู่แล้ว */
  existingEventId: Id | null;
  existingEventTitle: string | null;
  existingEventKind: EventKind | null;
  /** กิจกรรมเดิมของโฟลเดอร์นี้ถูกนำออกจากคลังไว้: เพิ่มอีกครั้ง = นำกิจกรรมเดิมกลับ พร้อมชื่อบุคคลที่เคยตั้ง */
  existingEventArchived: boolean;
  defaultSelected: boolean;
  /** มีรูปตัวอย่างให้แสดงผ่าน asset `draft/{previewId}/{draftId}` หรือไม่ */
  hasSample: boolean;
}

export interface ImportPreview {
  previewId: Id;
  rootPath: string;
  rootName: string;
  suggestedMode: SourceMode;
  /** โหมดงานเดียว: ทั้งโฟลเดอร์เป็นหนึ่งกิจกรรม */
  single: EventDraft;
  /** โหมดหลายงาน: โฟลเดอร์ย่อยชั้นแรก */
  children: EventDraft[];
  /** โหมดหลายงาน: รูปที่วางตรงโฟลเดอร์แม่ (null เมื่อไม่มี) */
  rootLoose: EventDraft | null;
  /** สรุปชนิดไฟล์ภาพที่ข้าม เช่น {"webp": 12} */
  unsupportedByExt: Record<string, number>;
  /** ISO-8601 UTC */
  expiresAt: string;
}

export interface CommitImportArgs {
  previewId: Id;
  /** UUID ที่ UI สร้างครั้งเดียวต่อการกดยืนยัน ใช้กันสร้างซ้ำเมื่อกดซ้ำ/retry */
  requestId: Id;
  mode: SourceMode;
  /** เฉพาะรายการที่ผู้ใช้เลือก */
  drafts: { draftId: Id; title: string; eventDate: string | null }[];
  /** เก็บความตั้งใจไว้ใช้เมื่อมีตัววิเคราะห์ใบหน้า */
  analyzeFaces: boolean;
  watch: boolean;
  /** นำไฟล์ RAW เข้าด้วย (จำไว้กับกิจกรรม ใช้ทุกครั้งที่ตรวจรูปใหม่) */
  includeRaw?: boolean;
  /** เพิ่มเป็นกิจกรรม (ค่าเริ่มต้น) หรือเปิดเป็นงานแต่งภาพ — โฟลเดอร์ที่อยู่ในคลังแล้วคงเป็นอย่างเดิม */
  kind?: EventKind;
}

export interface ImportCommitResult {
  eventIds: Id[];
  jobIds: Id[];
  createdEvents: number;
  reusedEvents: number;
}

// ───────────────────────── กิจกรรม (S12–S13) ─────────────────────────

export interface EventArchiveResult {
  eventId: Id;
  title: string;
  archived: boolean;
  photoCount: number;
}

/** ผลของการตรวจโฟลเดอร์ของทุกกิจกรรม (`sync_source_availability`) */
export interface SourceSync {
  /** กิจกรรมที่เข้าคลังเองรอบนี้ จากโฟลเดอร์ใหม่ในโฟลเดอร์กิจกรรม */
  added: { eventId: Id; title: string; kind: EventKind }[];
  /** กิจกรรมที่รอบนี้นำออกจากคลังเพราะโฟลเดอร์ถูกลบ */
  removed: { eventId: Id; title: string; kind: EventKind }[];
  /** กิจกรรมที่เคยถูกนำออกเพราะโฟลเดอร์ถูกลบ และรอบนี้นำกลับเพราะโฟลเดอร์กลับมา */
  restored: { eventId: Id; title: string; kind: EventKind }[];
  /** กิจกรรมในคลังที่โฟลเดอร์เปิดไม่ได้ตอนนี้ */
  unavailableCount: number;
}

/** โฟลเดอร์กิจกรรม (DECISIONS ข้อ 103): โฟลเดอร์ที่เก็บกิจกรรมทั้งหมด แยกเป็นโฟลเดอร์ปี */
export interface EventRoot {
  path: string;
  /** false = เปิดโฟลเดอร์ไม่ได้ตอนนี้ */
  available: boolean;
}

/** สิ่งที่อยู่ในโฟลเดอร์กิจกรรม และสิ่งที่จะเข้าคลัง (`preview_event_root`) */
export interface EventRootPreview {
  path: string;
  years: EventRootYear[];
}

export interface EventRootYear {
  name: string;
  skipped: boolean;
  folders: EventRootFolder[];
}

export interface EventRootFolder {
  name: string;
  /** ใช้อ้างใน `skipped` ของ set_event_root */
  key: string;
  photos: number;
  raws: number;
  /** ไฟล์ภาพที่แอปยังเปิดไม่ได้ เช่น WebP */
  unsupported: number;
  state: 'in_library' | 'removed' | 'new' | 'no_photos';
  skipped: boolean;
}

export interface RemoveMissingResult {
  /** รูปที่ไม่พบไฟล์ ถูกนำออกจากคลัง */
  removed: number;
  /** รูปที่เคยถูกทำเครื่องหมายว่าไฟล์หาย แต่ตอนนี้พบไฟล์แล้ว — ยังอยู่ในคลัง */
  foundAgain: number;
  /** รูปที่ตรวจไม่ได้ว่าไฟล์ยังอยู่หรือไม่ (เช่นไม่มีสิทธิ์อ่าน) — ไม่ถูกนำออก */
  unchecked: number;
  remaining: number;
}

/**
 * ส่วนของภาพปกที่การ์ดต้องไม่ตัดออก: กรอบรวมของใบหน้าในรูป (เผื่อศีรษะแล้ว) เป็นสัดส่วน [0,1] ของภาพย่อที่แสดง
 * `aspect` = กว้าง÷สูง ของภาพนั้น
 */
export interface CoverFocus {
  x: number;
  y: number;
  w: number;
  h: number;
  aspect: number;
}

/** สีของป้ายกิจกรรม — ชื่อสีจากชุดสีของแอป (ตรงกับ `tags::COLORS` ฝั่ง Rust) หน้าจอเลือกเฉดตามธีมเอง */
export const EVENT_TAG_COLORS = ['red', 'orange', 'amber', 'green', 'teal', 'blue', 'indigo', 'purple', 'pink', 'gray'] as const;
export type EventTagColor = (typeof EVENT_TAG_COLORS)[number];

/** ป้ายกิจกรรม (DECISIONS ข้อ 67): ผู้ใช้สร้างเอง ติดได้หลายป้ายต่อกิจกรรม */
export interface EventTag {
  id: Id;
  name: string;
  color: EventTagColor;
}

export interface EventTagSummary extends EventTag {
  /** กิจกรรมในคลังที่ติดป้ายนี้ */
  eventCount: number;
}

export interface EventTagResult {
  tag: EventTagSummary;
  changed: Id[];
  unchanged: Id[];
  missing: Id[];
}

/** กิจกรรม หรืองานแต่งภาพ (โฟลเดอร์ที่เปิดมาคัดและแต่ง ไม่นับเป็นกิจกรรม — DECISIONS ข้อ 102) */
export type EventKind = 'event' | 'edit';

export interface EventSummary {
  id: Id;
  kind: EventKind;
  /** ของงานแต่งภาพ: ทำเสร็จเมื่อไร (null = กำลังทำ) */
  finishedAt: string | null;
  /** ของงานแต่งภาพ: กิจกรรมที่ได้จากการส่งออกครั้งล่าสุด (ถ้ายังอยู่ในคลัง) */
  outputEventId: Id | null;
  /** ของงานแต่งภาพ: แต่งไปแล้วกี่รูป (กิจกรรม = 0 เสมอ) */
  editedPhotoCount: number;
  /** มีแต่ไฟล์ RAW (ทั้งกิจกรรมและงานแต่งภาพ) */
  rawOnly: boolean;
  title: string;
  eventDate: string | null;
  dateSource: 'folder_name' | 'user' | 'none';
  photoCount: number;
  /** จำนวนรูปที่ภาพย่อพร้อมแล้ว (ข้อมูลรูปพร้อม) */
  thumbReadyCount: number;
  /** จำนวนรูปที่เตรียมข้อมูลไม่สำเร็จ */
  failedCount: number;
  /** จำนวนรูปที่วิเคราะห์ใบหน้าเสร็จแล้ว (รวมรูปที่วิเคราะห์แล้วไม่พบใบหน้า) */
  faceAnalyzedCount: number;
  /** ปกที่ตั้งไว้ หรือรูปแรกที่ยังมีไฟล์เมื่อปกเดิมถูกนำออกจากคลัง */
  coverPhotoId: Id | null;
  /** รุ่นของภาพย่อของรูปปก (เปลี่ยนเมื่อแต่งรูปนั้นใหม่) — ใส่ใน URL ของภาพ */
  coverVersion: string | null;
  /** ใบหน้าในภาพปกอยู่ตรงไหน (null = ไม่มีใบหน้า จัดกึ่งกลาง) */
  coverFocus: CoverFocus | null;
  /** โฟลเดอร์ยังเปิดได้ แต่ไฟล์ของรูปปกไม่อยู่ที่เดิมแล้ว (ตรวจ ณ เวลาที่ถาม) */
  coverFileMissing: boolean;
  /** โฟลเดอร์ต้นทางเข้าถึงได้ ณ เวลาที่ถาม */
  sourceAvailable: boolean;
  /** โฟลเดอร์เปิดไม่ได้และยืนยันไม่ได้ว่าถูกลบ: ไดรฟ์ไม่ได้ต่อ หรือตรวจไม่ได้ · `false` ทั้งที่โฟลเดอร์ไม่พร้อม = โฟลเดอร์ไม่อยู่ที่เดิมแล้ว */
  sourceOffline: boolean;
  /** รูปที่การตรวจครั้งล่าสุดไม่พบไฟล์ (ยังอยู่ในคลัง — นำออกได้ด้วย `remove_missing_photos`) */
  unavailablePhotoCount: number;
  /** กิจกรรมถูกนำออกจากคลัง (มีเฉพาะในรายการ `list_events` ที่ขอ archived) */
  archived: boolean;
  /** `folder_deleted` = แอปนำออกเองเพราะโฟลเดอร์ถูกลบ (โฟลเดอร์กลับมา แอปนำกลับเอง) · null = ผู้ใช้นำออกเอง หรืออยู่ในคลัง */
  archivedReason: 'folder_deleted' | null;
  archivedAt: string | null;
  /** ป้ายของกิจกรรม เรียงตามชื่อ */
  tags: EventTag[];
  folderPath: string;
  activeJobId: Id | null;
  createdAt: string;
  recordVersion: number;
}

export interface PersonCount {
  person: PersonRef;
  /** รูปในงานนี้ที่มีคนนี้: ยืนยันแล้ว + ที่ AI จัดให้ (นับรูปไม่ซ้ำ) */
  photoCount: number;
  /** ในจำนวนนั้น รูปที่มีแค่ AI จัดให้ (ยังไม่มีคนตรวจ) */
  aiPhotoCount: number;
  /** ในจำนวนนั้น รูปที่ยังไม่ได้แต่งในแอป */
  uneditedPhotoCount: number;
  /** ปักหมุดไว้ (คนสำคัญ) — ขึ้นก่อนในรายชื่อ */
  pinned: boolean;
}

export interface EventDetail extends EventSummary {
  notes: string;
  /** บุคคลในงานนี้ (ยืนยันแล้ว + ที่ AI จัดให้) คนที่ปักหมุดก่อน แล้วเรียงตามจำนวนรูป */
  people: PersonCount[];
  jobs: JobSnapshot[];
}

export interface UpdateEventArgs {
  eventId: Id;
  expectedVersion: number;
  title?: string;
  /** undefined = ไม่แก้, null = ล้างวันที่ */
  eventDate?: string | null;
  notes?: string;
}

// ───────────────────────── รูป / ค้นหา (S06, S13, S15) ─────────────────────────

export type PersonMode = 'all' | 'any';

export interface SearchParams {
  text?: string;
  personIds: Id[];
  personMode: PersonMode;
  /** รูปที่มีสมาชิกของกลุ่มใดกลุ่มหนึ่งที่เลือก (ไม่นับคนที่เก็บออกจากรายชื่อ) — ใช้ร่วมกับ personIds แบบ "และ" */
  groupIds?: Id[];
  eventIds: Id[];
  date?: {
    field: 'photo_taken' | 'event_date';
    from?: string;
    to?: string;
    includeUnknown: boolean;
  };
  /** any = ทั้งหมด, has_faces = มีใบหน้าที่ระบุไว้, no_person = ยังไม่มีชื่อบุคคลในรูป */
  faceFilter: 'any' | 'has_faces' | 'no_person';
  /** similarity = คล้ายตัวอย่างมากมาก่อน ใช้ได้เฉพาะคู่กับ `faceSearch` */
  sort: 'taken_desc' | 'taken_asc' | 'added_desc' | 'filename' | 'similarity';
  cursor?: string;
  /** ค่าเริ่มต้น 100, เพดานฝั่ง Rust 200 */
  limit: number;
  /** นับรูปที่ AI จัดให้บุคคลนั้นด้วย (ยังไม่มีคนยืนยัน); ผลบอกแยกใน `suggestedPeople` */
  includeSuggested?: boolean;
  /** เฉพาะรูปที่ผู้ใช้แจ้งว่า "ไม่ใช่" บุคคลนี้; ผลบอกใบหน้าใน `rejectedFaces` */
  rejectedPersonId?: Id;
  /** การแต่งในแอป (DECISIONS ข้อ 32): any = ทั้งหมด, edited = แต่งแล้ว, unedited = ยังไม่แต่ง */
  editFilter?: EditFilter;
  /** การคัด (DECISIONS ข้อ 33): any = ทั้งหมด, picked = เลือกไว้, unflagged = ยังไม่คัด, rejected = ไม่เอา */
  flagFilter?: FlagFilter;
  /** เฉพาะรูปในผล "ค้นด้วยใบหน้า" ของ token นี้ (จาก `run_face_search`); token ที่ไม่ใช่ผลล่าสุดได้ผลว่าง */
  faceSearch?: string;
}

/** ป้ายของรูปในผลค้นด้วยใบหน้า: ใบหน้าที่คล้ายตัวอย่าง + ชื่อของใบหน้านั้น (ยืนยันแล้ว / AI เสนอ) */
export interface FaceMatch {
  faceId: Id;
  /** close = ใกล้เคียงมาก · check = ควรตรวจสอบ (ไม่ใช่โอกาสถูกเป็นร้อยละ) */
  level: 'close' | 'check';
  person: PersonRef | null;
  suggested: PersonRef | null;
}

/** ภาพตัวอย่างนอกคลังที่เตรียมไว้ค้น (อยู่ในหน่วยความจำของแอปเท่านั้น) */
export interface FaceQuery {
  queryId: string;
  filename: string;
  /** path ของ asset สำหรับ `assetPath()` */
  previewAsset: string;
  width: number;
  height: number;
  faces: { index: number; bbox: UnitRect; /** เล็กหรือไม่ชัด ผลอาจคลาดเคลื่อน */ weak: boolean }[];
}

export type FaceSearchSource =
  | { kind: 'external_reference'; queryId: string; filename: string; previewAsset: string; faceIndex: number; bbox: UnitRect }
  | { kind: 'catalog_face'; faceId: Id; photoId: Id; filename: string; person: PersonRef | null };

/** ผลของ `run_face_search` (DECISIONS ข้อ 47) */
export interface FaceSearch {
  /** ใส่ใน `SearchParams.faceSearch` */
  token: string;
  source: FaceSearchSource;
  weakQuery: boolean;
  photos: number;
  closePhotos: number;
  /** ชื่อของใบหน้าที่พบ: `confirmed` = ผู้ใช้ยืนยันแล้ว, ไม่ใช่ = AI เสนอ */
  people: { person: PersonRef; photos: number; confirmed: boolean }[];
  unnamedPhotos: number;
  coverage: { searchedFaces: number; pendingPhotos: number; incompatibleFaces: number };
  dataRevision: number;
}

export type EditFilter = 'any' | 'edited' | 'unedited';
export type FlagFilter = 'any' | 'picked' | 'unflagged' | 'rejected';
/** การคัดของรูป: pick = เลือก, reject = ไม่เอา (ไม่ลบไฟล์) */
export type PhotoFlag = 'pick' | 'reject';

/** เหตุผลที่ AI คัดรูป (DECISIONS ข้อ 37): best = ดีที่สุดของช่วงนั้น · blur = เบลอ · duplicate = ซ้ำกับ `of` · eyes = มีคนตาหลับ `of` ลืมตา */
export interface AiFlag {
  reason: 'best' | 'blur' | 'duplicate' | 'eyes';
  of: Id | null;
}

/** AI ช่วยคัดภาพของกิจกรรม (DECISIONS ข้อ 37) */
export interface CullStatus {
  /** รูปของกิจกรรมที่ไฟล์อยู่ครบ */
  total: number;
  measured: number;
  /** ผู้ใช้คัดเองแล้ว (AI ไม่แตะ) / AI คัดไว้ */
  userFlagged: number;
  aiFlagged: number;
  /** รูปที่มีใบหน้า (ตัวดูตามีประโยชน์เฉพาะเมื่อมี) */
  withFaces: number;
  /** ตัวดูตา (หารูปที่ตาหลับ) — ติดตั้งด้วย `install_subject_model` `{ eyes: true }` */
  eyes: ModelStatus;
  /** งานวัดที่ยังทำอยู่ */
  job: JobSnapshot | null;
}

export type CullReason = { kind: 'best' } | { kind: 'blur' } | { kind: 'duplicate'; of: Id } | { kind: 'eyes'; of: Id };

export interface CullDecision {
  photoId: Id;
  flag: PhotoFlag;
  reason: CullReason;
}

export interface CullLevelCount {
  level: number;
  keep: number;
  duplicates: number;
  blurry: number;
  /** ไม่เอาเพราะมีคนตาหลับ */
  eyesShut: number;
}

export interface CullPreview {
  level: number;
  levels: CullLevelCount[];
  /** ผลของระดับที่ขอ เฉพาะรูปที่ผู้ใช้ยังไม่ได้คัดเอง */
  decisions: CullDecision[];
  /** ชื่อไฟล์ของทุกรูปในกิจกรรม */
  filenames: Record<Id, string>;
  unmeasured: number;
  userFlagged: number;
}

export interface PersonRef {
  id: Id;
  displayName: string;
  coverFaceId: Id | null;
  /**
   * ภาพตัวแทนสำหรับ `<img>`: path ของ asset เช่น "face/{id}" หรือ "sample/{id}" (ใบหน้าตัวอย่างที่นำเข้าจากรุ่นเดิม)
   * ใช้กับ `assetPath()` ใน client.ts; null = ยังไม่มีภาพ ให้แสดงตัวอักษรย่อ
   */
  coverAsset: string | null;
}

/** ปลายทางของใบหน้าที่แยกออกจากบุคคล (S17) */
export type SplitDestination = { kind: 'person'; personId: Id } | { kind: 'newPerson'; name: string } | { kind: 'unnamed' };

/** ใบหน้าที่ยืนยันแล้วของบุคคล ให้เลือกเป็นรูปหลัก (หน้าที่ชัดและใหญ่มาก่อน) */
export interface PersonFace {
  faceId: Id;
  photoId: Id;
  filename: string;
  eventTitle: string;
}

export interface SplitFace {
  faceId: Id;
  photoId: Id;
  filename: string;
  eventTitle: string;
  /** ผู้ใช้ยืนยันใบหน้านี้ไว้แล้ว (false = AI จัดให้) */
  confirmed: boolean;
}

export interface SplitPreview {
  person: PersonRef;
  /** เรียงตามชื่อไฟล์ */
  faces: SplitFace[];
  /** รูปที่เลือกแต่ไม่พบใบหน้าของบุคคลนี้แล้ว */
  missingPhotoCount: number;
  /** รูปที่บุคคลปลายทางมีใบหน้าอื่นอยู่แล้ว — อาจไม่ใช่คนเดียวกัน */
  destinationPresentPhotoIds: Id[];
}

export interface SplitResult {
  /** ใช้กับ `undo_operation` */
  operationId: Id;
  moved: number;
  photoCount: number;
  /** null = ย้ายไป "ยังไม่ทราบชื่อ" */
  destination: PersonRef | null;
  createdPerson: boolean;
}

export interface UndoResult {
  operationId: Id;
  /** ใบหน้าที่กลับไปเป็นอย่างก่อนรายการนั้น (ย้อนการย้ายใบหน้า หรือการแก้ใบหน้า) · รูปที่กลับเป็นยังไม่ได้แต่ง (แต่งให้เลย) */
  restored: number;
  /** บุคคลใหม่ที่รายการนั้นสร้างถูกนำออกด้วย */
  removedPerson: boolean;
  /** คนที่กลับมาอยู่ในรายชื่อ (ย้อนการรวมบุคคล) */
  restoredPeople: number;
  /** รูปของ “แต่งให้เลย” ที่คงไว้เพราะแต่งต่อหลังจากนั้น */
  kept: number;
}

/** บุคคลที่รายการแก้ข้อมูลพูดถึง: name = null เมื่อไม่รู้ชื่อ (ไม่อยู่แล้วและรายการไม่ได้จดชื่อไว้) */
export interface OperationPerson {
  id: Id;
  name: string | null;
  /** ยังเปิดหน้าบุคคลได้ */
  exists: boolean;
}

/** available = ย้อนได้จากรายการ · undone = ย้อนแล้ว · unavailable = ชนิดที่ย้อนได้แต่รายการนี้ย้อนไม่ได้ตอนนี้ (เหตุผลที่ `undoBlocked`) · none = ชนิดที่ไม่มีการย้อน หรือรายการที่ไม่ได้เปลี่ยนอะไร */
export type OperationUndo = 'available' | 'undone' | 'unavailable' | 'none';
/** เหตุที่ย้อนไม่ได้: บันทึกก่อนรุ่นที่ย้อนได้ · บุคคลในรายการไม่อยู่แล้ว · ใบหน้า (หรือทุกรูปของ “แต่งให้เลย”) ถูกแก้ต่อหลังรายการนั้น */
export type OperationUndoBlocked = 'old' | 'gone' | 'edited';

export interface OperationEntry {
  id: Id;
  kind: string;
  createdAt: string;
  /** ใบหน้าที่แตะ (กิจกรรม สำหรับ relink · รูป สำหรับ auto_edit) */
  count: number;
  /** ใบหน้าที่รายการเปลี่ยนจริง = ที่การย้อนจะคืน (น้อยกว่า count เมื่อมีใบที่เป็นของคนนั้นอยู่แล้ว) */
  changed: number;
  person: OperationPerson | null;
  /** คนที่ถูกรวมเข้ามา หรือปลายทางของการย้ายใบหน้า (ว่าง = ไปรอตั้งชื่อ) */
  others: OperationPerson[];
  createdPerson: boolean;
  /** กิจกรรมและ preset ของ “แต่งให้เลย” (ชนิดอื่น = null) */
  eventTitle: string | null;
  presetName: string | null;
  undo: OperationUndo;
  /** มีค่าเมื่อ undo = unavailable */
  undoBlocked: OperationUndoBlocked | null;
  /** รายการที่ถูกย้อน เมื่อ kind = undo_operation */
  original: OperationEntry | null;
}

export interface OperationPage {
  items: OperationEntry[];
  nextBefore: Id | null;
}

export interface PhotoResult {
  id: Id;
  revisionId: Id;
  filename: string;
  eventId: Id;
  eventTitle: string;
  /** เวลาท้องถิ่นจาก EXIF แบบ `YYYY-MM-DDTHH:MM:SS` (ไม่มี timezone) หรือ null */
  takenAt: string | null;
  takenSource: 'exif' | 'none';
  /** ขนาดภาพหลังหมุนตาม EXIF แล้ว (ตรงกับที่ผู้ใช้เห็น); 0 เมื่อยังเตรียมข้อมูลรูปไม่เสร็จ */
  width: number;
  height: number;
  thumbStatus: 'ready' | 'pending' | 'failed';
  /** ผลตรวจล่าสุดที่บันทึกไว้ว่าไฟล์ต้นฉบับอยู่หรือไม่ */
  available: boolean;
  confirmedPeople: PersonRef[];
  /** บุคคลที่ AI จัดให้ในรูปนี้ พร้อมใบหน้าที่เป็นเหตุ (มีเมื่อค้นแบบ `includeSuggested`) */
  suggestedPeople: { person: PersonRef; faceId: Id }[];
  /** ใบหน้าในรูปนี้ที่ผู้ใช้แจ้งว่าไม่ใช่บุคคลที่ถาม (มีเมื่อค้นด้วย `rejectedPersonId`) */
  rejectedFaces: Id[];
  /** รหัสการแต่งล่าสุด (null = ไม่ได้แต่ง) — ใช้เป็นรุ่นของภาพย่อ */
  editId: Id | null;
  /** ไฟล์ RAW จากกล้อง — หน้าแต่งภาพใช้สูตรของ RAW */
  raw: boolean;
  /** ชื่อไฟล์ RAW คู่ของรูปนี้ (null = ไม่มีคู่) */
  rawPair: string | null;
  /** การคัด (null = ยังไม่คัด) */
  flag: PhotoFlag | null;
  /** การคัดนี้ AI ทำ (DECISIONS ข้อ 37) — ไม่มี = ผู้ใช้คัดเองหรือยังไม่คัด */
  flagAi?: AiFlag;
  /** มีเมื่อค้นด้วย `faceSearch` */
  faceMatch?: FaceMatch;
  /** ส่วนของรูปที่มีใบหน้า (รายการรูปเท่านั้น) — ตารางรูปเลื่อนภาพย่อที่ถูกตัดตามส่วนนี้ ไม่ให้ศีรษะขาด */
  focus?: CoverFocus;
}

/** สี่เหลี่ยมเป็นสัดส่วน 0–1 */
export interface UnitRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** แสงและสี (0 = ไม่ปรับ) — สูตรอยู่ที่ adjust.rs / adjust.ts */
export interface EditAdjust {
  /** ค่าแสง หน่วย EV (−3 ถึง 3) */
  exposure: number;
  /** ที่เหลือ −100 ถึง 100 */
  contrast: number;
  highlights: number;
  shadows: number;
  whites: number;
  blacks: number;
  /** ปรับที่ดูพิกเซลรอบข้าง (−100 ถึง 100): รายละเอียดเล็ก · มิติช่วงกลาง · หมอก — ลบ = นุ่ม/เติมหมอก (DECISIONS ข้อ 27) */
  texture: number;
  clarity: number;
  dehaze: number;
  temperature: number;
  tint: number;
  vibrance: number;
  saturation: number;
  /** HSL ต่อช่วงสี [แดง ส้ม เหลือง เขียว ฟ้าน้ำทะเล น้ำเงิน ม่วง ม่วงแดง] (−100 ถึง 100) */
  hue: number[];
  sat: number[];
  lum: number[];
  /** Parametric curve [เงา มืด สว่าง ส่วนสว่างมาก] */
  parametric: number[];
  /** จุดแบ่งช่วงของ Parametric curve (null = 25/50/75) */
  parametricSplit: number[] | null;
  /** เส้นโค้งโทนแบบจุด (เข้า, ออก) 0–255 — ว่าง = เส้นตรง */
  curve: [number, number][];
  curveRed: [number, number][];
  curveGreen: [number, number][];
  curveBlue: [number, number][];
  /** Levels: รวมทุกช่อง แล้วแยกช่องแดง/เขียว/น้ำเงิน */
  levels: Levels;
  levelsRed: Levels;
  levelsGreen: Levels;
  levelsBlue: Levels;
  grading: Grading;
  vignette: Vignette;
  /** ความคมแบบ Lightroom (ไม่มีในค่าที่บันทึกก่อนรุ่นนี้ = ไม่ทำ) */
  sharpen?: Sharpen;
  /** ลดนอยส์ (ไม่มีในค่าที่บันทึกก่อนรุ่นนี้ = ไม่ทำ) */
  denoise?: Denoise;
}

/** ลดนอยส์: luminance/color 0–100 (0 = ไม่ทำ) · detail 0–100 (สูง = เก็บลวดลายเล็กมากขึ้น นอยส์เหลือมากขึ้น) */
export interface Denoise {
  luminance: number;
  detail: number;
  color: number;
}

/** ความคม: amount 0–150 (0 = ไม่ทำ) · radius 0.5–3 พิกเซลของภาพเต็ม · detail/masking 0–100 */
export interface Sharpen {
  amount: number;
  radius: number;
  detail: number;
  masking: number;
}

/** Levels แบบ Photoshop: ค่าเข้า (จุดดำ แกมมา จุดขาว) → ค่าออก (ดำ ขาว) 0–255 · แกมมา 0.1–9.99 */
export interface Levels {
  inBlack: number;
  inWhite: number;
  gamma: number;
  outBlack: number;
  outWhite: number;
}

/** หนึ่งวงของ Color Grading: สี 0–360° ความเข้ม 0–100 ความสว่าง −100–100 */
export interface Wheel {
  hue: number;
  sat: number;
  lum: number;
}

export interface Grading {
  shadows: Wheel;
  midtones: Wheel;
  highlights: Wheel;
  global: Wheel;
  /** 0–100 (50 = ค่าเริ่มต้น) */
  blending: number;
  /** −100–100 บวก = ให้น้ำหนักส่วนสว่าง */
  balance: number;
}

/** Vignette หลังตัด: amount ลบ = ขอบมืด · midpoint/feather 0–100 · roundness −100–100 */
export interface Vignette {
  amount: number;
  midpoint: number;
  feather: number;
  roundness: number;
}

export type AiProvider = 'claude' | 'codex' | 'gemini';

/** ที่มาของภาพที่ผู้ช่วย AI สร้างจากรูปในคลัง */
export interface AiOrigin {
  /** null = รูปต้นทางไม่อยู่ในคลังแล้ว */
  sourcePhotoId: Id | null;
  sourceFilename: string;
  prompt: string;
  template: string | null;
  provider: string;
  createdAt: string;
}

/** CLI ของ AI ที่พบในเครื่อง (ใช้บัญชีที่ผู้ใช้ล็อกอินไว้ใน CLI นั้น) */
export interface AiCliStatus {
  provider: AiProvider;
  installed: boolean;
  path: string | null;
  version: string | null;
  /** null = ไม่รู้ */
  signedIn: boolean | null;
  loginCommand: string;
  canGenerateImages: boolean;
  /** ล็อกอินจากในแอปได้ด้วย `ai_login` (Gemini CLI กับบัญชี Google) */
  canSignIn: boolean;
}

export interface AiStartArgs {
  provider: AiProvider;
  model?: string | null;
  messages: { role: 'user' | 'assistant'; text: string }[];
  context?: string | null;
  tools: boolean;
  /** ภาพตัวอย่างสไตล์ของรอบนี้ */
  reference?: AiReference | null;
}

/** ภาพตัวอย่าง: รูปในคลัง (ตามที่แต่งไว้) หรือไฟล์ภาพ (JPEG HEIC PNG) จากที่อื่นในเครื่อง */
export type AiReference = { kind: 'photo'; photoId: Id } | { kind: 'file'; path: string };

export type AiEvent =
  | { kind: 'started'; model: string | null }
  | { kind: 'answer'; text: string }
  | { kind: 'tool'; id: number; name: string; summary: string }
  | { kind: 'toolDone'; id: number; ok: boolean; result: string }
  | { kind: 'photos'; title: string; photoIds: Id[] }
  | { kind: 'changed'; photoIds: Id[] }
  | { kind: 'finished'; ok: boolean; stopped: boolean; error: string | null; undoable: number };

/** preset ของค่าแสงและสี (บันทึกเองหรือนำเข้าจาก Lightroom) */
export interface EditPreset {
  id: Id;
  name: string;
  adjust: EditAdjust;
  /** Mask ตัวคนของ preset (DECISIONS ข้อ 40) — ใช้ preset = เพิ่มให้รูป แทนอันที่รหัสเดียวกัน */
  masks: EditMask[];
  source: 'user' | 'lightroom';
  /** ส่วนของ preset ที่นำเข้าไม่ได้ (แสดงตามจริง) */
  unsupported: string[];
  /** ตัวโปรด: ใช้กับ “แต่งให้เลย” (มีได้ตัวเดียว) */
  favorite: boolean;
}

/** “แต่งให้เลย” ของกิจกรรม (DECISIONS ข้อ 79) */
export interface AutoEditStatus {
  /** preset ตัวโปรด (null = ยังไม่ได้เลือก) */
  preset: { id: Id; name: string } | null;
  /** รูปที่ยังไม่ได้แต่งในแอป (รวมรูปที่แต่งมาจาก Lightroom ซึ่งรู้ตอนอ่านไฟล์) */
  unedited: number;
  /** งานล่าสุด ทั้งที่ยังทำอยู่และที่จบแล้ว */
  job: JobSnapshot | null;
  /** ครั้งล่าสุดที่ยังเลิกทำได้ · edited = รูปที่การเลิกทำจะคืน */
  last: { operationId: Id; presetName: string; edited: number; createdAt: string } | null;
}

/** ค่าที่แต่งของรูปหนึ่ง (ไฟล์ต้นฉบับไม่ถูกแตะ) — DECISIONS ข้อ 17–18 */
export interface EditSettings {
  /** หมุนตามเข็มนาฬิกาทีละ 90° */
  rotate: 0 | 90 | 180 | 270;
  /** ปรับเอียง องศาตามเข็มนาฬิกา (−45 ถึง 45) */
  straighten: number;
  /** กรอบตัด เป็นสัดส่วนของภาพหลังหมุนและปรับเอียง (null = ไม่ตัด) */
  crop: UnitRect | null;
  /** แสงและสี (ทำหลังตัด/หมุน) */
  adjust: EditAdjust;
  /** ปรับเฉพาะส่วน (DECISIONS ข้อ 28) — ทำหลังแสงและสีของทั้งภาพ ตามลำดับ */
  masks?: EditMask[];
  /** รีทัชใบหน้า (DECISIONS ข้อ 31) */
  retouch?: Retouch | null;
  /** ลบคน/สิ่งของ (DECISIONS ข้อ 42) — ทำก่อนทุกอย่างบนภาพเดิม */
  removals?: Removal[];
  /** ฟิลเตอร์ (DECISIONS ข้อ 97) — ทำหลังทุกอย่าง */
  filter?: Filter | null;
  /** แต่งจากไฟล์ RAW คู่ — แอปตั้งเองตอนบันทึก */
  fromRaw?: boolean;
}

/** ฟิลเตอร์ของรูป (ชื่อและหมวดอยู่ที่ `filters.ts` สูตรอยู่ใน Rust) */
export interface Filter {
  id: string;
  /** ความแรง 0–100 */
  amount: number;
}

/** บริเวณของการปรับเฉพาะส่วน — พิกัดเป็นสัดส่วนบนภาพเดิม (ก่อนตัด/หมุน) */
export type MaskArea =
  | {
      kind: 'faces';
      /** กรอบใบหน้า [x, y, w, h] */
      boxes: [number, number, number, number][];
      /** เฉพาะสีผิวในบริเวณนั้น */
      skin: boolean;
    }
  /** ตัวคนในรูป (AI — DECISIONS ข้อ 40): แอปหาเองจากรูป ค่าที่แต่งเก็บแค่ชนิด */
  | { kind: 'subject' }
  /** ส่วนของคน (AI — DECISIONS ข้อ 43): หลายส่วน = รวมกัน · แอปหาเองจากรูป */
  | { kind: 'people'; parts: PersonPart[] }
  /** ท้องฟ้า (AI — DECISIONS ข้อ 44): แอปหาเองจากรูป ค่าที่แต่งเก็บแค่ชนิด */
  | { kind: 'sky' }
  /** ไล่ระดับ (ข้อ 45): เต็มที่ที่ `full` จางหมดที่ `zero` (สัดส่วนบนภาพเดิม) */
  | { kind: 'linear'; full: [number, number]; zero: [number, number] }
  /** วงกลม (ข้อ 45): รัศมีเป็นสัดส่วนของความกว้าง/สูงของภาพเดิม · `angle` องศาตามเข็มนาฬิกา · `feather` ขอบนุ่ม 0–100 */
  | { kind: 'radial'; center: [number, number]; radius: [number, number]; angle: number; feather: number }
  /** แปรงล้วน (ข้อ 46): บริเวณว่าง มีแค่ส่วนที่ระบาย (`EditMask.strokes`) */
  | { kind: 'brush' };

/** เส้นที่ระบายด้วยแปรง (DECISIONS ข้อ 46) — จุดเป็นสัดส่วนบนภาพเดิม (ก่อนตัด/หมุน) */
export interface BrushStroke {
  /** ลบออกจากบริเวณ (ไม่มี = ระบายเพิ่ม) */
  erase?: boolean;
  /** รัศมี: สัดส่วนของด้านยาวของภาพเดิม */
  radius: number;
  /** ขอบนุ่ม 0–100 */
  feather: number;
  /** ความเข้ม 0–100 (Flow) */
  flow: number;
  points: [number, number][];
}

/** ส่วนของคน แบบ Select People ของ Lightroom */
export type PersonPart = 'hair' | 'faceSkin' | 'bodySkin' | 'clothes';

/** สถานะของตัวแยกตัวคน (Mask ตัวคน) */
/** สถานะของโมเดลหนึ่งตัวที่ดาวน์โหลดในแอป */
export interface ModelStatus {
  state: 'unsupported' | 'not_installed' | 'installing' | 'ready' | 'failed';
  reason: string;
  modelName: string;
  downloadSizeMb: number;
  downloadSource: string;
  licenseNote: string;
  installJobId: Id | null;
}

/** ตัวแยกตัวคน (Mask ตัวคน และตัวผอม) + ตัวเติมฉากหลังของตัวผอม (DECISIONS ข้อ 41) + ตัวแยกส่วนของคน (ข้อ 43) */
export interface SubjectStatus extends ModelStatus {
  fill: ModelStatus;
  parts: ModelStatus;
  /** ตัวแยกท้องฟ้า (ข้อ 44) */
  sky: ModelStatus;
  /** ตัวหาจุดบนใบหน้า (แต่งหน้า — ข้อ 98 · ตัวเดียวกับที่ใช้หารูปที่ตาหลับ) ไม่ต้องมีตัวแยกตัวคน */
  eyes: ModelStatus;
}

export interface EditMask {
  id: string;
  area: MaskArea;
  /** ค่าแสงสีของบริเวณนี้ (ทำต่อจากภาพที่ปรับทั้งภาพแล้ว) */
  adjust: EditAdjust;
  /** ความแรง 0–100 */
  amount: number;
  /** ปรับทุกส่วนยกเว้นบริเวณนี้ */
  invert: boolean;
  /** เส้นที่ระบายด้วยแปรง (ข้อ 46): ระบายเพิ่ม/ลบ ต่อจากบริเวณ (หลังกลับด้าน) ตามลำดับ · ไม่มี = ไม่มีเส้น */
  strokes?: BrushStroke[];
}

/** ภาพต้นทางของหน้าแต่งภาพ: ไฟล์ของรูป หรือภาพจาก RAW คู่ในกรอบของ JPEG */
export type PreviewSource = 'original' | 'rawframe';

/** AI ช่วยจัดองค์ประกอบ (DECISIONS ข้อ 38) */
export interface CropSuggestion {
  /** กรอบตัด (พิกัดเดียวกับ EditSettings.crop) */
  crop: UnitRect;
  /** "original" = สัดส่วนเดิม · "1:1" "4:5" "2:3" "3:2" "4:3" "16:9" · "locked" = สัดส่วนที่ล็อกไว้ */
  ratio: string;
  score: number;
}

export interface Composition {
  /** ค่าปรับเอียงที่เสนอ (องศาตามเข็มนาฬิกา) — null = หลักฐานไม่ชัด ไม่เสนอ */
  straighten: number | null;
  tilt: { degrees: number; confidence: number } | null;
  crops: CropSuggestion[];
}

/** คำขอภาพตัวอย่างหนึ่งเฟรม (Rust วาด — DECISIONS ข้อ 30) */
export interface PreviewRequest {
  photoId: Id;
  source: PreviewSource;
  settings: EditSettings;
  /** ขนาด canvas (พิกเซล) */
  width: number;
  height: number;
  /** ส่วนของกรอบหลังปรับเอียง (ยังไม่ตัด) ที่ canvas แสดง */
  view: UnitRect;
  /** canvas คือกรอบที่ตัดแล้วทั้งกรอบ (คิด Vignette) */
  whole: boolean;
  /** false = ภาพก่อนปรับ */
  adjust: boolean;
  /** แสดงบริเวณของ Mask นี้เป็นสีแดงทับ */
  show: string | null;
  /** ภาพย่อของแผงฟิลเตอร์: แทนฟิลเตอร์ของรูป ได้ภาพของทุกแบบต่อกันตามลำดับ */
  looks?: Filter[];
}

/** คำขอช่องขยาย 100% (DECISIONS ข้อ 49): ส่วน `width`×`height` พิกเซลของภาพที่แต่งเต็มขนาด รอบจุด (`x`, `y`) */
export interface LoupeRequest {
  photoId: Id;
  source: PreviewSource;
  settings: EditSettings;
  /** จุดกลางของช่อง เป็นสัดส่วนของภาพที่ตัดแล้ว */
  x: number;
  y: number;
  /** ขนาดช่อง เป็นพิกเซลของภาพเต็มขนาด */
  width: number;
  height: number;
  /** false = ภาพก่อนปรับ */
  adjust: boolean;
}

/** ส่วนของภาพที่แต่งเต็มขนาด พิกเซลต่อพิกเซล */
export interface LoupeImage {
  pixels: Uint8ClampedArray<ArrayBuffer>;
  /** ขนาดที่ได้ (เล็กกว่าที่ขอเมื่อภาพเล็กกว่าช่อง) */
  width: number;
  height: number;
  /** มุมซ้ายบนของช่องในภาพที่แต่งเต็มขนาด */
  x: number;
  y: number;
  /** ขนาดของภาพที่แต่งเต็มขนาด */
  fullWidth: number;
  fullHeight: number;
}

/** จุดบนส่วนที่ตัดแล้ว (สัดส่วน) สำหรับหลอดดูดสี · ปรับอัตโนมัติใช้เฉพาะรูปและการแต่ง */
export interface PreviewPointArgs {
  photoId: Id;
  source: PreviewSource;
  settings: EditSettings;
  x?: number;
  y?: number;
}

/** ส่วนหนึ่งที่จะลบ: กรอบ [x, y, w, h] บนภาพเดิม (สัดส่วน ก่อนตัด/หมุน) — แอปหาคน/สิ่งที่เด่นในกรอบแล้วเติมฉากหลังแทน */
export interface Removal {
  id: string;
  rect: [number, number, number, number];
  /** จุดยึด (กลางใบหน้า — เลือกจากใบหน้าที่พบ): ลบเฉพาะสิ่งที่ติดกับจุดนี้ ของอื่นในกรอบไม่ถูกลบ */
  anchor?: [number, number];
  /** ระบายด้วยแปรง: จุดตามเส้น [x, y, รัศมี] (รัศมีเป็นสัดส่วนของด้านยาว) — ลบตรงที่ระบายทั้งหมด */
  brush?: [number, number, number][];
}

/** แถบแต่งหน้าของคนหนึ่ง (DECISIONS ข้อ 31, 98, 99) · ค่า 0–100 · แถบที่ไม่มี = 0 */
export interface FaceLook {
  /** ผิวเนียน */
  smooth: number;
  /** ลดริ้วรอย */
  wrinkles: number;
  /** หน้าเรียว (กรามถึงคาง) */
  slim: number;
  /** หน้าผอม (แก้ม) */
  thin: number;
  /** ลบสิวฝ้า */
  spots?: number;
  /** สีผิวเสมอกัน */
  even?: number;
  /** ลดความมัน */
  shine?: number;
  /** ผิวกระจ่าง */
  bright?: number;
  /** ใต้ตาสว่าง */
  underEye?: number;
  /** ตาใส */
  eyes?: number;
  /** ฟันขาว */
  teeth?: number;
  /** ตาโต */
  eyeSize?: number;
  /** จมูกเรียว */
  noseSlim?: number;
  /** คาง: สั้นลง −100 ถึงยาวขึ้น 100 */
  chinLength?: number;
  /** ปาก: เล็กลง −100 ถึงใหญ่ขึ้น 100 */
  mouthSize?: number;
  /** ยิ้ม */
  smile?: number;
  /** ลิปสติก — ตั้งแต่แถบนี้ลงไปคือเมคอัพ (DECISIONS ข้อ 100) · สี = 0xRRGGBB */
  lips?: number;
  lipColor?: number;
  /** ปัดแก้ม */
  blush?: number;
  blushColor?: number;
  /** อายแชโดว์ */
  eyeShadow?: number;
  eyeShadowColor?: number;
  /** อายไลเนอร์ */
  eyeLiner?: number;
  /** คิ้ว */
  brows?: number;
  /** คอนทัวร์ */
  contour?: number;
}

/** แต่งหน้าและรูปร่าง: แถบของทุกคนที่มีกรอบใบหน้า */
export interface Retouch extends FaceLook {
  /** กรอบ [x, y, w, h] ของแต่ละหน้าบนภาพเดิม */
  faces: [number, number, number, number][];
  /** ค่าที่ตั้งแยกไว้ของแต่ละหน้า (ลำดับเดียวกับ `faces`) · null = ใช้ค่าของทุกคน */
  own?: (FaceLook | null)[];
  /** ตัวผอม (DECISIONS ข้อ 41) — ไม่ต้องมีกรอบใบหน้า · ใช้ตัวแยกตัวคนและตัวเติมฉากหลัง (ไม่มีในการแต่งรุ่นก่อน) */
  body?: number;
}

/** ส่วนของการแต่งที่จะวางให้รูปอื่น */
export interface EditParts {
  /** ตัด หมุน ปรับเอียง */
  geometry: boolean;
  /** ค่าแสง คอนทราสต์ ส่วนสว่าง เงา จุดขาว จุดดำ */
  light: boolean;
  /** อุณหภูมิสี โทนสี ความสดของสี ความอิ่มสี */
  color: boolean;
  /** ปรับเฉพาะส่วน — บริเวณใบหน้าใช้ใบหน้าของแต่ละรูปเอง */
  masks: boolean;
  /** รีทัชใบหน้า — ใช้ใบหน้าของแต่ละรูปเอง */
  retouch: boolean;
  /** เมคอัพ — ทุกคนในรูปที่วางได้เหมือนกัน */
  makeup: boolean;
  /** ฟิลเตอร์และความแรง */
  filter: boolean;
  /** เพิ่ม Mask ของค่าที่วาง (แทนอันที่รหัสเดียวกัน) โดยไม่ลบ Mask อื่นของรูป — ใช้ preset ที่มี Mask ตัวคน */
  addMasks?: boolean;
}

export interface ApplyEditsResult {
  updated: number;
  unchanged: number;
  /** ยังเตรียมข้อมูลรูปไม่เสร็จ จึงข้าม */
  notReady: number;
}

export interface PhotoEdit {
  settings: EditSettings;
  /** ขนาดภาพที่แต่งแล้ว (เต็มความละเอียด) */
  width: number;
  height: number;
}

export interface Coverage {
  eligiblePhotos: number;
  /** ข้อมูลรูปพร้อม (ภาพย่อ/วันถ่าย) */
  thumbnailsReady: number;
  thumbnailsPending: number;
  thumbnailsFailed: number;
  /** รูปที่มีใบหน้ายืนยันแล้วอย่างน้อยหนึ่งใบ */
  withConfirmedPeople: number;
  /** รูปที่วิเคราะห์ใบหน้าเสร็จแล้ว (รวม "วิเคราะห์แล้ว ไม่พบใบหน้า") */
  facesAnalyzed: number;
  /** รูปที่ยังไม่ได้วิเคราะห์ใบหน้า — ผลค้นตามคนอาจยังไม่ครบ */
  facesPending: number;
  /** รูปที่แต่งในแอปแล้ว — ตัวเลขทั้งชุดนี้นับก่อนกรองการแต่งและการคัด ("แต่งแล้ว X จาก eligiblePhotos") */
  edited: number;
  /** รูปที่เลือกไว้ / ไม่เอา */
  picked: number;
  rejected: number;
}

export interface PhotoPage {
  items: PhotoResult[];
  nextCursor: string | null;
  total: number;
  coverage: Coverage;
  dataRevision: number;
}

export interface FaceBox {
  id: Id;
  /** พิกัดสัดส่วน [0,1] บนภาพที่แสดง (หมุนตาม EXIF แล้ว · รูปที่แต่ง = บนภาพที่แต่ง) */
  bbox: { x: number; y: number; w: number; h: number };
  /** พิกัดที่เก็บไว้บนภาพเดิม (ไม่เปลี่ยนเมื่อแต่ง) */
  sourceBbox: { x: number; y: number; w: number; h: number };
  /** อยู่นอกกรอบที่ตัดไว้ — ไม่วาดบนภาพ แต่ใบหน้าและชื่อยังอยู่ครบ */
  outsideCrop: boolean;
  origin: 'manual' | 'detector' | 'legacy';
  /** บุคคลที่ผู้ใช้ยืนยันแล้ว */
  person: PersonRef | null;
  /**
   * ข้อเสนอของ AI เมื่อยังไม่มีคนที่ยืนยัน: "อาจเป็น …" — ไม่นับเป็นยืนยันแล้ว และไม่แสดงเป็นเปอร์เซ็นต์
   * level: close = ใกล้เคียงมาก, check = ควรตรวจสอบ
   */
  suggestion: { person: PersonRef; level: 'close' | 'check' } | null;
  /** เห็นชัดพอจะบอกได้ว่าเป็นใคร — ใบที่ไม่ชัด (เบลอ เกือบหันหลัง ถูกบัง) และยังไม่มีชื่อ ไม่ชวนให้ตั้งชื่อ (DECISIONS ข้อ 91) */
  clear: boolean;
  recordVersion: number;
}

export interface PhotoDetails extends PhotoResult {
  path: string;
  fileSize: number;
  eventKind: EventKind;
  eventDate: string | null;
  /** ตรวจสด ณ เวลาที่ถาม */
  originalAvailable: boolean;
  decodeError: string | null;
  faces: FaceBox[];
  /** การแต่งของรูปนี้ (null = ภาพต้นฉบับ) */
  edit: PhotoEdit | null;
  /** ภาพที่ผู้ช่วย AI สร้าง: ที่มา */
  aiOrigin: AiOrigin | null;
  /** รูปที่มีไฟล์ RAW คู่ */
  rawPairInfo: RawPairInfo | null;
  /** ไฟล์ RAW (ไม่มี JPEG คู่): ค่าตั้งต้นของ RAW — ค่าที่นับว่า "ไม่ได้แต่ง" (DECISIONS ข้อ 50) */
  rawStart: EditSettings | null;
}

/** รูปที่มีไฟล์ RAW คู่ (DECISIONS ข้อ 26) */
export interface RawPairInfo {
  filename: string;
  /** JPEG ที่ส่งออกจาก Lightroom (มีค่าที่แต่งไว้) · false = JPEG จากกล้อง */
  lightroom: boolean;
  /** หน้าแต่งภาพแต่งจาก RAW: ภาพต้นทาง `rawframe` และสูตรของ RAW */
  editFromRaw: boolean;
  /** ค่าเริ่มต้นเมื่อแต่งจาก RAW — ค่าที่นับว่า "ไม่ได้แต่ง" */
  start: EditSettings | null;
  /** ส่วนที่แต่งใน Lightroom แต่ทำตามไม่ได้ */
  unsupported: string[];
  /** ใช้ RAW ตอนนี้ไม่ได้: เหตุผล */
  problem: string | null;
}

export interface SearchSuggestions {
  people: PersonSummary[];
  events: EventSummary[];
  files: PhotoResult[];
}

// ───────────────────────── บุคคล (S05, S08–S10) ─────────────────────────

export interface GroupRef {
  id: Id;
  name: string;
}

export interface GroupSummary extends GroupRef {
  memberCount: number;
}

/** ผลของการเพิ่ม/นำออกหลายคน: บอกรายคนว่าเปลี่ยน · เหมือนเดิม (สั่งซ้ำได้) · ไม่พบในคลัง */
export interface GroupMembersResult {
  group: GroupSummary;
  changed: Id[];
  unchanged: Id[];
  missing: Id[];
}

export interface PersonSummary extends PersonRef {
  nickname: string | null;
  /** COUNT(DISTINCT photo) จากใบหน้าที่ยืนยันแล้วบน revision ปัจจุบัน */
  confirmedPhotoCount: number;
  /** รูปที่ AI จัดให้คนนี้และยังไม่มีคำยืนยันของคนนี้ในรูปนั้น */
  aiPhotoCount: number;
  pinned: boolean;
  groups: GroupRef[];
  archived: boolean;
  recordVersion: number;
  /** รูปของคนนี้ (ยืนยันแล้ว + AI จัดให้) ที่ยังไม่ได้แต่งในแอป — มีเฉพาะรายชื่อบนหน้าหลัก */
  uneditedPhotoCount?: number;
}

export interface PersonEventCount {
  eventId: Id;
  title: string;
  eventDate: string | null;
  photoCount: number;
  coverPhotoId: Id | null;
  coverVersion: string | null;
  coverFocus: CoverFocus | null;
  /** ไฟล์ของรูปปกบนการ์ดนี้ไม่อยู่ที่เดิมแล้ว — โฟลเดอร์หายทั้งโฟลเดอร์ก็เป็นจริงด้วย (ดู `sourceAvailable` ของกิจกรรมประกอบ) */
  coverFileMissing: boolean;
}

export interface CoappearanceItem {
  person: PersonSummary;
  sharedPhotoCount: number;
}

export interface PersonDetail extends PersonSummary {
  aliases: string[];
  notes: string;
  confirmedEventCount: number;
  hasConfirmedFaces: boolean;
  events: PersonEventCount[];
  coappearances: CoappearanceItem[];
  /** รูปที่ผู้ใช้แจ้งว่าไม่ใช่คนนี้ (คืนได้) */
  rejectedPhotoCount: number;
}

export interface PersonQuickViewData {
  person: PersonSummary;
  confirmedEventCount: number;
  hasConfirmedFaces: boolean;
  notes: string;
  /** ภาพกิจกรรมล่าสุดของคนนี้ (สูงสุด 4) */
  recentPhotos: PhotoResult[];
  coappearances: CoappearanceItem[];
  scope: 'all_events';
  dataRevision: number;
}

export interface HomePeople {
  /** แท็บที่ควรแสดง: ค่าที่ผู้ใช้เลือกไว้ หรือค่าเริ่มต้นตามหมวด 6.5 */
  tab: 'pinned' | 'recent';
  pinned: PersonSummary[];
  recent: PersonSummary[];
}

export interface SavePersonArgs {
  /** ไม่ส่ง = สร้างใหม่ */
  personId?: Id;
  /** ต้องส่งเมื่อแก้ไข */
  expectedVersion?: number;
  requestId: Id;
  displayName: string;
  nickname?: string | null;
  notes?: string;
  aliases?: string[];
  groupIds?: Id[];
}

// ───────────────────────── ใบหน้า (S15) ─────────────────────────

export interface CreateManualFaceArgs {
  requestId: Id;
  photoId: Id;
  bbox: { x: number; y: number; w: number; h: number };
  /** เลือกอย่างใดอย่างหนึ่ง: คนเดิม หรือสร้างคนใหม่ด้วยชื่อ */
  personId?: Id;
  newPersonName?: string;
}

export interface FaceMutationResult {
  /** ใช้กับ `undo_operation` เมื่อ `undoable` */
  operationId: Id;
  /** รายการนี้เปลี่ยนใบหน้าจริงและย้อนได้ (false = เช่นยืนยันเป็นคนเดิมซ้ำ หรือวาดกรอบเอง) */
  undoable: boolean;
  faces: FaceBox[];
  /** บุคคลที่สร้างใหม่ในคำสั่งนี้ (ถ้ามี) */
  createdPerson: PersonRef | null;
  dataRevision: number;
}

// ───────────────────────── ตรวจสอบใบหน้า (S16) ─────────────────────────

/** ใบหน้าหนึ่งใบในคิวตรวจ: ครอปดูได้จาก asset `face/{faceId}` และเปิดภาพบริบทได้จาก photoId */
export interface ReviewFace {
  faceId: Id;
  photoId: Id;
  filename: string;
  eventId: Id;
  eventTitle: string;
  /** มีเฉพาะในกลุ่ม "AI เสนอชื่อ" */
  level: 'close' | 'check' | null;
}

/** กลุ่มใบหน้าที่ AI เสนอว่าอาจเป็นบุคคลที่มีอยู่ */
export interface SuggestedGroup {
  person: PersonSummary;
  faceCount: number;
  photoCount: number;
  /** ใบหน้าตัวอย่างของกลุ่ม (สูงสุด 8) */
  sampleFaceIds: Id[];
}

/** กลุ่มใบหน้าที่ยังไม่ทราบชื่อ — เป็นกลุ่มชั่วคราวเพื่อช่วยตรวจ ไม่ใช่บุคคล */
export interface UnknownCluster {
  /** ใช้ได้ภายใน reviewRevision เดียวกันเท่านั้น */
  clusterId: Id;
  faceCount: number;
  sampleFaceIds: Id[];
}

export interface ReviewOverview {
  /** เปลี่ยนเมื่อคำยืนยัน/ใบหน้าเปลี่ยน; clusterId ของ revision เก่าใช้ไม่ได้ (ได้ PREVIEW_STALE) */
  reviewRevision: number;
  /** ใบหน้าที่ยังไม่มีชื่อทั้งหมดในขอบเขต */
  unnamedFaceCount: number;
  suggested: SuggestedGroup[];
  /** กลุ่มที่มีอย่างน้อยสองใบหน้า เรียงใหญ่ไปเล็ก (สูงสุด 200 กลุ่ม) */
  clusters: UnknownCluster[];
  /** ใบหน้าที่ยังไม่เข้ากลุ่มใด (ตั้งชื่อได้จากตัวดูภาพ) */
  singleFaceCount: number;
  /** ใบหน้าที่ยังไม่ได้นำมาจัดกลุ่มรอบนี้ (คิวจัดกลุ่มครั้งละ 12,000 ใบที่ชัดที่สุด) */
  unexaminedFaceCount: number;
  /** รูปในขอบเขตที่ยังไม่ได้วิเคราะห์ใบหน้า — คิวนี้อาจมีเพิ่มภายหลัง */
  photosPendingAnalysis: number;
  /** กิจกรรมในขอบเขตที่โฟลเดอร์เปิดไม่ได้ตอนนี้ — ใบหน้าของกิจกรรมเหล่านี้ไม่อยู่ในคิว */
  hiddenEventCount: number;
}

export interface ReviewGroupFaces {
  reviewRevision: number;
  faces: ReviewFace[];
  /** จำนวนทั้งหมดของกลุ่ม (faces ถูกจำกัดที่ 500) */
  total: number;
}

export interface SetupState {
  /** บุคคลในฐานของรุ่น Python บนเครื่องนี้ที่ยังไม่ได้นำเข้า (0 = ไม่พบฐานเดิม หรือนำเข้าครบแล้ว) */
  legacyPending: number;
  dismissed: boolean;
}

export interface LegacyImportResult {
  personsCreated: number;
  /** มีอยู่แล้วจากการนำเข้าครั้งก่อน (ไม่สร้างซ้ำ) */
  personsSkipped: number;
  groupsCreated: number;
  samplesImported: number;
  /** ใบหน้าตัวอย่างที่ยังรอสร้างเวกเตอร์ด้วยโมเดลปัจจุบัน (ทำเองเมื่อโมเดลพร้อม) */
  samplesPendingEmbedding: number;
  notes: string[];
}

// ───────────────────────── งานเบื้องหลัง (S04, S19) ─────────────────────────

export type JobState =
  | 'queued'
  | 'running'
  | 'pausing'
  | 'paused'
  | 'blocked'
  | 'completed'
  | 'completed_with_errors'
  | 'cancel_requested'
  | 'cancelled'
  | 'failed';

export interface JobSnapshot {
  id: Id;
  /** model = ดาวน์โหลดตัววิเคราะห์ใบหน้า (counts เป็น MB) */
  kind: 'catalog' | 'export' | 'model' | 'shrink' | 'cull' | 'auto_edit';
  state: JobState;
  /** catalog: discovery | thumbnail | done; export: copy | done; model: download | verify | done; cull: measure | done; auto_edit: light | done */
  stage: string;
  title: string;
  eventId: Id | null;
  counts: { total: number; done: number; failed: number; skipped: number };
  /** false ระหว่าง discovery: `total` เป็นเพียง "พบแล้ว" */
  totalKnown: boolean;
  /** งานนี้ถูกกู้กลับมาหลังแอปปิดกลางคัน */
  recovered: boolean;
  blockedReason: string | null;
  errorSummary: { code: ErrorCode; count: number }[];
  createdAt: string;
  startedAt: string | null;
  finishedAt: string | null;
  updatedAt: string;
}

export interface JobErrorItem {
  photoId: Id | null;
  filename: string;
  code: ErrorCode;
  message: string;
}

// ───────────────────────── ส่งออก (S18) ─────────────────────────

export type SelectionSpec =
  | { kind: 'explicit'; photoIds: Id[] }
  | { kind: 'snapshot'; selectionToken: string; excludedPhotoIds: Id[] };

export interface SelectionSnapshot {
  selectionToken: string;
  count: number;
  dataRevision: number;
}

/** ความละเอียดของสำเนา (`max_bytes` = แบบเดิมในรายงานของงานเก่า ตอนนี้ใช้ `maxBytes` คู่กับความละเอียด) */
export type ExportResize = { mode: 'original' } | { mode: 'long_edge'; px: number } | { mode: 'max_bytes'; bytes: number };

/**
 * ขนาดของสำเนา: คัดลอกไฟล์เดิม หรือบันทึกใหม่เป็น JPEG (รูปที่เล็กพออยู่แล้วคัดลอกไฟล์เดิม)
 * `quality` ไม่ส่ง = 90 · `maxBytes` = ขนาดไฟล์ไม่เกินต่อรูป แอปปรับคุณภาพให้เอง (`quality` ไม่มีผล)
 */
export type ExportSizing = ExportResize & { quality?: number; maxBytes?: number };

/** โฟลเดอร์ใต้ปลายทาง: ไม่สร้าง · ชื่อเดียวกับโฟลเดอร์ของงาน (หลายงาน = โฟลเดอร์ละงาน) · ตั้งเอง */
export type ExportFolder = { mode: 'none' } | { mode: 'source' } | { mode: 'custom'; name: string };

export type NameDateFormat = 'be_short' | 'be_full' | 'ce_full' | 'ce_dash';

export type NamePart =
  | { kind: 'text'; text: string }
  | { kind: 'folder' }
  | { kind: 'date'; format: NameDateFormat }
  | { kind: 'original' }
  | { kind: 'number'; digits: number; start: number };

/** ชื่อไฟล์ของสำเนาที่ประกอบจากหลายส่วน · เลขรันไล่ตามเวลาที่ถ่ายหรือชื่อไฟล์เดิม */
export interface ExportNaming {
  parts: NamePart[];
  separator: string;
  order: 'taken' | 'name';
}

export type WatermarkAnchor =
  | 'top_left'
  | 'top_center'
  | 'top_right'
  | 'center_left'
  | 'center'
  | 'center_right'
  | 'bottom_left'
  | 'bottom_center'
  | 'bottom_right';

/** ลายน้ำที่ใส่ทุกสำเนาของงานส่งออก */
export interface WatermarkSpec {
  id: Id;
  anchor: WatermarkAnchor;
  /** ด้านยาวของโลโก้ เป็น % ของด้านสั้นของภาพ (5–100) */
  scale: number;
  /** ความทึบ % (5–100) */
  opacity: number;
}

/** โลโก้ที่เก็บไว้ในคลัง (รูป: asset `watermark/{id}`) */
export interface WatermarkInfo {
  id: Id;
  name: string;
  width: number;
  height: number;
  /** มีส่วนโปร่งใส — ไม่มีจะเห็นเป็นกรอบสี่เหลี่ยมทับรูป */
  transparent: boolean;
}

export interface ExportPlan {
  planId: Id;
  destination: string;
  /** N: จำนวนรูปที่เลือก */
  inputCount: number;
  /** M: จำนวนไฟล์ที่จะสร้าง (โหมด flat: เท่ากับรูปที่ต้นฉบับพร้อม) */
  plannedOutputCount: number;
  unavailableInputs: number;
  /** ไฟล์ที่ชื่อชนและจะถูกเติมเลขท้าย */
  renamedCount: number;
  /** ขนาดรวมโดยประมาณ (โหมดขนาดไฟล์: เพดาน) */
  estimatedBytes: number;
  /** ขนาดรวมของต้นฉบับที่จะส่งออก */
  sourceBytes: number;
  resize: ExportSizing;
  /** ไฟล์ที่จะถูกย่อ */
  resizedCount: number;
  /** ไฟล์ที่คัดลอกไฟล์เดิมทุกไบต์ (ที่เหลือบันทึกใหม่ขนาดเดิม) */
  copiedCount: number;
  watermark: WatermarkSpec | null;
  sampleNames: { source: string; output: string }[];
  /** ชื่อโฟลเดอร์งานของรูปที่เลือก */
  sourceFolders: string[];
  /** โฟลเดอร์ใต้ปลายทางที่จะวางสำเนา (ว่าง = วางที่ปลายทางตรง ๆ หรือแยกตามบุคคล) */
  jobFolders: string[];
  /** ในนั้น โฟลเดอร์ที่มีอยู่แล้ว */
  existingFolders: number;
  /** เลขรันแรกที่ใช้จริง เมื่อต่างจากที่ตั้ง (เลขก่อนหน้ามีไฟล์อยู่แล้ว) */
  numberFrom: number | null;
  canStart: boolean;
  blockedReason: string | null;
  /** ส่งออกแยกตามบุคคล: โฟลเดอร์ละคน ตามลำดับที่เลือก (ว่าง = ส่งออกแบบเดิม ทุกไฟล์อยู่ที่ปลายทาง) */
  folders: ExportPlanFolder[];
  /** จำนวนรูปไม่ซ้ำ — รูปที่มีหลายคนที่เลือกนับครั้งเดียวที่นี่ แต่มีสำเนาในโฟลเดอร์ของทุกคน (`inputCount`) */
  photoCount: number;
  /** บุคคลที่เลือกแต่ไม่มีรูปในขอบเขตนี้ ไม่สร้างโฟลเดอร์ให้ */
  emptyPeople: number;
  /** รูปที่แต่งด้วย AI แต่ยังไม่มีโมเดลที่ต้องใช้ ส่งออกไม่ได้จนกว่าจะติดตั้ง (เฉพาะที่เป็น true · `subject` = ตัวแยกตัวคน) · null = ไม่มี */
  needsModels: { photoCount: number; subject: boolean; fill: boolean; parts: boolean; sky: boolean; eyes: boolean } | null;
  /** ส่งออกเป็นกิจกรรม · null = ส่งออกสำเนา */
  event: EventExportPlan | null;
}

export interface EventRef {
  id: Id;
  title: string;
}

export interface EventExportPlan {
  title: string;
  date: string | null;
  /** โฟลเดอร์นี้เป็นกิจกรรมอยู่แล้ว: เพิ่มรูปลงไป */
  existing: EventRef | null;
  /** รูปที่ส่งออกไปโฟลเดอร์นี้แล้วและไม่ได้แต่งเพิ่ม (ไม่อยู่ในแผน) */
  alreadyExported: number;
  /** ในแผน: รูปที่แต่งเพิ่มหลังส่งออกครั้งก่อน ได้ไฟล์ใหม่เพิ่ม */
  changedSince: number;
}

/** ปลายทางที่เสนอสำหรับส่งออกงานแต่งภาพเป็นกิจกรรม */
export interface EventExportSuggestion {
  /** โฟลเดอร์กิจกรรมที่ผูกไว้ · null = ยังไม่ผูก หรือเปิดไม่ได้ตอนนี้ */
  root: string | null;
  /** null = ให้ผู้ใช้เลือกเอง · ปีใหม่ที่ยังไม่มีโฟลเดอร์ก็ได้ แอปสร้างให้ */
  yearFolder: string | null;
  folderName: string;
  /** กิจกรรมที่ได้จากการส่งออกครั้งก่อน */
  previous: EventRef | null;
  picked: number;
  notRejected: number;
  total: number;
}

/** รูปใดของงานที่จะส่งออก: ที่คัดไว้ หรือทุกรูปที่ไม่ได้คัดออก */
export type EventExportPhotos = 'picked' | 'not_rejected';

export interface ExportPlanFolder {
  personId: Id;
  /** path ใต้ปลายทาง คั่นด้วย "/" เช่น "งานอบรม AI/คุณกานต์" */
  path: string;
  /** รูปของคนนี้ในขอบเขตที่เลือก (เท่ากับตัวเลขบนการ์ด) */
  inputCount: number;
  /** ในจำนวนนั้น รูปที่ต้นฉบับพร้อมและจะถูกส่งออก */
  plannedCount: number;
}

export interface ExportReportItem {
  photoId: Id;
  filename: string;
  status: 'copied' | 'failed' | 'cancelled' | 'unavailable' | 'planned';
  outputPath: string | null;
  error: string | null;
  /** โฟลเดอร์ย่อยใต้ปลายทางของรูปนี้ (ส่งออกแยกตามบุคคล) */
  folder: string | null;
}

export interface ExportReport {
  jobId: Id;
  destination: string;
  inputCount: number;
  copied: number;
  failed: number;
  unavailable: number;
  cancelled: number;
  resize: ExportSizing;
  watermark: WatermarkSpec | null;
  /** ขนาดรวมของต้นฉบับและของสำเนา เฉพาะรูปที่ส่งออกสำเร็จ */
  sourceBytes: number;
  outputBytes: number;
  /** จำนวนโฟลเดอร์ย่อยของงานนี้ (0 = ทุกไฟล์อยู่ที่ปลายทางตรง ๆ) */
  folderCount: number;
  /** โฟลเดอร์ที่สำเนาอยู่จริง (โฟลเดอร์ย่อยเมื่อมีโฟลเดอร์เดียว) */
  outputFolder: string;
  /** กิจกรรมที่ได้จากการส่งออกนี้ (ถ้ายังอยู่ในคลัง) */
  event: EventRef | null;
  items: ExportReportItem[];
}

// ───────────────────────── ย่อไฟล์ต้นฉบับในที่เดิม ─────────────────────────

/** แผนย่อไฟล์ต้นฉบับ: ต้นฉบับขนาดเต็มของรูปที่ย่อไปถังขยะ ข้อมูลในคลัง (ใบหน้า ชื่อ) อยู่ครบ */
export interface ShrinkPlan {
  planId: Id;
  resize: ExportSizing;
  inputCount: number;
  plannedCount: number;
  alreadySmall: number;
  notJpeg: number;
  unavailable: number;
  /** ขนาดรวมของต้นฉบับที่จะย่อ และขนาดโดยประมาณหลังย่อ */
  sourceBytes: number;
  estimatedBytes: number;
}

export interface ShrinkReportItem {
  photoId: Id;
  filename: string;
  status: 'planned' | 'replacing' | 'shrunk' | 'skipped' | 'unavailable' | 'failed' | 'cancelled';
  /** เหตุผลที่ข้ามหรือไม่สำเร็จ */
  note: string | null;
}

export interface ShrinkReport {
  jobId: Id;
  resize: ExportSizing;
  inputCount: number;
  shrunk: number;
  skipped: number;
  failed: number;
  unavailable: number;
  cancelled: number;
  /** ยังไม่ได้ทำ หรือค้างระหว่างแทนที่ (ทำต่อเมื่อเปิดแอปครั้งหน้า) */
  pending: number;
  /** ขนาดรวมก่อนและหลังย่อ ของรูปที่ย่อสำเร็จ */
  sourceBytes: number;
  outputBytes: number;
  items: ShrinkReportItem[];
}

// ───────────────────────── ย้ายข้อมูลเดิม (dry-run เท่านั้น) ─────────────────────────

/** ผลจับคู่รูปของกิจกรรมหนึ่งกับไฟล์ที่ตำแหน่งใหม่ (จับคู่จากตำแหน่งในโฟลเดอร์ + ขนาดไฟล์) */
export interface RelinkEvent {
  eventId: Id;
  title: string;
  oldFolder: string;
  newFolder: string;
  photos: number;
  matched: number;
  /** ไม่พบไฟล์ที่ตำแหน่งเดิมในโฟลเดอร์ใหม่ */
  missing: number;
  /** พบไฟล์ชื่อเดิมแต่ขนาดต่างจากที่บันทึกไว้ */
  changed: number;
}

export interface RelinkPreview {
  event: RelinkEvent;
  /** กิจกรรมอื่นจากโฟลเดอร์แม่เดียวกันที่หาไม่เจอ และพบที่ตำแหน่งใหม่แบบเดียวกัน */
  siblings: RelinkEvent[];
  siblingsNotFound: number;
}

export interface RelinkResult {
  events: number;
  photosRelinked: number;
  photosUnresolved: number;
  dataRevision: number;
}

export interface BackupCounts {
  events: number;
  photos: number;
  persons: number;
  confirmations: number;
  faces: number;
}

/** ชุดสำรองหนึ่งชุด (เนื้อหาของ manifest.json) */
export interface BackupManifest {
  format: number;
  /** manual = ผู้ใช้สั่ง, auto = แอปสำรองประจำวัน, before_restore / before_upgrade = แอปเก็บไว้ก่อนเปลี่ยนคลัง */
  kind: 'manual' | 'auto' | 'before_restore' | 'before_upgrade';
  libraryId: Id;
  libraryName: string;
  appVersion: string;
  schemaVersion: number;
  createdAt: string;
  counts: BackupCounts;
  bytes: number;
  sha256: string;
  /** สิ่งที่ไม่รวมในชุดสำรอง: originals | thumbnails | face_crops | models */
  excluded: string[];
}

export interface BackupInfo extends BackupManifest {
  /** โฟลเดอร์ของชุดสำรอง */
  path: string;
}

export interface BackupStatus {
  lastBackupAt: string | null;
  lastBackupPath: string | null;
  backupsDir: string;
  /** ชุดที่แอปเก็บเอง ใหม่สุดก่อน */
  automatic: BackupInfo[];
  /** ชุดที่จะถูกใช้เป็นคลังเมื่อเปิดแอปครั้งถัดไป */
  pendingRestore: BackupManifest | null;
}

export interface RestorePreview {
  backup: BackupInfo;
  /** จำนวนในคลังที่เปิดอยู่ ซึ่งจะถูกแทนที่ */
  current: BackupCounts;
  sameLibrary: boolean;
  needsUpgrade: boolean;
}

export interface LegacyReport {
  path: string;
  recognized: boolean;
  persons: number;
  duplicateNames: number;
  groups: number;
  referenceSamples: number;
  eventFolders: number;
  photos: number;
  photosMissingOnDisk: number;
  faces: number;
  embeddingDim: number | null;
  rejections: number;
  dismissedFaces: number;
  notes: string[];
}

// ───────────────────────── ข้อมูลวินิจฉัย (S22) ─────────────────────────

/**
 * รายงานที่ผู้ใช้ตรวจก่อนบันทึก: มีแต่รุ่น สถานะ รหัสข้อผิดพลาด และจำนวน
 * ไม่มีรูป ข้อมูลใบหน้า ชื่อบุคคล/กิจกรรม/ไฟล์ หรือที่อยู่โฟลเดอร์ (DECISIONS ข้อ 55)
 */
export interface DiagnosticsPreview {
  previewId: Id;
  generatedAt: string;
  sections: { title: string; rows: { label: string; value: string }[] }[];
  /** สิ่งที่ไม่อยู่ในรายงาน */
  excluded: string[];
  /** เนื้อหาไฟล์ตรงตามที่จะบันทึก */
  text: string;
  fileName: string;
}

// ───────────────────────── ตารางคำสั่ง ─────────────────────────

/** ชื่อคำสั่ง → [args, result] ใช้กับ `call()` ใน `client.ts` */
export interface Commands {
  get_capabilities: [Record<string, never>, Capabilities];
  get_library_summary: [Record<string, never>, LibrarySummary];
  preview_diagnostics: [Record<string, never>, DiagnosticsPreview];
  export_diagnostics: [{ previewId: Id; folder: string }, { path: string }];

  preview_import: [{ path: string }, ImportPreview];
  cancel_import_preview: [{ previewId: Id }, null];
  commit_import: [CommitImportArgs, ImportCommitResult];

  /** archived: true = ที่ถูกนำออกจากคลัง (รายการแยก) · kind: กิจกรรม (ค่าเริ่มต้น) หรืองานแต่งภาพ */
  list_events: [{ text?: string; archived?: boolean; kind?: EventKind }, EventSummary[]];
  /** ย้ายไปเป็นงานแต่งภาพ หรือกลับเป็นกิจกรรม: รูป การแต่ง และชื่อบุคคลอยู่ครบ · `eventIds` ที่คืน = ที่เปลี่ยนจริง */
  set_event_kind: [{ eventIds: Id[]; kind: EventKind }, { kind: EventKind; eventIds: Id[] }];
  set_edit_job_finished: [{ eventId: Id; finished: boolean }, null];
  /** นำกิจกรรมออกจากคลัง / นำกลับ: ไม่ลบไฟล์ ไม่ลบชื่อบุคคล รูปของกิจกรรมหายจาก/กลับเข้าผลค้นหาและหน้าบุคคล */
  set_event_archived: [{ eventId: Id; archived: boolean }, EventArchiveResult];
  /** หลายกิจกรรมในธุรกรรมเดียว แจ้งหน้าจอครั้งเดียว · `missing` = รหัสที่ไม่พบกิจกรรม (ไม่หยุดตัวที่เหลือ) */
  set_events_archived: [{ eventIds: Id[]; archived: boolean }, { events: EventArchiveResult[]; missing: Id[] }];
  /** ตรวจโฟลเดอร์ของทุกกิจกรรม: ที่ถูกลบ → นำออกจากคลังเอง · ที่กลับมา → นำกลับเอง · เขียนเฉพาะเมื่อมีอะไรเปลี่ยน */
  sync_source_availability: [Record<string, never>, SourceSync];
  get_event_root: [Record<string, never>, EventRoot | null];
  preview_event_root: [{ path: string }, EventRootPreview];
  set_event_root: [{ path: string; skipped: string[] }, SourceSync];
  clear_event_root: [Record<string, never>, null];
  /** นำรูปที่ไม่พบไฟล์ออกจากคลัง: ตรวจดิสก์ตอนสั่ง รูปที่ยังมีไฟล์ไม่ถูกนำออก · SOURCE_UNAVAILABLE เมื่อไม่พบโฟลเดอร์ของกิจกรรม */
  remove_missing_photos: [{ eventId: Id }, RemoveMissingResult];
  get_event: [{ eventId: Id }, EventDetail];
  update_event: [UpdateEventArgs, EventDetail];
  /** ตรวจรูปใหม่ในโฟลเดอร์ของกิจกรรม */
  rescan_event: [{ eventId: Id; requestId: Id }, JobSnapshot];
  set_event_cover: [{ eventId: Id; photoId: Id }, EventDetail];
  list_event_tags: [Record<string, never>, EventTagSummary[]];
  create_event_tag: [{ name: string; color: EventTagColor }, EventTagSummary];
  update_event_tag: [{ tagId: Id; name: string; color: EventTagColor }, EventTagSummary];
  delete_event_tag: [{ tagId: Id }, null];
  set_events_tag: [{ eventIds: Id[]; tagId: Id; tagged: boolean }, EventTagResult];
  reveal_event_folder: [{ eventId: Id }, null];

  query_photos: [SearchParams, PhotoPage];
  prepare_face_query: [{ path: string }, FaceQuery];
  get_face_query: [{ queryId: string }, FaceQuery];
  run_face_search: [{ queryId: string; faceIndex: number } | { faceId: Id }, FaceSearch];
  get_photo_details: [{ photoId: Id }, PhotoDetails];
  reveal_photo: [{ photoId: Id }, null];
  open_photo: [{ photoId: Id }, null];
  search_suggestions: [{ text: string; limit?: number }, SearchSuggestions];

  list_people: [{ text?: string; includeArchived?: boolean; groupId?: Id; pinnedOnly?: boolean }, PersonSummary[]];
  get_person: [{ personId: Id }, PersonDetail];
  save_person: [SavePersonArgs, PersonDetail];
  set_person_archived: [{ personId: Id; archived: boolean }, PersonSummary];
  list_person_faces: [{ personId: Id }, PersonFace[]];
  set_person_cover: [{ personId: Id; faceId: Id }, PersonSummary];
  list_home_people: [{ limit?: number }, HomePeople];
  set_person_pinned: [{ personId: Id; pinned: boolean }, PersonSummary];
  /** รวมบุคคลที่ซ้ำ (sourceIds) เข้ากับ targetId — ใบหน้าตัวอย่าง คำยืนยัน กลุ่ม ชื่ออื่น และหมุดย้ายมาที่ targetId; ย้อนได้ด้วย `undo_operation` (operationId) */
  merge_persons: [{ targetId: Id; sourceIds: Id[]; requestId: Id }, { personId: Id; merged: number; operationId: Id }];
  /** S17 ดูก่อนแยกใบหน้าที่ผิด: ใบหน้าของบุคคลนี้ในรูปที่เลือก (`destinationId` = คนในรายชื่อที่จะย้ายไป) */
  preview_split_faces: [{ personId: Id; photoIds: Id[]; destinationId?: Id | null }, SplitPreview];
  split_faces: [{ requestId: Id; personId: Id; faceIds: Id[]; destination: SplitDestination }, SplitResult];
  /** ย้อนรายการที่บันทึกไว้ (ตอนนี้ = แยกใบหน้า) ทั้งชุด — ใบหน้าที่ถูกแก้ต่อแล้วทำให้ตอบ VERSION_CONFLICT และไม่เปลี่ยนอะไร */
  undo_operation: [{ operationId: Id }, UndoResult];
  /** S19 ประวัติการแก้ข้อมูล ใหม่ไปเก่า: before = nextBefore ของหน้าก่อน */
  list_operations: [{ limit?: number; before?: Id; undoableOnly?: boolean }, OperationPage];
  /** เรียกเฉพาะเมื่อผู้ใช้ตั้งใจเปิดดู (เปิด S09 หรือกดดูเร็วสำเร็จ) */
  record_person_view: [{ personId: Id }, null];
  set_home_people_tab: [{ tab: 'pinned' | 'recent' }, null];
  get_person_quick_view: [{ personId: Id }, PersonQuickViewData];
  list_groups: [Record<string, never>, GroupSummary[]];
  create_group: [{ name: string }, GroupSummary];
  delete_group: [{ groupId: Id }, null];
  rename_group: [{ groupId: Id; name: string }, GroupSummary];
  add_group_members: [{ groupId: Id; personIds: Id[] }, GroupMembersResult];
  remove_group_members: [{ groupId: Id; personIds: Id[] }, GroupMembersResult];

  create_manual_face: [CreateManualFaceArgs, FaceMutationResult];
  /** กำหนดบุคคลให้ใบหน้าที่เลือก (เปลี่ยนคน = เพิกถอนของเดิมแล้วสร้างใหม่ใน transaction เดียว) */
  assign_faces: [{ requestId: Id; faceIds: Id[]; personId?: Id; newPersonName?: string }, FaceMutationResult];
  /** "ไม่ใช่บุคคลนี้": เพิกถอนชื่อ แต่กรอบใบหน้ายังอยู่ */
  unassign_faces: [{ faceIds: Id[] }, FaceMutationResult];
  /** เอากรอบออก (ไม่ใช่ใบหน้า หรือคนที่ไม่ได้สนใจ): ไม่แสดงอีก เพิกถอนชื่อด้วย */
  ignore_faces: [{ faceIds: Id[] }, FaceMutationResult];

  list_jobs: [{ activeOnly?: boolean; limit?: number }, JobSnapshot[]];
  get_job: [{ jobId: Id }, JobSnapshot];
  list_job_errors: [{ jobId: Id }, JobErrorItem[]];
  pause_job: [{ jobId: Id }, JobSnapshot];
  resume_job: [{ jobId: Id }, JobSnapshot];
  cancel_job: [{ jobId: Id }, JobSnapshot];
  retry_failed_items: [{ jobId: Id }, JobSnapshot];

  /** แช่แข็งผลค้นหาทั้งหมด ณ ตอนนี้ (ไม่ใช่เฉพาะหน้าที่โหลด) */
  create_selection: [SearchParams, SelectionSnapshot];
  preview_export: [
    { selection: SelectionSpec; destination: string; resize?: ExportSizing; watermark?: WatermarkSpec | null; folder?: ExportFolder; naming?: ExportNaming | null },
    ExportPlan,
  ];
  /** ส่งออกแยกโฟลเดอร์ตามบุคคล: ทุกรูปของแต่ละคน ทั้งคลัง หรือเฉพาะกิจกรรม `eventId` (ครอบด้วยโฟลเดอร์ชื่อกิจกรรม) */
  preview_person_export: [{ personIds: Id[]; eventId?: Id | null; destination: string; resize?: ExportSizing; watermark?: WatermarkSpec | null; naming?: ExportNaming | null }, ExportPlan];
  suggest_event_export: [{ jobId: Id }, EventExportSuggestion];
  preview_event_export: [{ jobId: Id; photos: EventExportPhotos; yearFolder: string; folderName: string; resize?: ExportSizing; naming?: ExportNaming | null }, ExportPlan];
  start_export: [{ planId: Id; requestId: Id }, JobSnapshot];
  get_export_report: [{ jobId: Id }, ExportReport];
  /** แสดงโฟลเดอร์ปลายทางของงานส่งออกในตัวจัดการไฟล์ */
  reveal_export_destination: [{ jobId: Id }, null];
  save_photo_edit: [{ photoId: Id; settings: EditSettings }, PhotoDetails];
  /** หลอดดูดสี: อุณหภูมิสีและโทนสีที่ทำให้จุดนั้นเป็นสีเทา (คิดจากภาพต้นทางใน Rust) */
  preview_white_balance: [PreviewPointArgs, { temperature: number; tint: number }];
  /** ปรับอัตโนมัติ: ค่าแสง เงา จุดขาว จุดดำ ที่เสนอจากส่วนที่ตัดแล้ว — `settings.adjust` คือจุดตั้งต้น */
  preview_auto_light: [PreviewPointArgs, Pick<EditAdjust, 'exposure' | 'shadows' | 'whites' | 'blacks'>];
  /** ปิดช่องขยาย 100%: คืนหน่วยความจำของภาพเต็มขนาด */
  close_loupe: [{ photoId: Id }, null];
  reset_photo_edit: [{ photoId: Id }, PhotoDetails];
  /** `fromPhotoId` = รูปที่คัดลอกการแต่งมา: ค่าแต่งหน้าที่ตั้งแยกไว้ตามคนเดิมไป */
  apply_photo_edits: [{ selection: SelectionSpec; settings: EditSettings; parts: EditParts; fromPhotoId?: Id }, ApplyEditsResult];
  list_edit_presets: [Record<string, never>, EditPreset[]];
  /** masks: เก็บเฉพาะ Mask ตัวคนที่มีผล */
  save_edit_preset: [{ name: string; adjust: EditAdjust; masks?: EditMask[] }, EditPreset];
  /** คืนรายการทั้งหมดหลังเปลี่ยน */
  rename_edit_preset: [{ id: Id; name: string }, EditPreset[]];
  delete_edit_preset: [{ id: Id }, EditPreset[]];
  /** null = ไม่มีตัวโปรด */
  set_favorite_preset: [{ id: Id | null }, EditPreset[]];
  get_auto_edit_status: [{ eventId: Id }, AutoEditStatus];
  /** null = ไม่มีรูปที่ยังไม่ได้แต่ง */
  start_auto_edit: [{ eventId: Id }, JobSnapshot | null];
  import_lightroom_preset: [{ path: string }, EditPreset];
  ai_status: [Record<string, never>, AiCliStatus[]];
  /** เปิดหน้าล็อกอินในเบราว์เซอร์และรอจนเสร็จ — ผลอยู่ในเหตุการณ์ `finished` ของ `ai_events` · หยุดด้วย `ai_cancel` */
  ai_login: [{ provider: AiProvider }, { turnId: Id }];
  ai_start: [AiStartArgs, { turnId: Id }];
  ai_events: [{ turnId: Id; after: number }, { events: AiEvent[]; done: boolean }];
  ai_cancel: [{ turnId: Id }, null];
  /** คืนจำนวนรูปที่ย้อน */
  ai_undo: [{ turnId: Id }, number];
  ai_generate: [{ selection: SelectionSpec; prompt: string; template?: string | null; styleReference?: AiReference | null }, { turnId: Id }];
  /** รูปในชุดที่เลือก (รหัส + ชื่อไฟล์) */
  selection_photos: [{ selection: SelectionSpec; limit?: number }, { total: number; items: { id: Id; filename: string }[] }];
  ai_generate_info: [Record<string, never>, { outputRoot: string; maxPhotos: number }];
  list_watermarks: [Record<string, never>, WatermarkInfo[]];
  add_watermark: [{ path: string }, WatermarkInfo];
  /** คืนรายการที่เหลือ */
  delete_watermark: [{ id: Id }, WatermarkInfo[]];
  preview_shrink: [{ selection: SelectionSpec; resize: ExportSizing }, ShrinkPlan];
  start_shrink: [{ planId: Id; requestId: Id }, JobSnapshot];
  get_shrink_report: [{ jobId: Id }, ShrinkReport];

  preview_relink: [{ eventId: Id; newFolder: string }, RelinkPreview];
  commit_relink: [{ eventId: Id; newFolder: string; includeSiblings: boolean }, RelinkResult];
  get_backup_status: [Record<string, never>, BackupStatus];
  create_backup: [{ destination: string }, BackupInfo];
  preview_restore: [{ path: string }, RestorePreview];
  stage_restore: [{ path: string }, RestorePreview];
  cancel_restore: [Record<string, never>, BackupStatus];
  preview_legacy_import: [{ path?: string }, LegacyReport];
  /** นำรายชื่อบุคคล กลุ่ม และใบหน้าตัวอย่างจากรุ่น Python เข้าคลัง (อ่านฐานเดิมอย่างเดียว รันซ้ำไม่สร้างคนซ้ำ) */
  import_legacy_people: [{ path?: string; requestId: Id }, LegacyImportResult];
  /** สิ่งที่เสนอให้ทำตอนเปิดแอปครั้งแรก (S01) นอกเหนือจากสถานะตัววิเคราะห์ใบหน้าใน get_capabilities */
  get_setup_state: [Record<string, never>, SetupState];
  /** ผู้ใช้ปิดหน้าต่างข้อเสนอแล้ว: จำไว้กับคลัง ไม่เปิดเองอีก */
  dismiss_setup: [Record<string, never>, null];

  /** ดาวน์โหลดและติดตั้งตัววิเคราะห์ใบหน้า (ครั้งเดียว) แล้ววิเคราะห์รูปที่มีในคลังต่อให้เอง */
  install_face_model: [Record<string, never>, JobSnapshot];
  /** สั่งวิเคราะห์ใบหน้าของรูปที่ยังไม่ได้วิเคราะห์ (ทั้งคลัง หรือเฉพาะกิจกรรม) */
  analyze_faces: [{ eventId?: Id }, { jobIds: Id[] }];

  get_review_overview: [{ eventId?: Id }, ReviewOverview];
  get_review_faces: [{ kind: 'person' | 'cluster'; id: Id; eventId?: Id; reviewRevision: number }, ReviewGroupFaces];
  /** "ไม่ใช่บุคคลนี้" สำหรับข้อเสนอของ AI: จำคู่ ใบหน้า–บุคคล ไว้ไม่เสนอซ้ำ ใบหน้ายังอยู่ให้เลือกคนอื่น */
  reject_suggestions: [{ faceIds: Id[]; personId: Id }, { dataRevision: number }];
  /** คัดก่อนแต่ง: flag null = ล้างกลับเป็นยังไม่คัด */
  set_photo_flags: [{ selection: SelectionSpec; flag: PhotoFlag | null }, { updated: number }];
  get_cull_status: [{ eventId: Id }, CullStatus];
  /** null = วัดครบแล้ว */
  start_cull_analysis: [{ eventId: Id }, JobSnapshot | null];
  preview_cull: [{ eventId: Id; level: number }, CullPreview];
  /** keep / drop = รูปที่ผู้ใช้กดเปลี่ยนเองก่อนใช้ผล (เป็นการคัดของผู้ใช้) */
  apply_cull: [{ eventId: Id; level: number; keep?: Id[]; drop?: Id[] }, { picked: number; rejected: number; updated: number }];
  clear_ai_picks: [{ eventId: Id }, { cleared: number }];
  suggest_composition: [{ photoId: Id; source: PreviewSource; settings: EditSettings; ratio?: number | null }, Composition];
  /** Mask ตัวคน (DECISIONS ข้อ 40): สถานะของตัวแยกตัวคน */
  get_subject_status: [Record<string, never>, SubjectStatus];
  /** `fill` = ตัวเติมฉากหลังของตัวผอมด้วย (ดาวน์โหลดตัวแยกตัวคนด้วยถ้ายังไม่มี) */
  install_subject_model: [{ fill?: boolean; parts?: boolean; sky?: boolean; eyes?: boolean }, JobSnapshot];
  /**
   * คิดภาพน้ำหนักตัวคนของรูปไว้ก่อน (ราว 7 วินาทีครั้งแรก) · `fill` = เติมฉากหลังของตัวผอมด้วย จากภาพตั้งต้นของการแต่ง
   * (`fromRaw` = ภาพจาก RAW คู่) — ยังไม่ติดตั้ง = MODEL_NOT_READY
   */
  prepare_subject: [
    { photoId: Id; fill?: boolean; fromRaw?: boolean; parts?: boolean; sky?: boolean },
    { found: boolean; skyFound?: boolean },
  ];
  /** หาจุดบนใบหน้าในกรอบ (บนภาพเดิม) ไว้ก่อน · found = หน้าที่หาจุดได้ (หันข้างหรือเล็กเกินไป = หาไม่ได้) — ยังไม่ติดตั้ง = MODEL_NOT_READY */
  prepare_faces: [{ photoId: Id; faces: Retouch['faces'] }, { found: boolean[] }];
  /**
   * ลบคน/สิ่งของ: คิดภาพที่เติมของแต่ละกรอบไว้ก่อน (ราว 3–8 วินาทีต่อกรอบครั้งแรก) — `found` ต่อกรอบ: พบคน/สิ่งที่เด่น
   * (ไม่พบ = ลบทั้งกรอบ) · ยังไม่ติดตั้งตัวแยกตัวคน/ตัวเติมฉากหลัง = MODEL_NOT_READY
   */
  prepare_removals: [{ photoId: Id; fromRaw?: boolean; removals: Removal[] }, { found: boolean[] }];
  /**
   * เส้นแปรงที่เพิ่งระบายบนภาพที่เห็น: จุดของเส้น (สัดส่วนบนกรอบของภาพเดิม) → จุดบนภาพเดิมของเนื้อภาพตรงนั้น เมื่อรีทัช
   * (หน้าเรียว/หน้าผอม ตัวผอม) ขยับเนื้อภาพไปแล้ว — เส้นจึงอยู่ใต้แปรงพอดีและตามตัวคนไป (DECISIONS ข้อ 69)
   */
  brush_points: [{ photoId: Id; source: PreviewSource; settings: EditSettings; points: [number, number][] }, { points: [number, number][] }];
  /** ย้อน "ไม่ใช่บุคคลนี้": ใบหน้ากลับไปให้ AI จัดได้ตามเดิม */
  restore_suggestions: [{ faceIds: Id[]; personId: Id }, { dataRevision: number }];
}

export type CommandName = keyof Commands;

/**
 * Asset ที่ Rust เสิร์ฟให้ `<img>` โดยรับเฉพาะ ID ทึบ (ไม่มี path จากฝั่ง UI)
 *   thumb/{photoId}            ภาพย่อ ~512px (JPEG, หมุนตาม EXIF แล้ว)
 *   photo/{photoId}            ไฟล์ต้นฉบับสำหรับตัวดูภาพ (404 เมื่อต้นทางไม่พร้อม)
 *   face/{faceId}              ภาพครอปใบหน้า ~256px
 *   draft/{previewId}/{draftId} รูปตัวอย่างในหน้าตรวจรายการก่อนเพิ่ม
 *   sample/{sampleId}          ครอปใบหน้าตัวอย่างของบุคคลที่นำเข้าจากรุ่นเดิม
 */
export type AssetKind = 'thumb' | 'photo' | 'full' | 'original' | 'rawframe' | 'face' | 'draft' | 'sample' | 'watermark' | 'facequery';

/** Event ที่ Rust ส่งหลัง commit สำเร็จ (ในแอป Tauri); UI ต้องทำงานได้แม้ไม่ได้รับ (ใช้ polling) */
export interface DataChangedEvent {
  dataRevision: number;
  scopes: ('events' | 'photos' | 'people' | 'jobs')[];
}

// ───────────────────────── อัปเดตแอป ─────────────────────────

/** สถานะตัวอัปเดตของเปลือก Tauri (`src-tauri/src/updater.rs`) — ไม่ใช่คำสั่งโดเมน จึงไม่อยู่ใน `Commands` */
export interface UpdateStatus {
  /** unsupported = build นี้ไม่ตรวจหารุ่นใหม่ (รุ่นสำหรับพัฒนา) */
  state: 'unsupported' | 'idle' | 'checking' | 'up_to_date' | 'downloading' | 'ready' | 'installing' | 'failed';
  currentVersion: string;
  /** รุ่นใหม่ที่พบ */
  version: string | null;
  /** ข้อความ "มีอะไรใหม่" บรรทัดละเรื่อง */
  notes: string | null;
  downloaded: number;
  total: number | null;
  /** เหตุที่ตรวจหรือดาวน์โหลดไม่สำเร็จ */
  message: string | null;
  /** เวลาที่ตรวจสำเร็จครั้งล่าสุด (มิลลิวินาทีจาก Unix epoch) */
  checkedAt: number | null;
}
