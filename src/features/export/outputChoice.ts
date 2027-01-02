import type { ExportFolder, ExportNaming, NameDateFormat, NamePart } from '@/lib/ipc/types';

/** โฟลเดอร์ใต้ปลายทางที่เลือกไว้ล่าสุด */
export interface FolderChoice {
  mode: ExportFolder['mode'];
  name: string;
  /** ชื่อที่ตั้งเองเป็นของงานนี้ (`sourceKey`) — งานอื่นเริ่มจากชื่อโฟลเดอร์ของงานนั้น ไม่เผลอใช้ชื่อของงานก่อน */
  nameFor: string;
}

export type NumberPart = { kind: 'number'; digits: number; start: string };
/** ส่วนของชื่อไฟล์ตามที่กรอก (เลขเริ่มเก็บเป็นข้อความ ช่องจึงไม่กระโดดระหว่างพิมพ์) */
export type PartChoice = Exclude<NamePart, { kind: 'number' }> | NumberPart;

export interface NamingChoice {
  /** false = ใช้ชื่อไฟล์เดิม (ส่วนที่ตั้งไว้ยังจำอยู่) */
  custom: boolean;
  parts: PartChoice[];
  separator: string;
  order: ExportNaming['order'];
}

export const DEFAULT_FOLDER_CHOICE: FolderChoice = { mode: 'none', name: '', nameFor: '' };
export const DEFAULT_NAMING_CHOICE: NamingChoice = {
  custom: false,
  parts: [{ kind: 'folder' }, { kind: 'number', digits: 3, start: '1' }],
  separator: '_',
  order: 'taken',
};

export const MAX_PARTS = 5;
export const PART_KINDS: { value: PartChoice['kind']; label: string }[] = [
  { value: 'text', label: 'ข้อความ' },
  { value: 'folder', label: 'ชื่อโฟลเดอร์งาน' },
  { value: 'date', label: 'วันที่ถ่าย' },
  { value: 'original', label: 'ชื่อไฟล์เดิม' },
  { value: 'number', label: 'เลขรัน' },
];
export const DATE_FORMATS: { value: NameDateFormat; label: string }[] = [
  { value: 'be_short', label: '700131 (พ.ศ.)' },
  { value: 'be_full', label: '25700131 (พ.ศ.)' },
  { value: 'ce_full', label: '20270131 (ค.ศ.)' },
  { value: 'ce_dash', label: '2027-01-31 (ค.ศ.)' },
];
export const DIGITS = [1, 2, 3, 4, 5].map((n) => ({ value: n, label: `${n} หลัก (${'1'.padStart(n, '0')})` }));
export const SEPARATORS: { value: string; label: string }[] = [
  { value: '_', label: 'ขีดล่าง _' },
  { value: '-', label: 'ขีดกลาง -' },
  { value: ' ', label: 'เว้นวรรค' },
  { value: '', label: 'ไม่คั่น' },
];

export function newPart(kind: PartChoice['kind']): PartChoice {
  switch (kind) {
    case 'text':
      return { kind, text: '' };
    case 'date':
      return { kind, format: 'be_short' };
    case 'number':
      return { kind, digits: 3, start: '1' };
    default:
      return { kind };
  }
}

/** ตัวแทนของงานที่กำลังส่งออก ใช้ผูกชื่อโฟลเดอร์ที่ตั้งเองกับงานนั้น */
export function sourceKey(sourceFolders: string[]): string {
  return sourceFolders.join('\n');
}

/** ชื่อที่แสดงในช่อง "ตั้งเอง" ของงานนี้ */
export function customFolderName(choice: FolderChoice, sourceFolders: string[]): string {
  return choice.nameFor === sourceKey(sourceFolders) ? choice.name : (sourceFolders[0] ?? '');
}

/** `sourceFolders` = undefined เมื่อยังไม่มีแผน (ยังไม่รู้ว่าเป็นงานไหน): ชื่อที่ตั้งเองรอแผนแรกก่อน */
export function toFolder(choice: FolderChoice, sourceFolders: string[] | undefined): { folder: ExportFolder } | { error: string } {
  if (choice.mode !== 'custom') return { folder: { mode: choice.mode } };
  if (!sourceFolders) return { folder: { mode: 'none' } };
  const name = customFolderName(choice, sourceFolders).trim();
  return name ? { folder: { mode: 'custom', name } } : { error: 'ใส่ชื่อโฟลเดอร์' };
}

export function toNaming(choice: NamingChoice, count: number): { naming: ExportNaming | null } | { error: string } {
  if (!choice.custom) return { naming: null };
  const parts: NamePart[] = [];
  for (const part of choice.parts) {
    if (part.kind === 'number') {
      const start = part.start.trim();
      if (!/^\d{1,6}$/.test(start)) return { error: 'ใส่เลขเริ่มต้นเป็นตัวเลข 0 ถึง 999999' };
      parts.push({ ...part, start: Number(start) });
    } else if (part.kind === 'text') {
      if (!part.text.trim()) return { error: 'ใส่ข้อความ หรือเอาส่วนข้อความออก' };
      parts.push(part);
    } else parts.push(part);
  }
  if (parts.length === 0) return { error: 'เพิ่มส่วนของชื่ออย่างน้อยหนึ่งส่วน' };
  if (count > 1 && !parts.some((p) => p.kind === 'number' || p.kind === 'original')) {
    return { error: 'เพิ่มเลขรันหรือชื่อไฟล์เดิม ไม่อย่างนั้นทุกไฟล์จะชื่อเดียวกัน' };
  }
  return { naming: { parts, separator: choice.separator, order: choice.order } };
}

function parse(raw: string | null): Record<string, unknown> | null {
  try {
    const v: unknown = JSON.parse(raw ?? 'null');
    return v && typeof v === 'object' ? (v as Record<string, unknown>) : null;
  } catch {
    return null;
  }
}

export function parseFolderChoice(raw: string | null): FolderChoice {
  const v = parse(raw);
  if (!v) return DEFAULT_FOLDER_CHOICE;
  return {
    mode: v.mode === 'source' || v.mode === 'custom' ? v.mode : 'none',
    name: typeof v.name === 'string' ? v.name : '',
    nameFor: typeof v.nameFor === 'string' ? v.nameFor : '',
  };
}

function parsePart(value: unknown): PartChoice | null {
  const v = (value ?? {}) as Record<string, unknown>;
  switch (v.kind) {
    case 'text':
      return { kind: 'text', text: typeof v.text === 'string' ? v.text : '' };
    case 'date':
      return { kind: 'date', format: DATE_FORMATS.find((f) => f.value === v.format)?.value ?? 'be_short' };
    case 'number':
      return { kind: 'number', digits: DIGITS.some((d) => d.value === v.digits) ? (v.digits as number) : 3, start: typeof v.start === 'string' ? v.start : '1' };
    case 'folder':
    case 'original':
      return { kind: v.kind };
    default:
      return null;
  }
}

export function parseNamingChoice(raw: string | null): NamingChoice {
  const v = parse(raw);
  const parts = Array.isArray(v?.parts) ? v.parts.map(parsePart).filter((p) => p !== null).slice(0, MAX_PARTS) : [];
  if (!v || parts.length === 0) return DEFAULT_NAMING_CHOICE;
  return {
    custom: v.custom === true,
    parts,
    separator: SEPARATORS.some((s) => s.value === v.separator) ? (v.separator as string) : '_',
    order: v.order === 'name' ? 'name' : 'taken',
  };
}
