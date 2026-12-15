// ตรรกะของตัวเลือกวันที่ (DateField): ค่าเป็น "YYYY-MM-DD" ปี ค.ศ. เสมอ หน้าจอแสดงและรับพิมพ์เป็นปี พ.ศ.
// คำนวณวันด้วย UTC ล้วน ๆ (ไม่มีเวลา ไม่มี timezone) — "วันนี้" เท่านั้นที่อ่านจากนาฬิกาของเครื่อง และอ่านเป็นวันท้องถิ่น

export const TH_MONTHS = ['มกราคม', 'กุมภาพันธ์', 'มีนาคม', 'เมษายน', 'พฤษภาคม', 'มิถุนายน', 'กรกฎาคม', 'สิงหาคม', 'กันยายน', 'ตุลาคม', 'พฤศจิกายน', 'ธันวาคม'];
export const TH_MONTHS_ABBR = ['ม.ค.', 'ก.พ.', 'มี.ค.', 'เม.ย.', 'พ.ค.', 'มิ.ย.', 'ก.ค.', 'ส.ค.', 'ก.ย.', 'ต.ค.', 'พ.ย.', 'ธ.ค.'];
export const TH_WEEKDAYS = ['อาทิตย์', 'จันทร์', 'อังคาร', 'พุธ', 'พฤหัสบดี', 'ศุกร์', 'เสาร์'];
export const TH_WEEKDAYS_ABBR = ['อา', 'จ', 'อ', 'พ', 'พฤ', 'ศ', 'ส'];

const BE = 543;
const pad = (n: number, width = 2) => String(n).padStart(width, '0');

export interface DateParts {
  y: number;
  m: number;
  d: number;
}

/** วันที่มีจริงเท่านั้น (ไม่มี 31 ก.พ.) — ปี ค.ศ. 1–9999 */
export function toIso(y: number, m: number, d: number): string | null {
  if (!Number.isInteger(y) || !Number.isInteger(m) || !Number.isInteger(d) || y < 1 || y > 9999) return null;
  const date = new Date(Date.UTC(2000, m - 1, d));
  date.setUTCFullYear(y);
  if (date.getUTCFullYear() !== y || date.getUTCMonth() !== m - 1 || date.getUTCDate() !== d) return null;
  return `${pad(y, 4)}-${pad(m)}-${pad(d)}`;
}

export function parts(iso: string): DateParts | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (!match) return null;
  const [y, m, d] = [Number(match[1]), Number(match[2]), Number(match[3])];
  return toIso(y, m, d) ? { y, m, d } : null;
}

