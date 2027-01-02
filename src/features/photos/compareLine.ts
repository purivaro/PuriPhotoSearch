import type { Rect } from './geometry';

/** ส่วนของภาพที่เห็นบนพื้นที่แต่งภาพ (พิกเซลจากมุมซ้ายบนของพื้นที่) */
export type Seen = Rect;

/** ส่วนของภาพ `image` ที่อยู่ในพื้นที่ขนาด `area` — ขยายภาพจนล้นแล้วเส้นยังอยู่ในจอ */
export function seenPart(image: Rect, area: { w: number; h: number }): Seen {
  const x = Math.max(0, image.x);
  const y = Math.max(0, image.y);
  return { x, y, w: Math.max(0, Math.min(area.w, image.x + image.w) - x), h: Math.max(0, Math.min(area.h, image.y + image.h) - y) };
}

/** ลากเส้นไป `dx` พิกเซล → ตำแหน่งใหม่ 0–1 */
export function dragLine(at: number, dx: number, width: number): number {
  return width > 0 ? Math.min(1, Math.max(0, at + dx / width)) : at;
}

/** ส่วนทางขวาของกล่องภาพที่ต้องซ่อนจากภาพก่อนแต่ง (สัดส่วนของกล่อง) เมื่อเส้นอยู่ที่ `at` ของส่วนที่เห็น */
export function hiddenRight(image: Rect, seen: Seen, at: number): number {
  return image.w > 0 ? Math.min(1, Math.max(0, 1 - (seen.x + seen.w * at - image.x) / image.w)) : 1;
}
