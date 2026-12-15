import type { CoverFocus } from '@/lib/ipc/types';

/** สัดส่วน กว้าง÷สูง ของช่องภาพปกบนการ์ดกิจกรรม (ตรงกับ class `aspect-[16/9.5]`) */
export const CARD_COVER_ASPECT = 16 / 9.5;

/**
 * ค่า `object-position` ของภาพปกที่แสดงแบบเต็มช่อง (`object-fit: cover`) ให้ใบหน้าในรูปอยู่ในกรอบ
 *
 * ภาพที่สัดส่วนไม่ตรงกับช่องถูกตัดด้านเดียว (ภาพแนวตั้งในช่องแนวนอนถูกตัดบน-ล่าง) — เลื่อนภาพให้กึ่งกลางของ
 * ส่วนที่มีใบหน้ามาอยู่กลางช่อง ถ้าชนขอบภาพก็หยุดที่ขอบ · ไม่มีใบหน้า หรือภาพพอดีช่องอยู่แล้ว = undefined (กึ่งกลางตามเดิม)
 */
export function coverPosition(focus: CoverFocus | null | undefined, boxAspect: number): string | undefined {
  if (!focus || !(focus.aspect > 0) || !(boxAspect > 0)) return undefined;
  const wide = focus.aspect > boxAspect;
  // ส่วนของภาพ (ตามด้านที่ถูกตัด) ที่ช่องแสดงได้
  const visible = wide ? boxAspect / focus.aspect : focus.aspect / boxAspect;
  if (visible > 0.999) return undefined;
  const [start, size] = wide ? [focus.x, focus.w] : [focus.y, focus.h];
  const windowStart = Math.min(Math.max(start + size / 2 - visible / 2, 0), 1 - visible);
  const percent = Math.round((windowStart / (1 - visible)) * 1000) / 10;
  return wide ? `${percent}% 50%` : `50% ${percent}%`;
}
