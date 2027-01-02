import type { ExportSizing } from '@/lib/ipc/types';

export type ResizePreset = 'original' | '2048' | '1600' | '1080' | 'custom';

/** ตัวเลือกขนาดของสำเนาตามที่ผู้ใช้กรอก (เก็บค่าที่กรอกไว้แม้ยังไม่ถูกต้อง เพื่อไม่ให้ช่องกระโดด) */
export interface ResizeChoice {
  preset: ResizePreset;
  /** คุณภาพ JPEG (ไม่ใช้เมื่อจำกัดขนาดไฟล์ — แอปปรับให้เอง) */
  quality: number;
  /** ด้านยาวที่กำหนดเอง (px) */
  customPx: string;
  /** จำกัดขนาดไฟล์ต่อรูป ใช้คู่กับความละเอียดได้ */
  limit: boolean;
  maxValue: string;
  maxUnit: 'MB' | 'KB';
}

export const DEFAULT_RESIZE_CHOICE: ResizeChoice = { preset: 'original', quality: 90, customPx: '1280', limit: false, maxValue: '1', maxUnit: 'MB' };

export const PRESETS: { value: ResizePreset; label: string }[] = [
  { value: 'original', label: 'เท่าต้นฉบับ (ไม่ย่อ)' },
  { value: '2048', label: 'ด้านยาว 2048 px — โพสต์ ดูบนจอคอม' },
  { value: '1600', label: 'ด้านยาว 1600 px — ส่งทาง LINE' },
  { value: '1080', label: 'ด้านยาว 1080 px — ดูบนมือถือ' },
  { value: 'custom', label: 'กำหนดด้านยาวเอง…' },
];

/** ค่าตั้งต้นของแอป (Rust: media::EXPORT_QUALITY) — ต่ำกว่านี้ รูปที่ไม่ต้องย่อก็บันทึกใหม่ให้ไฟล์เล็กลง */
export const QUALITY_DEFAULT = 90;

export const QUALITIES: { value: number; label: string }[] = [
  { value: 100, label: '100 — สูงสุด' },
  { value: 95, label: '95 — สูงมาก' },
  { value: 90, label: '90 — แนะนำ' },
  { value: 80, label: '80 — เล็กลง 30%' },
  { value: 70, label: '70 — เล็กลง 45%' },
  { value: 60, label: '60 — เล็กลงครึ่งหนึ่ง' },
];

// ช่วงเดียวกับที่ Rust ตรวจ (export::Resize::validate) · KB/MB ฐาน 1024 ตรงกับ formatBytes
export const PX_MIN = 320;
export const PX_MAX = 10_000;
export const BYTES_MIN = 50 * 1024;
export const BYTES_MAX = 100 * 1024 * 1024;

/** ตัวเลือกที่ใช้ได้และขั้นต่ำของแต่ละงาน (ส่งออกสำเนา / ย่อไฟล์ต้นฉบับ) */
export interface ResizeOptions {
  presets: { value: ResizePreset; label: string }[];
  pxMin: number;
  bytesMin: number;
  /** เลือกคุณภาพ JPEG ได้ */
  quality?: boolean;
  /** ต้องย่ออย่างน้อยหนึ่งทาง: ความละเอียดเดิมใช้ได้เมื่อจำกัดขนาดไฟล์เท่านั้น */
  mustShrink?: boolean;
}

export const EXPORT_OPTIONS: ResizeOptions = { presets: PRESETS, pxMin: PX_MIN, bytesMin: BYTES_MIN, quality: true };