/** วันนี้ตามนาฬิกาของเครื่อง (วันท้องถิ่น — ไม่ใช้ toISOString ซึ่งเป็นเวลา UTC และยังเป็นเมื่อวานช่วง 00:00–07:00 ของไทย) */
export function todayIso(now: Date = new Date()): string {
  return `${pad(now.getFullYear(), 4)}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

export function weekday(iso: string): number {
  const p = parts(iso);
  return p ? new Date(Date.UTC(p.y, p.m - 1, p.d)).getUTCDay() : 0;
}

export function addDays(iso: string, days: number): string {
  const p = parts(iso);
  if (!p) return iso;
  const date = new Date(Date.UTC(p.y, p.m - 1, p.d + days));
  return toIso(date.getUTCFullYear(), date.getUTCMonth() + 1, date.getUTCDate()) ?? iso;
}

export function daysInMonth(y: number, m: number): number {
  return new Date(Date.UTC(y, m, 0)).getUTCDate();
}

/** เลื่อนเดือน: วันที่เกินจำนวนวันของเดือนปลายทางถูกปัดลงเป็นวันสุดท้าย (31 ม.ค. + 1 เดือน = 28/29 ก.พ.) */
export function addMonths(iso: string, months: number): string {
  const p = parts(iso);
  if (!p) return iso;
  const index = p.y * 12 + (p.m - 1) + months;
  const y = Math.floor(index / 12);
  const m = (index % 12) + 1;
  return toIso(y, m, Math.min(p.d, daysInMonth(y, m))) ?? iso;
}

/** "2026-11-15" → "15/11/2569" (รูปที่พิมพ์แก้ในช่อง) */
export function formatEditable(iso: string): string {
  const p = parts(iso);
  return p ? `${pad(p.d)}/${pad(p.m)}/${p.y + BE}` : '';
}

/** "2026-11-28" → "เสาร์ 28 พ.ย. 2569" */
export function formatWithWeekday(iso: string): string {
  const p = parts(iso);
  return p ? `${TH_WEEKDAYS[weekday(iso)]} ${p.d} ${TH_MONTHS_ABBR[p.m - 1]} ${p.y + BE}` : '';
}

/** ปีที่พิมพ์: สองหลัก = พ.ศ. 25xx · ตั้งแต่ 2400 ขึ้นไป = พ.ศ. · ต่ำกว่านั้น = ค.ศ. */
function typedYear(text: string): number | null {
  const n = Number(text);
  if (text.length === 2) return 2500 + n - BE;
  if (text.length !== 4) return null;
  return n >= 2400 ? n - BE : n;
}

/**
 * วันที่ที่ผู้ใช้พิมพ์ → "YYYY-MM-DD" (ค.ศ.) หรือ null เมื่ออ่านไม่ได้/ไม่มีวันนั้นจริง
 * รับ: 15/11/2569 · 15-11-2569 · 15.11.2569 · 15 11 2569 · 15/11/69 · 15/11/2026 · 2026-11-15 · 2569-11-15 · 15112569
 */
export function parseTyped(input: string): string | null {
  // เลขไทย (๑๕/๑๑/๒๕๖๙) อ่านเหมือนเลขอารบิก
  const text = input.trim().replace(/[๐-๙]/g, (digit) => String(digit.charCodeAt(0) - 0x0e50));
  const build = (year: string, month: string, day: string) => {
    const y = typedYear(year);
    return y === null ? null : toIso(y, Number(month), Number(day));
  };
  const ymd = /^(\d{4})[-/.](\d{1,2})[-/.](\d{1,2})$/.exec(text);
  if (ymd) return build(ymd[1]!, ymd[2]!, ymd[3]!);
  const dmy = /^(\d{1,2})[-/.\s]+(\d{1,2})[-/.\s]+(\d{2}|\d{4})$/.exec(text) ?? /^(\d{2})(\d{2})(\d{4})$/.exec(text);
  return dmy ? build(dmy[3]!, dmy[2]!, dmy[1]!) : null;
}

export function inRange(iso: string, min?: string | null, max?: string | null): boolean {
  return (!min || iso >= min) && (!max || iso <= max);
}

export interface GridDay {
  iso: string;
  day: number;
  /** อยู่ในเดือนที่แสดง (วันของเดือนก่อน/ถัดไปที่เติมให้เต็มแถวจะเป็น false) */
  inMonth: boolean;
}

/** ตารางของเดือน: 6 แถว × 7 วัน เริ่มวันอาทิตย์ (ความสูงคงที่ทุกเดือน แผงไม่กระโดด) */
export function monthGrid(y: number, m: number): GridDay[] {
  const first = toIso(y, m, 1);
  if (!first) return [];
  const start = addDays(first, -weekday(first));
  return Array.from({ length: 42 }, (_, i) => {
    const iso = addDays(start, i);
    const p = parts(iso)!;
    return { iso, day: p.d, inMonth: p.m === m && p.y === y };
  });
}

export interface DateRange {
  from: string;
  to: string;
}

/** ทั้งเดือนของ "วันนี้" เลื่อนไป `offset` เดือน (0 = เดือนนี้ · -1 = เดือนที่แล้ว) */
export function monthRange(today: string, offset = 0): DateRange {
  const p = parts(addMonths(`${today.slice(0, 7)}-01`, offset))!;
  return { from: toIso(p.y, p.m, 1)!, to: toIso(p.y, p.m, daysInMonth(p.y, p.m))! };
}

/** ทั้งปีปฏิทินของ "วันนี้" เลื่อนไป `offset` ปี (ปี พ.ศ. กับ ค.ศ. เริ่ม 1 ม.ค. เหมือนกัน) */
export function yearRange(today: string, offset = 0): DateRange {
  const y = Number(today.slice(0, 4)) + offset;
  return { from: toIso(y, 1, 1)!, to: toIso(y, 12, 31)! };
}
