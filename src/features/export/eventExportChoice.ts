import type { EventExportPhotos, EventExportSuggestion, Id } from '@/lib/ipc/types';
import { parseNamingChoice, type NamingChoice } from './outputChoice';
import { parseResizeChoice, type ResizeChoice } from './resizeChoice';

/** ที่แก้ไว้ในหน้าต่างของงานหนึ่งแต่ยังไม่ได้ส่งออก (ไม่มี = ใช้ค่าที่แอปเสนอ) */
export interface EventExportDraft {
  photos?: EventExportPhotos;
  yearFolder?: string;
  folderName?: string;
}

/** ขนาดและชื่อไฟล์ใช้กับทุกงาน · ปลายทางและรูปที่เลือกเป็นของงานนั้น ล้างเมื่อเริ่มส่งออก (ครั้งต่อไปแอปเสนอที่เดิมให้เอง) */
export interface EventExportSettings {
  resize: ResizeChoice;
  naming: NamingChoice;
  drafts: Record<Id, EventExportDraft>;
}

export interface EventExportForm {
  photos: EventExportPhotos;
  yearFolder: string | null;
  folderName: string;
}

/** ค่าในฟอร์ม: ที่แก้ไว้ทับที่แอปเสนอ · ไม่มีรูปที่คัดไว้ = ทุกรูปที่ไม่ได้คัดออก */
export function eventExportForm(suggestion: EventExportSuggestion, draft: EventExportDraft | undefined): EventExportForm {
  return {
    photos: suggestion.picked === 0 ? 'not_rejected' : (draft?.photos ?? 'picked'),
    yearFolder: draft?.yearFolder ?? suggestion.yearFolder,
    folderName: draft?.folderName ?? suggestion.folderName,
  };
}

export function withDraft(settings: EventExportSettings, jobId: Id, patch: EventExportDraft | null): EventExportSettings {
  const { [jobId]: current, ...others } = settings.drafts;
  return { ...settings, drafts: patch ? { ...others, [jobId]: { ...current, ...patch } } : others };
}

function text(value: unknown): string | undefined {
  return typeof value === 'string' ? value : undefined;
}

export function parseEventExport(raw: string | null): EventExportSettings {
  let v: Record<string, unknown> = {};
  try {
    const parsed: unknown = JSON.parse(raw ?? 'null');
    if (parsed && typeof parsed === 'object') v = parsed as Record<string, unknown>;
  } catch {
    /* ค่าที่เก็บไว้อ่านไม่ได้: เริ่มจากค่าตั้งต้น */
  }
  const drafts: EventExportSettings['drafts'] = {};
  if (v.drafts && typeof v.drafts === 'object') {
    for (const [jobId, value] of Object.entries(v.drafts as Record<string, unknown>)) {
      const d = (value ?? {}) as Record<string, unknown>;
      drafts[jobId] = {
        photos: d.photos === 'picked' || d.photos === 'not_rejected' ? d.photos : undefined,
        yearFolder: text(d.yearFolder),
        folderName: text(d.folderName),
      };
    }
  }
  return { resize: parseResizeChoice(JSON.stringify(v.resize ?? null)), naming: parseNamingChoice(JSON.stringify(v.naming ?? null)), drafts };
}
