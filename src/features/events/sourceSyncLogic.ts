import { formatCount } from '@/lib/format';
import type { EventKind, SourceSync } from '@/lib/ipc/types';
import { eventPath, KIND } from './eventKind';

export interface SyncNotice {
  kind: 'added' | 'removed' | 'restored';
  title: string;
  description?: string;
  /** หน้าที่ดูของเหล่านี้ได้ */
  to: string;
}

/**
 * ข้อความแจ้งผลของการตรวจโฟลเดอร์ (DECISIONS ข้อ 68): แอปนำกิจกรรมออก/กลับเองโดยผู้ใช้ไม่ได้สั่ง จึงต้องบอกทุกครั้งที่เกิด
 * และบอกทางย้อน — รอบที่ไม่มีอะไรเปลี่ยนไม่มีข้อความ
 */
export function syncNotices(result: SourceSync): SyncNotice[] {
  const notices: SyncNotice[] = [];
  const [first] = result.added;
  if (first) {
    const one = result.added.length === 1;
    notices.push({
      kind: 'added',
      title: one ? `เพิ่มกิจกรรม “${first.title}” แล้ว` : `เพิ่ม ${formatCount(result.added.length)} กิจกรรมแล้ว`,
      to: one ? eventPath({ id: first.eventId, kind: first.kind }) : '/events?sort=added',
    });
  }
  for (const kind of ['event', 'edit'] as const satisfies EventKind[]) {
    const { unit, removedList, list } = KIND[kind];
    const removed = result.removed.filter((event) => event.kind === kind);
    const restored = result.restored.filter((event) => event.kind === kind);
    const name = (events: SourceSync['removed']) => (events.length === 1 ? `“${events[0]?.title ?? ''}”` : `${formatCount(events.length)} ${unit}`);
    if (removed.length > 0) {
      notices.push({
        kind: 'removed',
        title: `นำ ${name(removed)} ออกจากคลังแล้ว`,
        description:
          kind === 'event'
            ? 'โฟลเดอร์ถูกลบหรือย้ายไปแล้ว · ไม่มีไฟล์ใดถูกแตะ ชื่อบุคคลบนรูปยังอยู่ · นำกลับได้จาก “กิจกรรมที่นำออก”'
            : 'โฟลเดอร์ของงานแต่งภาพถูกลบหรือย้ายไปแล้ว · กิจกรรมที่ส่งออกไว้ไม่เปลี่ยน',
        to: removedList,
      });
    }
    if (restored.length > 0) {
      notices.push({
        kind: 'restored',
        title: `พบโฟลเดอร์ของ ${name(restored)} อีกครั้ง นำกลับเข้าคลังแล้ว`,
        description: kind === 'event' ? 'รูป ชื่อบุคคล และป้ายเดิมกลับมาครบ' : 'การคัดและการแต่งเดิมกลับมาครบ',
        to: list,
      });
    }
  }
  return notices;
}
