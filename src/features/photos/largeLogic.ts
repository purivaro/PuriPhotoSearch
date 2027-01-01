import type { Id } from '@/lib/ipc/types';

/**
 * ตำแหน่งของรูปที่ดูอยู่ — รูปนั้นหลุดจากรายการไปแล้ว (เช่นกด X ขณะกรอง "เลือกไว้") ให้อยู่ตำแหน่งเดิม
 * ซึ่งคือรูปถัดไปของรูปที่หลุด ไม่กลับไปรูปแรก
 */
export function currentIndex(ids: readonly Id[], id: Id | null, last: number): number {
  const found = id === null ? -1 : ids.indexOf(id);
  return found >= 0 ? found : Math.max(0, Math.min(last, ids.length - 1));
}
