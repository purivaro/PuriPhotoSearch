//! จุดรับคำสั่งทั้งหมดจาก UI (Blueprint หมวด 12)
//!
//! ทุกคำสั่งเป็นคำสั่งระดับโดเมนที่มี argument แบบมีชนิด: ไม่มี SQL, shell หรือ path อ่านไฟล์อิสระจากฝั่ง UI
//! `src-tauri` ลงทะเบียนหนึ่งคำสั่ง Tauri ต่อหนึ่งชื่อใน [`COMMAND_NAMES`] แล้วส่งมาที่ [`dispatch`];
//! dev bridge ใช้ dispatch ตัวเดียวกัน จึงไม่มีพฤติกรรมสองชุด

use crate::error::{AppError, Result};
use crate::{
    ai, assets, assistant, availability, backup, catalog, db, diagnostics, edit, edit_jobs, event_export, event_root,
    export, faces, history, import, jobs, legacy, media, naming, people, platform, preset, relink, review, setup,
    shrink, split, tags, watermark, App,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

pub use assets::Asset;

#[derive(Deserialize)]
#[serde(tag = "cmd", content = "args", rename_all = "snake_case")]
enum Command {
    GetCapabilities {},
    GetLibrarySummary {},
    /// S22 ข้อมูลวินิจฉัย: สร้างรายงานให้ผู้ใช้ตรวจ แล้วบันทึกฉบับนั้นลงโฟลเดอร์ที่เลือก
    PreviewDiagnostics {},
    ExportDiagnostics(diagnostics::ExportArgs),

    PreviewImport {
        path: String,
    },
    #[serde(rename_all = "camelCase")]
    CancelImportPreview {
        preview_id: String,
    },
    CommitImport(import::CommitArgs),

    ListEvents {
        text: Option<String>,
        /// true = กิจกรรมที่ถูกนำออกจากคลัง (รายการแยก)
        #[serde(default)]
        archived: bool,
        /// กิจกรรม (ค่าเริ่มต้น) หรืองานแต่งภาพ (DECISIONS ข้อ 102)
        #[serde(default)]
        kind: catalog::EventKind,
    },
    #[serde(rename_all = "camelCase")]
    SetEventArchived {
        event_id: String,
        archived: bool,
    },
    /// หลายกิจกรรมในธุรกรรมเดียว แจ้งหน้าจอครั้งเดียว
    #[serde(rename_all = "camelCase")]
    SetEventsArchived {
        event_ids: Vec<String>,
        archived: bool,
    },
    /// กิจกรรม ↔ งานแต่งภาพ (DECISIONS ข้อ 102)
    #[serde(rename_all = "camelCase")]
    SetEventKind {
        event_ids: Vec<String>,
        kind: catalog::EventKind,
    },
    #[serde(rename_all = "camelCase")]
    SetEditJobFinished {
        event_id: String,
        finished: bool,
    },
    /// ตรวจโฟลเดอร์ของทุกกิจกรรม: ที่ถูกลบ → นำออกจากคลังเอง · ที่กลับมา → นำกลับเอง (DECISIONS ข้อ 68)
    SyncSourceAvailability {},
    /// โฟลเดอร์กิจกรรม (DECISIONS ข้อ 103): ที่ผูกไว้ · ดูก่อนผูก · ผูก (แล้วตรวจทันที) · เลิกผูก
    GetEventRoot {},
    PreviewEventRoot {
        path: String,
    },
    SetEventRoot {
        path: String,
        skipped: std::collections::BTreeSet<String>,
    },
    ClearEventRoot {},
    #[serde(rename_all = "camelCase")]
    RemoveMissingPhotos {
        event_id: String,
    },
    #[serde(rename_all = "camelCase")]
    GetEvent {
        event_id: String,
    },
    UpdateEvent(catalog::UpdateEventArgs),
    #[serde(rename_all = "camelCase")]
    RescanEvent {
        event_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SetEventCover {
        event_id: String,
        photo_id: String,
    },
    #[serde(rename_all = "camelCase")]
    RevealEventFolder {
        event_id: String,
    },
    ListEventTags {},
    CreateEventTag {
        name: String,
        color: String,
    },
    #[serde(rename_all = "camelCase")]
    UpdateEventTag {
        tag_id: String,
        name: String,
        color: String,
    },
    #[serde(rename_all = "camelCase")]
    DeleteEventTag {
        tag_id: String,
    },
    /// ติด (`tagged`) หรือนำป้ายหนึ่งออกจากหลายกิจกรรม
    #[serde(rename_all = "camelCase")]
    SetEventsTag {
        event_ids: Vec<String>,
        tag_id: String,
        tagged: bool,
    },

    QueryPhotos(catalog::SearchParams),
    /// ค้นด้วยใบหน้าตัวอย่าง (DECISIONS ข้อ 47): เตรียมภาพนอกคลัง → เลือกใบหน้า → ค้น
    PrepareFaceQuery {
        path: String,
    },
    #[serde(rename_all = "camelCase")]
    GetFaceQuery {
        query_id: String,
    },
    RunFaceSearch(crate::face_search::RunArgs),
    #[serde(rename_all = "camelCase")]
    GetPhotoDetails {
        photo_id: String,
    },
    #[serde(rename_all = "camelCase")]
    RevealPhoto {
        photo_id: String,
    },
    #[serde(rename_all = "camelCase")]
    OpenPhoto {
        photo_id: String,
    },
    SearchSuggestions {
        text: String,
        limit: Option<i64>,
    },

    ListPeople(people::ListArgs),
    #[serde(rename_all = "camelCase")]
    GetPerson {
        person_id: String,
    },
    SavePerson(people::SaveArgs),
    #[serde(rename_all = "camelCase")]
    SetPersonArchived {
        person_id: String,
        archived: bool,
    },
    #[serde(rename_all = "camelCase")]
    ListPersonFaces {
        person_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SetPersonCover {
        person_id: String,
        face_id: String,
    },
    ListHomePeople {
        limit: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    SetPersonPinned {
        person_id: String,
        pinned: bool,
    },
    #[serde(rename_all = "camelCase")]
    RecordPersonView {
        person_id: String,
    },
    SetHomePeopleTab {
        tab: String,
    },
    #[serde(rename_all = "camelCase")]
    GetPersonQuickView {
        person_id: String,
    },
    #[serde(rename_all = "camelCase")]
    MergePersons {
        target_id: String,
        source_ids: Vec<String>,
        request_id: String,
    },
    /// S17 แยกใบหน้าที่ผิดออกจากบุคคล: ดูก่อน → ย้าย → ย้อนได้
    #[serde(rename_all = "camelCase")]
    PreviewSplitFaces {
        person_id: String,
        photo_ids: Vec<String>,
        destination_id: Option<String>,
    },
    SplitFaces(split::SplitArgs),
    #[serde(rename_all = "camelCase")]
    UndoOperation {
        operation_id: String,
    },
    /// S19 ประวัติการแก้ข้อมูล: ใหม่ไปเก่า ทีละหน้า
    #[serde(rename_all = "camelCase")]
    ListOperations {
        limit: Option<i64>,
        before: Option<String>,
        undoable_only: Option<bool>,
    },
    ListGroups {},
    CreateGroup {
        name: String,
    },
    #[serde(rename_all = "camelCase")]
    DeleteGroup {
        group_id: String,
    },
    #[serde(rename_all = "camelCase")]
    RenameGroup {
        group_id: String,
        name: String,
    },
    #[serde(rename_all = "camelCase")]
    AddGroupMembers {
        group_id: String,
        person_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    RemoveGroupMembers {
        group_id: String,
        person_ids: Vec<String>,
    },

    CreateManualFace(faces::CreateManualArgs),
    AssignFaces(faces::AssignArgs),
    #[serde(rename_all = "camelCase")]
    UnassignFaces {
        face_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    IgnoreFaces {
        face_ids: Vec<String>,
    },

    #[serde(rename_all = "camelCase")]
    ListJobs {
        active_only: Option<bool>,
        limit: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    GetJob {
        job_id: String,
    },
    #[serde(rename_all = "camelCase")]
    ListJobErrors {
        job_id: String,
    },
    #[serde(rename_all = "camelCase")]
    PauseJob {
        job_id: String,
    },
    #[serde(rename_all = "camelCase")]
    ResumeJob {
        job_id: String,
    },
    #[serde(rename_all = "camelCase")]
    CancelJob {
        job_id: String,
    },
    #[serde(rename_all = "camelCase")]
    RetryFailedItems {
        job_id: String,
    },

    CreateSelection(catalog::SearchParams),
    PreviewExport {
        selection: export::SelectionSpec,
        destination: String,
        /// ไม่ส่งมา = คัดลอกต้นฉบับ (เหมือนรุ่นก่อน)
        #[serde(default)]
        resize: export::Sizing,
        #[serde(default)]
        watermark: Option<watermark::WatermarkSpec>,
        /// โฟลเดอร์ใต้ปลายทาง และชื่อไฟล์ (DECISIONS ข้อ 93) · ไม่ส่งมา = วางที่ปลายทาง ใช้ชื่อเดิม
        #[serde(default)]
        folder: naming::Folder,
        #[serde(default)]
        naming: Option<naming::Naming>,
    },
    /// ส่งออกแยกโฟลเดอร์ตามบุคคล: ทุกรูปของแต่ละคน (ทั้งคลัง หรือเฉพาะกิจกรรม `event_id`)
    #[serde(rename_all = "camelCase")]
    PreviewPersonExport {
        person_ids: Vec<String>,
        #[serde(default)]
        event_id: Option<String>,
        destination: String,
        #[serde(default)]
        resize: export::Sizing,
        #[serde(default)]
        watermark: Option<watermark::WatermarkSpec>,
        #[serde(default)]
        naming: Option<naming::Naming>,
    },
    #[serde(rename_all = "camelCase")]
    SavePhotoEdit {
        photo_id: String,
        settings: edit::EditSettings,
    },
    #[serde(rename_all = "camelCase")]
    ResetPhotoEdit {
        photo_id: String,
    },
    #[serde(rename_all = "camelCase")]
    ApplyPhotoEdits {
        selection: export::SelectionSpec,
        settings: edit::EditSettings,
        parts: edit::EditParts,
        /// รูปที่คัดลอกการแต่งมา (ค่าแต่งหน้าที่ตั้งแยกไว้ตามคนเดิมไป)
        from_photo_id: Option<String>,
    },
    ListEditPresets {},
    /// ตั้ง preset ตัวโปรดของ “แต่งให้เลย” (DECISIONS ข้อ 79)
    SetFavoritePreset {
        id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    GetAutoEditStatus {
        event_id: String,
    },
    /// แต่งทุกรูปที่ยังไม่ได้แต่งของกิจกรรมด้วย preset ตัวโปรด + แสงตามใบหน้า
    #[serde(rename_all = "camelCase")]
    StartAutoEdit {
        event_id: String,
    },
    SaveEditPreset {
        name: String,
        adjust: crate::adjust::Adjust,
        /// Mask ตัวคนที่รวมไว้ใน preset (DECISIONS ข้อ 40)
        #[serde(default)]
        masks: Vec<crate::masks::Mask>,
    },
    RenameEditPreset {
        id: String,
        name: String,
    },
    DeleteEditPreset {
        id: String,
    },
    ImportLightroomPreset {
        path: String,
    },
    AiStatus {},
    /// ล็อกอิน CLI จากในแอป (ตอนนี้มีแค่ Gemini) — คืนรหัสรอบ อ่านผลด้วย `ai_events` และหยุดด้วย `ai_cancel`
    AiLogin {
        provider: assistant::Provider,
    },
    AiStart(assistant::StartArgs),
    #[serde(rename_all = "camelCase")]
    AiEvents {
        turn_id: String,
        #[serde(default)]
        after: usize,
    },
    #[serde(rename_all = "camelCase")]
    AiCancel {
        turn_id: String,
    },
    #[serde(rename_all = "camelCase")]
    AiUndo {
        turn_id: String,
    },
    AiGenerate(assistant::generate::GenerateArgs),
    AiGenerateInfo {},
    /// รูปในชุดที่เลือก (รหัส + ชื่อไฟล์) — ให้หน้าต่างแสดงให้เลือกภาพตัวอย่าง
    #[serde(rename_all = "camelCase")]
    SelectionPhotos {
        selection: export::SelectionSpec,
        #[serde(default)]
        limit: Option<usize>,
    },
    ListWatermarks {},
    AddWatermark {
        path: String,
    },
    DeleteWatermark {
        id: String,
    },
    #[serde(rename_all = "camelCase")]
    StartExport {
        plan_id: String,
        request_id: String,
    },
    /// ส่งออกงานแต่งภาพเป็นกิจกรรม (DECISIONS ข้อ 104)
    #[serde(rename_all = "camelCase")]
    SuggestEventExport {
        job_id: String,
    },
    #[serde(rename_all = "camelCase")]
    PreviewEventExport {
        job_id: String,
        photos: event_export::Photos,
        year_folder: String,
        folder_name: String,
        #[serde(default)]
        resize: export::Sizing,
        #[serde(default)]
        naming: Option<naming::Naming>,
    },
    #[serde(rename_all = "camelCase")]
    GetExportReport {
        job_id: String,
    },
    PreviewShrink {
        selection: export::SelectionSpec,
        resize: export::Resize,
    },
    #[serde(rename_all = "camelCase")]
    StartShrink {
        plan_id: String,
        request_id: String,
    },
    #[serde(rename_all = "camelCase")]
    GetShrinkReport {
        job_id: String,
    },
    #[serde(rename_all = "camelCase")]
    RevealExportDestination {
        job_id: String,
    },

    PreviewLegacyImport {
        path: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ImportLegacyPeople {
        path: Option<String>,
        request_id: String,
    },
    GetSetupState {},
    DismissSetup {},

    #[serde(rename_all = "camelCase")]
    PreviewRelink {
        event_id: String,
        new_folder: String,
    },
    #[serde(rename_all = "camelCase")]
    CommitRelink {
        event_id: String,
        new_folder: String,
        #[serde(default)]
        include_siblings: bool,
    },

    GetBackupStatus {},
    CreateBackup {
        destination: String,
    },
    PreviewRestore {
        path: String,
    },
    StageRestore {
        path: String,
    },
    CancelRestore {},

    InstallFaceModel {},
    #[serde(rename_all = "camelCase")]
    AnalyzeFaces {
        event_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    GetReviewOverview {
        event_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    GetReviewFaces {
        kind: String,
        id: String,
        event_id: Option<String>,
        review_revision: i64,
    },
    #[serde(rename_all = "camelCase")]
    RejectSuggestions {
        face_ids: Vec<String>,
        person_id: String,
    },
    #[serde(rename_all = "camelCase")]
    RestoreSuggestions {
        face_ids: Vec<String>,
        person_id: String,
    },

    PreviewWhiteBalance(crate::preview::PointRequest),
    PreviewAutoLight(crate::preview::PointRequest),
    /// ปิดช่องขยาย 100% ของหน้าแต่งภาพ: คืนหน่วยความจำของภาพเต็มขนาด (DECISIONS ข้อ 49)
    #[serde(rename_all = "camelCase")]
    CloseLoupe {
        photo_id: String,
    },
    /// คัดก่อนแต่ง (DECISIONS ข้อ 33): flag ไม่ส่ง/null = ล้างกลับเป็นยังไม่คัด
    SetPhotoFlags {
        selection: export::SelectionSpec,
        #[serde(default)]
        flag: Option<crate::picks::Flag>,
    },
    /// AI ช่วยคัดภาพ (DECISIONS ข้อ 37)
    #[serde(rename_all = "camelCase")]
    GetCullStatus {
        event_id: String,
    },
    #[serde(rename_all = "camelCase")]
    StartCullAnalysis {
        event_id: String,
    },
    #[serde(rename_all = "camelCase")]
    PreviewCull {
        event_id: String,
        level: u8,
    },
    #[serde(rename_all = "camelCase")]
    ApplyCull {
        event_id: String,
        level: u8,
        /// รูปที่ผู้ใช้กดเปลี่ยนเองก่อนใช้ผล (เก็บ / ไม่เอา) — เป็นการคัดของผู้ใช้
        #[serde(default)]
        keep: Vec<String>,
        #[serde(default)]
        drop: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    ClearAiPicks {
        event_id: String,
    },
    /// AI ช่วยจัดองค์ประกอบ (DECISIONS ข้อ 38)
    SuggestComposition(crate::preview::CompositionRequest),
    /// Mask ตัวคน (DECISIONS ข้อ 40)
    GetSubjectStatus {},
    /// `fill` = ตัวเติมฉากหลังของตัวผอมด้วย (DECISIONS ข้อ 41)
    InstallSubjectModel {
        #[serde(default)]
        fill: bool,
        /// ตัวแยกส่วนของคนด้วย (Mask ส่วนของคน — DECISIONS ข้อ 43)
        #[serde(default)]
        parts: bool,
        /// ตัวแยกท้องฟ้าด้วย (Mask ท้องฟ้า — DECISIONS ข้อ 44)
        #[serde(default)]
        sky: bool,
        /// ตัวดูตาตัวเดียว (AI ช่วยคัดภาพ — DECISIONS ข้อ 37)
        #[serde(default)]
        eyes: bool,
    },
    #[serde(rename_all = "camelCase")]
    PrepareSubject {
        photo_id: String,
        /// เติมฉากหลังของตัวผอมด้วย จากภาพตั้งต้นของการแต่ง (`from_raw` = ภาพจาก RAW คู่)
        #[serde(default)]
        fill: bool,
        #[serde(default)]
        from_raw: bool,
        /// คิดภาพน้ำหนักของส่วนของคนด้วย
        #[serde(default)]
        parts: bool,
        /// หาท้องฟ้าด้วย
        #[serde(default)]
        sky: bool,
    },
    /// หาจุดบนใบหน้าในแต่ละกรอบไว้ก่อน (แต่งหน้า — DECISIONS ข้อ 98)
    #[serde(rename_all = "camelCase")]
    PrepareFaces {
        photo_id: String,
        faces: Vec<[f64; 4]>,
    },
    /// คิดภาพที่เติมของกรอบที่จะลบ (ลบคน/สิ่งของ — DECISIONS ข้อ 42)
    #[serde(rename_all = "camelCase")]
    PrepareRemovals {
        photo_id: String,
        #[serde(default)]
        from_raw: bool,
        removals: Vec<crate::remove::Removal>,
    },
    /// จุดของเส้นแปรงที่ระบายบนภาพที่เห็น → จุดบนภาพเดิมของเนื้อภาพตรงนั้น (รีทัชขยับเนื้อภาพ — DECISIONS ข้อ 69)
    BrushPoints(crate::preview::PointsRequest),
}

/// ชื่อคำสั่งทั้งหมด — ต้องตรงกับ `Commands` ใน `src/lib/ipc/types.ts` (มีเทสต์ตรวจ)
pub const COMMAND_NAMES: &[&str] = &[
    "get_capabilities",
    "get_library_summary",
    "preview_diagnostics",
    "export_diagnostics",
    "preview_import",
    "cancel_import_preview",
    "commit_import",
    "list_events",
    "set_event_archived",
    "set_events_archived",
    "set_event_kind",
    "set_edit_job_finished",
    "sync_source_availability",
    "get_event_root",
    "preview_event_root",
    "set_event_root",
    "clear_event_root",
    "remove_missing_photos",
    "get_event",
    "update_event",
    "rescan_event",
    "set_event_cover",
    "reveal_event_folder",
    "list_event_tags",
    "create_event_tag",
    "update_event_tag",
    "delete_event_tag",
    "set_events_tag",
    "query_photos",
    "prepare_face_query",
    "get_face_query",
    "run_face_search",
    "get_photo_details",
    "reveal_photo",
    "open_photo",
    "search_suggestions",
    "list_people",
    "get_person",
    "save_person",
    "set_person_archived",
    "list_person_faces",
    "set_person_cover",
    "list_home_people",
    "set_person_pinned",
    "record_person_view",
    "set_home_people_tab",
    "get_person_quick_view",
    "merge_persons",
    "preview_split_faces",
    "split_faces",
    "undo_operation",
    "list_operations",
    "list_groups",
    "create_group",
    "delete_group",
    "rename_group",
    "add_group_members",
    "remove_group_members",
    "create_manual_face",
    "assign_faces",
    "unassign_faces",
    "ignore_faces",
    "list_jobs",
    "get_job",
    "list_job_errors",
    "pause_job",
    "resume_job",
    "cancel_job",
    "retry_failed_items",
    "create_selection",
    "preview_export",
    "preview_person_export",
    "suggest_event_export",
    "preview_event_export",
    "start_export",
    "get_export_report",
    "reveal_export_destination",
    "save_photo_edit",
    "reset_photo_edit",
    "apply_photo_edits",
    "list_edit_presets",
    "set_favorite_preset",
    "get_auto_edit_status",
    "start_auto_edit",
    "save_edit_preset",
    "rename_edit_preset",
    "delete_edit_preset",
    "import_lightroom_preset",
    "ai_status",
    "ai_login",
    "ai_start",
    "ai_events",
    "ai_cancel",
    "ai_undo",
    "ai_generate",
    "ai_generate_info",
    "selection_photos",
    "list_watermarks",
    "add_watermark",
    "delete_watermark",
    "preview_shrink",
    "start_shrink",
    "get_shrink_report",
    "preview_legacy_import",
    "import_legacy_people",
    "get_setup_state",
    "dismiss_setup",
    "preview_relink",
    "commit_relink",
    "get_backup_status",
    "create_backup",
    "preview_restore",
    "stage_restore",
    "cancel_restore",
    "install_face_model",
    "analyze_faces",
    "get_review_overview",
    "get_review_faces",
    "reject_suggestions",
    "restore_suggestions",
    "preview_white_balance",
    "preview_auto_light",
    "close_loupe",
    "set_photo_flags",
    "get_cull_status",
    "start_cull_analysis",
    "preview_cull",
    "apply_cull",
    "clear_ai_picks",
    "suggest_composition",
    "get_subject_status",
    "install_subject_model",
    "prepare_subject",
    "prepare_faces",
    "prepare_removals",
    "brush_points",
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Availability {
    available: bool,
    reason: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Capabilities {
    app_version: &'static str,
    folder_watch: Availability,
    schema_version: i64,
    platform: &'static str,
    image_formats: &'static [&'static str],
    /// ไฟล์ RAW ที่อ่านได้ (นำเข้าเมื่อเลือกรวม RAW ตอนเพิ่มโฟลเดอร์)
    raw_formats: &'static [&'static str],
    face_analysis: ai::FaceAnalysisStatus,
    folder_picker: &'static str,
    library_path: String,
    cache_path: String,
}

fn ok<T: Serialize>(value: T) -> Result<Value> {
    serde_json::to_value(value).map_err(AppError::internal)
}

pub fn dispatch(app: &App, cmd: &str, args: Value) -> Result<Value> {
    let args = if args.is_null() { Value::Object(Default::default()) } else { args };
    let command: Command = serde_json::from_value(serde_json::json!({ "cmd": cmd, "args": args }))?;
    use Command::*;
    match command {
        GetCapabilities {} => ok(Capabilities {
            app_version: env!("CARGO_PKG_VERSION"),
            schema_version: db::latest_version(),
            platform: std::env::consts::OS,
            image_formats: media::SUPPORTED_EXTS,
            raw_formats: crate::raw::EXTS,
            face_analysis: ai::status(app)?,
            folder_watch: Availability {
                available: false,
                reason: "รุ่นนี้ยังไม่ติดตามรูปใหม่อัตโนมัติ กด “ตรวจรูปใหม่” ที่กิจกรรมเมื่อเพิ่มรูปในโฟลเดอร์",
            },
            folder_picker: app.folder_picker,
            library_path: app.db_path.to_string_lossy().into_owned(),
            cache_path: app.cache_dir.to_string_lossy().into_owned(),
        }),
        GetLibrarySummary {} => ok(catalog::library_summary(&app.db())?),
        PreviewDiagnostics {} => ok(diagnostics::preview(app)?),
        ExportDiagnostics(a) => ok(diagnostics::export(app, a)?),

        PreviewImport { path } => ok(import::preview(app, &path)?),
        CancelImportPreview { preview_id } => {
            import::cancel_preview(app, &preview_id);
            ok(())
        }
        CommitImport(a) => ok(import::commit(app, a)?),

        ListEvents { text, archived, kind } => ok(catalog::list_events(&app.db(), kind, text.as_deref(), archived)?),
        SetEventArchived { event_id, archived } => ok(catalog::set_event_archived(app, &event_id, archived)?),
        SetEventsArchived { event_ids, archived } => ok(catalog::set_events_archived(app, &event_ids, archived)?),
        SetEventKind { event_ids, kind } => ok(edit_jobs::set_kind(app, &event_ids, kind)?),
        SetEditJobFinished { event_id, finished } => ok(edit_jobs::set_finished(app, &event_id, finished)?),
        SyncSourceAvailability {} => ok(availability::sync(app)?),
        GetEventRoot {} => ok(event_root::get(app)?),
        PreviewEventRoot { path } => ok(event_root::preview(app, &path)?),
        SetEventRoot { path, skipped } => ok(event_root::set(app, &path, skipped)?),
        ClearEventRoot {} => ok(event_root::clear(app)?),
        RemoveMissingPhotos { event_id } => ok(catalog::remove_missing_photos(app, &event_id)?),
        GetEvent { event_id } => {
            review::ensure_matches(app)?;
            ok(catalog::get_event(&app.db(), &event_id)?)
        }
        UpdateEvent(a) => ok(catalog::update_event(app, a)?),
        RescanEvent { event_id } => ok(jobs::rescan_event(app, &event_id)?),
        SetEventCover { event_id, photo_id } => ok(catalog::set_event_cover(app, &event_id, &photo_id)?),
        RevealEventFolder { event_id } => {
            let folder = catalog::event_folder(&app.db(), &event_id)?;
            ok(platform::reveal(Path::new(&folder))?)
        }
        ListEventTags {} => ok(tags::list(&app.db())?),
        CreateEventTag { name, color } => ok(tags::create(app, &name, &color)?),
        UpdateEventTag { tag_id, name, color } => ok(tags::update(app, &tag_id, &name, &color)?),
        DeleteEventTag { tag_id } => ok(tags::delete(app, &tag_id)?),
        SetEventsTag { event_ids, tag_id, tagged } => ok(tags::set_events_tag(app, &event_ids, &tag_id, tagged)?),

        QueryPhotos(p) => {
            if p.include_suggested || p.face_search.is_some() {
                review::ensure_matches(app)?;
            }
            ok(catalog::query_photos(&app.db(), &p)?)
        }
        PrepareFaceQuery { path } => ok(crate::face_search::prepare(app, &path)?),
        GetFaceQuery { query_id } => ok(crate::face_search::get(app, &query_id)?),
        RunFaceSearch(args) => ok(crate::face_search::run(app, &args)?),
        GetPhotoDetails { photo_id } => ok(catalog::get_photo_details(app, &photo_id)?),
        RevealPhoto { photo_id } => {
            let path = catalog::photo_path(&app.db(), &photo_id)?;
            ok(platform::reveal(Path::new(&path))?)
        }
        OpenPhoto { photo_id } => {
            let path = catalog::photo_path(&app.db(), &photo_id)?;
            ok(platform::open(Path::new(&path))?)
        }
        SearchSuggestions { text, limit } => ok(catalog::suggestions(&app.db(), &text, limit)?),

        ListPeople(a) => {
            review::ensure_matches(app)?;
            ok(people::list(&app.db(), &a)?)
        }
        GetPerson { person_id } => {
            review::ensure_matches(app)?;
            ok(people::get(&app.db(), &person_id)?)
        }
        SavePerson(a) => ok(people::save(app, a)?),
        SetPersonArchived { person_id, archived } => ok(people::set_archived(app, &person_id, archived)?),
        ListPersonFaces { person_id } => ok(people::confirmed_faces(&app.db(), &person_id)?),
        SetPersonCover { person_id, face_id } => ok(people::set_cover(app, &person_id, &face_id)?),
        ListHomePeople { limit } => {
            review::ensure_matches(app)?;
            ok(people::home_people(&app.db(), limit)?)
        }
        SetPersonPinned { person_id, pinned } => ok(people::set_pinned(app, &person_id, pinned)?),
        RecordPersonView { person_id } => ok(people::record_view(app, &person_id)?),
        SetHomePeopleTab { tab } => ok(people::set_home_tab(app, &tab)?),
        GetPersonQuickView { person_id } => {
            review::ensure_matches(app)?;
            ok(people::quick_view(&app.db(), &person_id)?)
        }
        MergePersons { target_id, source_ids, request_id } => {
            ok(people::merge(app, &target_id, &source_ids, &request_id)?)
        }
        PreviewSplitFaces { person_id, photo_ids, destination_id } => {
            ok(split::preview(app, &person_id, &photo_ids, destination_id.as_deref())?)
        }
        SplitFaces(a) => ok(split::split(app, a)?),
        UndoOperation { operation_id } => ok(split::undo(app, &operation_id)?),
        ListOperations { limit, before, undoable_only } => {
            ok(history::list(&app.db(), limit.unwrap_or(50), before.as_deref(), undoable_only.unwrap_or(false))?)
        }
        ListGroups {} => ok(people::list_groups(&app.db())?),
        CreateGroup { name } => ok(people::create_group(app, &name)?),
        DeleteGroup { group_id } => ok(people::delete_group(app, &group_id)?),
        RenameGroup { group_id, name } => ok(people::rename_group(app, &group_id, &name)?),
        AddGroupMembers { group_id, person_ids } => ok(people::set_group_members(app, &group_id, &person_ids, true)?),
        RemoveGroupMembers { group_id, person_ids } => {
            ok(people::set_group_members(app, &group_id, &person_ids, false)?)
        }

        CreateManualFace(a) => ok(faces::create_manual(app, a)?),
        AssignFaces(a) => ok(faces::assign(app, a)?),
        UnassignFaces { face_ids } => ok(faces::unassign(app, &face_ids)?),
        IgnoreFaces { face_ids } => ok(faces::ignore(app, &face_ids)?),

        ListJobs { active_only, limit } => {
            ok(jobs::list(&app.db(), active_only.unwrap_or(false), limit.unwrap_or(100))?)
        }
        GetJob { job_id } => ok(jobs::get(&app.db(), &job_id)?),
        ListJobErrors { job_id } => ok(jobs::list_errors(&app.db(), &job_id)?),
        PauseJob { job_id } => ok(jobs::pause(app, &job_id)?),
        ResumeJob { job_id } => ok(jobs::resume(app, &job_id)?),
        CancelJob { job_id } => ok(jobs::cancel(app, &job_id)?),
        RetryFailedItems { job_id } => ok(jobs::retry_failed(app, &job_id)?),

        CreateSelection(p) => ok(catalog::create_selection(app, &p)?),
        PreviewExport { selection, destination, resize, watermark, folder, naming } => {
            let options = export::Options { sizing: resize, watermark, folder, naming };
            ok(export::preview(app, &selection, &destination, options)?)
        }
        PreviewPersonExport { person_ids, event_id, destination, resize, watermark, naming } => {
            let options = export::Options { sizing: resize, watermark, folder: naming::Folder::None, naming };
            ok(export::preview_people(app, &person_ids, event_id.as_deref(), &destination, options)?)
        }
        SavePhotoEdit { photo_id, settings } => ok(edit::save(app, &photo_id, settings)?),
        ResetPhotoEdit { photo_id } => ok(edit::reset(app, &photo_id)?),
        ApplyPhotoEdits { selection, settings, parts, from_photo_id } => {
            ok(edit::apply_many(app, &selection, &settings, parts, from_photo_id.as_deref())?)
        }
        ListEditPresets {} => ok(preset::list(&app.db())?),
        SetFavoritePreset { id } => ok(preset::set_favorite(app, id.as_deref())?),
        GetAutoEditStatus { event_id } => ok(crate::auto_edit::status(app, &event_id)?),
        StartAutoEdit { event_id } => ok(crate::auto_edit::start(app, &event_id)?),
        SaveEditPreset { name, adjust, masks } => ok(preset::save(app, &name, &adjust, &masks)?),
        RenameEditPreset { id, name } => ok(preset::rename(app, &id, &name)?),
        DeleteEditPreset { id } => ok(preset::delete(app, &id)?),
        ImportLightroomPreset { path } => ok(preset::import_lightroom(app, &path)?),
        AiStatus {} => ok(assistant::detect::detect_all()),
        AiLogin { provider } => ok(serde_json::json!({ "turnId": assistant::login::start(app, provider)? })),
        AiStart(args) => ok(serde_json::json!({ "turnId": assistant::start(app, args)? })),
        AiEvents { turn_id, after } => ok(assistant::events(app, &turn_id, after)?),
        AiCancel { turn_id } => ok(assistant::cancel(app, &turn_id)?),
        AiGenerate(args) => ok(serde_json::json!({ "turnId": assistant::generate::start(app, args)? })),
        SelectionPhotos { selection, limit } => {
            let rows = export::load_items(&app.db(), &selection)?;
            let items: Vec<_> = rows
                .iter()
                .take(limit.unwrap_or(60).clamp(1, 500))
                .map(|r| serde_json::json!({ "id": r.photo_id, "filename": r.filename }))
                .collect();
            ok(serde_json::json!({ "total": rows.len(), "items": items }))
        }
        AiGenerateInfo {} => ok(serde_json::json!({
            "outputRoot": assistant::generate::output_root().to_string_lossy(),
            "maxPhotos": assistant::generate::MAX_PHOTOS,
        })),
        AiUndo { turn_id } => {
            let restored = assistant::undo(app, &turn_id)?;
            app.notify(&["photos"]);
            ok(restored)
        }
        ListWatermarks {} => ok(watermark::list(&app.db())?),
        AddWatermark { path } => ok(watermark::add(app, &path)?),
        DeleteWatermark { id } => {
            watermark::delete(app, &id)?;
            ok(watermark::list(&app.db())?)
        }
        SuggestEventExport { job_id } => ok(event_export::suggest(app, &job_id)?),
        PreviewEventExport { job_id, photos, year_folder, folder_name, resize, naming } => {
            let options = export::Options { sizing: resize, naming, ..Default::default() };
            let request = event_export::Request { job_id, photos, year_folder, folder_name };
            ok(event_export::preview(app, request, options)?)
        }
        StartExport { plan_id, request_id } => ok(export::start(app, &plan_id, &request_id)?),
        GetExportReport { job_id } => ok(export::report(&app.db(), &job_id)?),
        PreviewShrink { selection, resize } => ok(shrink::preview(app, &selection, resize)?),
        StartShrink { plan_id, request_id } => ok(shrink::start(app, &plan_id, &request_id)?),
        GetShrinkReport { job_id } => ok(shrink::report(&app.db(), &job_id)?),
        RevealExportDestination { job_id } => {
            let folder = export::report(&app.db(), &job_id)?.output_folder;
            ok(platform::reveal(Path::new(&folder))?)
        }

        PreviewLegacyImport { path } => ok(legacy::dry_run(path.as_deref())?),
        ImportLegacyPeople { path, request_id } => ok(legacy::import_people(app, path.as_deref(), &request_id)?),
        GetSetupState {} => ok(setup::state(app)?),
        DismissSetup {} => ok(setup::dismiss(app)?),

        PreviewRelink { event_id, new_folder } => ok(relink::preview(app, &event_id, &new_folder)?),
        CommitRelink { event_id, new_folder, include_siblings } => {
            ok(relink::commit(app, &event_id, &new_folder, include_siblings)?)
        }

        GetBackupStatus {} => ok(backup::status(app)?),
        CreateBackup { destination } => ok(backup::create(app, &destination)?),
        PreviewRestore { path } => ok(backup::preview_restore(app, &path)?),
        StageRestore { path } => ok(backup::stage_restore(app, &path)?),
        CancelRestore {} => {
            backup::cancel_restore(app)?;
            ok(backup::status(app)?)
        }

        InstallFaceModel {} => ok(ai::install(app)?),
        AnalyzeFaces { event_id } => ok(serde_json::json!({ "jobIds": ai::analyze(app, event_id.as_deref())? })),
        GetReviewOverview { event_id } => ok(review::overview(app, event_id.as_deref())?),
        GetReviewFaces { kind, id, event_id, review_revision } => {
            ok(review::group_faces(app, &kind, &id, event_id.as_deref(), review_revision)?)
        }
        RejectSuggestions { face_ids, person_id } => {
            ok(serde_json::json!({ "dataRevision": review::reject(app, &face_ids, &person_id)? }))
        }
        RestoreSuggestions { face_ids, person_id } => {
            ok(serde_json::json!({ "dataRevision": review::restore(app, &face_ids, &person_id)? }))
        }
        PreviewWhiteBalance(r) => ok(crate::preview::white_balance(app, &r)?),
        PreviewAutoLight(r) => ok(crate::preview::auto(app, &r)?),
        CloseLoupe { photo_id } => {
            crate::preview::close_loupe(app, &photo_id);
            ok(())
        }
        SetPhotoFlags { selection, flag } => ok(crate::picks::set(app, &selection, flag)?),
        GetCullStatus { event_id } => ok(crate::cull::status(app, &event_id)?),
        StartCullAnalysis { event_id } => ok(crate::cull::analyze(app, &event_id)?),
        PreviewCull { event_id, level } => ok(crate::cull::preview(app, &event_id, level)?),
        ApplyCull { event_id, level, keep, drop } => ok(crate::cull::apply(app, &event_id, level, &keep, &drop)?),
        ClearAiPicks { event_id } => ok(serde_json::json!({ "cleared": crate::cull::clear(app, &event_id)? })),
        SuggestComposition(r) => ok(crate::preview::composition(app, &r)?),
        GetSubjectStatus {} => ok(crate::subject::status(app)?),
        InstallSubjectModel { fill, parts, sky, eyes } => ok(crate::subject::install(app, fill, parts, sky, eyes)?),
        PrepareSubject { photo_id, fill, from_raw, parts, sky } => {
            ok(crate::subject::prepare_photo(app, &photo_id, fill, from_raw, parts, sky)?)
        }
        PrepareFaces { photo_id, faces } => ok(crate::subject::prepare_faces(app, &photo_id, faces)?),
        PrepareRemovals { photo_id, from_raw, removals } => {
            ok(crate::subject::prepare_removals(app, &photo_id, from_raw, &removals)?)
        }
        BrushPoints(r) => ok(serde_json::json!({ "points": crate::preview::brush_points(app, &r)? })),
    }
}

/// ภาพสำหรับ `<img>`: `thumb/{photoId}`, `photo/{photoId}`, `face/{faceId}`, `draft/{previewId}/{draftId}`
pub fn asset(app: &App, request_path: &str) -> Result<Asset> {
    assets::resolve(app, request_path)
}

/// ภาพตัวอย่างสดของหน้าแต่งภาพหนึ่งเฟรม (DECISIONS ข้อ 30): พิกเซล RGBA — เปลือก Tauri ส่งเป็น bytes ผ่าน IPC
/// ส่วน dev bridge ส่งทาง HTTP · `args` แบบ [`crate::preview::Request`]
/// ช่องขยาย 100% ของหน้าแต่งภาพ (DECISIONS ข้อ 49): หัว 24 ไบต์ ([`crate::preview::Loupe::into_bytes`]) ตามด้วยพิกเซล RGBA
pub fn render_loupe(app: &App, args: Value) -> Result<Vec<u8>> {
    let req: crate::preview::LoupeRequest =
        serde_json::from_value(args).map_err(|e| AppError::invalid(format!("คำขอช่องขยายไม่ถูกต้อง: {e}")))?;
    Ok(crate::preview::loupe(app, &req)?.into_bytes())
}

pub fn render_preview(app: &App, args: Value) -> Result<Vec<u8>> {
    let req: crate::preview::Request =
        serde_json::from_value(args).map_err(|e| AppError::invalid(format!("คำขอภาพตัวอย่างไม่ถูกต้อง: {e}")))?;
    crate::preview::render(app, &req)
}
