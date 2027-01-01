import type { Id } from '@/lib/ipc/types';

/**
 * ตำแหน่งของรูปที่ดูอยู่ — รูปนั้นหลุดจากรายการไปแล้ว (เช่นกด X ขณะกรอง "เลือกไว้") ให้อยู่ตำแหน่งเดิม
 * ซึ่งคือรูปถัดไปของรูปที่หลุด ไม่กลับไปรูปแรก
 */
export function currentIndex(ids: readonly Id[], id: Id | null, last: number): number {
  const found = id === null ? -1 : ids.indexOf(id);
  return found >= 0 ? found : Math.max(0, Math.min(last, ids.length - 1));
}

/** แถวภาพย่อใต้ภาพใหญ่: ความกว้างของภาพ และระยะของแต่ละช่อง (รวมช่องว่าง) */
export const FILM_ITEM = 88;
export const FILM_PITCH = 96;

/** ช่องที่ต้องสร้าง [จาก, ถึง) สำหรับส่วนที่เห็น เผื่อข้างละ 6 ช่องให้เลื่อนแล้วไม่เห็นที่ว่าง */
export function filmRange(left: number, width: number, count: number): [number, number] {
  const from = Math.max(0, Math.floor(left / FILM_PITCH) - 6);
  return [Math.min(from, count), Math.min(count, Math.ceil((left + width) / FILM_PITCH) + 6)];
}
