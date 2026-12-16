import type { CoverFocus } from '@/lib/ipc/types';

/** สัดส่วน กว้าง÷สูง ของช่องภาพปกบนการ์ดกิจกรรม (ตรงกับ class `aspect-[16/9.5]`) */
export const CARD_COVER_ASPECT = 16 / 9.5;

/**
 * ค่า `object-position` ของภาพปกที่แสดงแบบเต็มช่อง (`object-fit: cover`) ให้ใบหน้าในรูปอยู่ในกรอบ
 *
 * ภาพที่สัดส่วนไม่ตรงกับช่องถูกตัดด้านเดียว (ภาพแนวตั้งในช่องแนวนอนถูกตัดบน-ล่าง) — เลื่อนภาพตามส่วนที่มีใบหน้า ถ้าชนขอบภาพก็หยุดที่ขอบ ·
 * ไม่มีใบหน้า หรือภาพพอดีช่องอยู่แล้ว = undefined (กึ่งกลางตามเดิม)
 *
 * - **ตัดบน-ล่าง: กฎสามส่วน** — กึ่งกลางของส่วนที่มีใบหน้า (ราวระดับตา เพราะส่วนนั้นเผื่อศีรษะด้านบนไว้แล้ว) อยู่ที่เส้นหนึ่งในสามจากบนของช่อง
 *   ไม่ใช่กลางช่อง · แต่ไม่เลื่อนจนขอบบนของส่วนนั้น (ศีรษะ) หลุดช่อง · ส่วนที่มีใบหน้าสูงกว่าช่อง = จัดกึ่งกลางของส่วนนั้น (เห็นไม่ครบอยู่แล้ว)
 * - **ตัดซ้าย-ขวา:** กึ่งกลางของส่วนที่มีใบหน้าอยู่กลางช่อง (กฎสามส่วนแนวนอนต้องรู้ว่าคนหันไปทางไหน)
 */
export function coverPosition(focus: CoverFocus | null | undefined, boxAspect: number): string | undefined {
  if (!focus || !(focus.aspect > 0) || !(boxAspect > 0)) return undefined;
  const wide = focus.aspect > boxAspect;
  // ส่วนของภาพ (ตามด้านที่ถูกตัด) ที่ช่องแสดงได้
  const visible = wide ? boxAspect / focus.aspect : focus.aspect / boxAspect;
  if (visible > 0.999) return undefined;
  const [start, size] = wide ? [focus.x, focus.w] : [focus.y, focus.h];
  const centre = start + size / 2;
  const wanted = wide || size >= visible ? centre - visible / 2 : Math.min(centre - visible / 3, start);
  const windowStart = Math.min(Math.max(wanted, 0), 1 - visible);
  const percent = Math.round((windowStart / (1 - visible)) * 1000) / 10;
  return wide ? `${percent}% 50%` : `50% ${percent}%`;
}
