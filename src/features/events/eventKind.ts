import type { EventKind, Id } from '@/lib/ipc/types';

/** คำเรียกและที่อยู่ของกิจกรรม กับงานแต่งภาพ (DECISIONS ข้อ 102) — หน้ารายละเอียด เมนู และกล่องยืนยันใช้ร่วมกัน ต่างกันที่คำ */
export const KIND: Record<EventKind, { noun: string; unit: string; list: string; removedList: string }> = {
  event: { noun: 'กิจกรรม', unit: 'กิจกรรม', list: '/events', removedList: '/events?removed=1' },
  edit: { noun: 'งานแต่งภาพ', unit: 'งาน', list: '/edit-jobs', removedList: '/edit-jobs?show=removed' },
};

export function eventPath(event: { id: Id; kind: EventKind }): string {
  return `${KIND[event.kind].list}/${event.id}`;
}