// ย่อไฟล์ต้นฉบับ: ไม่ต่ำกว่าภาพที่ตัววิเคราะห์ใบหน้าใช้ (Rust: shrink::MIN_EDGE / MIN_BYTES)
export const SHRINK_OPTIONS: ResizeOptions = {
  presets: [
    { value: '2048', label: 'ด้านยาว 2048 px — คมชัด ดูเต็มจอคอมได้ (แนะนำ)' },
    { value: '1600', label: 'ด้านยาว 1600 px — ประหยัดพื้นที่มากขึ้น' },
    { value: 'custom', label: 'กำหนดด้านยาวเอง (อย่างน้อย 1280 px)…' },
    { value: 'original', label: 'ความละเอียดเดิม — จำกัดแค่ขนาดไฟล์' },
  ],
  pxMin: 1280,
  bytesMin: 300 * 1024,
  mustShrink: true,
};

export const DEFAULT_SHRINK_CHOICE: ResizeChoice = { preset: '2048', quality: 90, customPx: '1600', limit: false, maxValue: '1', maxUnit: 'MB' };

/** แปลงตัวเลือกเป็นคำสั่งที่ส่งให้ Rust; ค่าที่กรอกไม่ถูกต้องคืนข้อความบอกผู้ใช้แทน */
export function toResize(choice: ResizeChoice, options: ResizeOptions = EXPORT_OPTIONS): { resize: ExportSizing } | { error: string; field?: 'px' | 'limit' } {
  if (!options.presets.some((p) => p.value === choice.preset)) return { error: 'เลือกขนาดที่จะย่อ' };
  let extra: { quality?: number; maxBytes?: number } = {};
  if (choice.limit) {
    const value = Number(choice.maxValue.trim().replace(',', '.'));
    const maxBytes = Math.round(value * (choice.maxUnit === 'MB' ? 1024 * 1024 : 1024));
    if (!choice.maxValue.trim() || !Number.isFinite(value) || maxBytes < options.bytesMin || maxBytes > BYTES_MAX) {
      return { error: `ใส่ขนาดไฟล์ระหว่าง ${options.bytesMin / 1024} KB ถึง 100 MB`, field: 'limit' };
    }
    extra = { maxBytes };
  } else if (options.quality && choice.quality !== QUALITY_DEFAULT) {
    extra = { quality: choice.quality };
  }
  if (choice.preset === 'original') {
    if (options.mustShrink && !choice.limit) return { error: 'ความละเอียดเดิมต้องจำกัดขนาดไฟล์ด้วย' };
    return { resize: { mode: 'original', ...extra } };
  }
  const px = Number(choice.preset === 'custom' ? choice.customPx.trim() : choice.preset);
  if (!Number.isInteger(px) || px < options.pxMin || px > PX_MAX) {
    return { error: `ใส่ด้านยาวเป็นจำนวนเต็มระหว่าง ${options.pxMin.toLocaleString('th-TH')} ถึง ${PX_MAX.toLocaleString('th-TH')} px`, field: 'px' };
  }
  return { resize: { mode: 'long_edge', px, ...extra } };
}

/** อ่านค่าที่เคยเก็บไว้ ถ้าเสียหรือไม่ครบใช้ค่าเริ่มต้น */
export function parseResizeChoice(raw: string | null, fallback = DEFAULT_RESIZE_CHOICE, options = EXPORT_OPTIONS): ResizeChoice {
  if (!raw) return fallback;
  try {
    const v = JSON.parse(raw) as Partial<Omit<ResizeChoice, 'preset'>> & { preset?: string };
    // ก่อนที่ความละเอียดกับขนาดไฟล์จะตั้งพร้อมกันได้: 'max' = จำกัดขนาดไฟล์อย่างเดียว
    const preset = v.preset === 'max' ? 'original' : v.preset;
    return {
      preset: options.presets.find((p) => p.value === preset)?.value ?? fallback.preset,
      quality: QUALITIES.some((q) => q.value === v.quality) ? (v.quality as number) : fallback.quality,
      customPx: typeof v.customPx === 'string' ? v.customPx : fallback.customPx,
      limit: v.preset === 'max' || v.limit === true,
      maxValue: typeof v.maxValue === 'string' ? v.maxValue : fallback.maxValue,
      maxUnit: v.maxUnit === 'KB' ? 'KB' : 'MB',
    };
  } catch {
    return fallback;
  }
}
