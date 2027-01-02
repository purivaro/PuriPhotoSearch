import type { EventSummary } from '@/lib/ipc/types';

export type EventSort = 'event_date' | 'added' | 'title';

export function sortEvents(events: EventSummary[], sort: EventSort): EventSummary[] {
  const list = [...events];
  // ตัวตัดสินสุดท้ายเป็น ID เสมอ งานไม่ทราบวันที่จึงมีตำแหน่งแน่นอน (ท้ายรายการ)
  const byId = (a: EventSummary, b: EventSummary) => a.id.localeCompare(b.id);
  if (sort === 'title') return list.sort((a, b) => a.title.localeCompare(b.title, 'th') || byId(a, b));
  if (sort === 'added') return list.sort((a, b) => b.createdAt.localeCompare(a.createdAt) || byId(a, b));
  return list.sort((a, b) => {
    if (a.eventDate && b.eventDate) return b.eventDate.localeCompare(a.eventDate) || byId(a, b);
    if (a.eventDate) return -1;
    if (b.eventDate) return 1;
    return b.createdAt.localeCompare(a.createdAt) || byId(a, b);
  });
}
