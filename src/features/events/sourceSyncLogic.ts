import { formatCount } from '@/lib/format';
import type { SourceSync } from '@/lib/ipc/types';

export interface SyncNotice {
  kind: 'removed' | 'restored';
  title: string;
  description: string;
}

/**
 * ข้อความแจ้งผลของการตรวจโฟลเดอร์ (DECISIONS ข้อ 68): แอปนำกิจกรรมออก/กลับเองโดยผู้ใช้ไม่ได้สั่ง จึงต้องบอกทุกครั้งที่เกิด
 * และบอกทางย้อน — รอบที่ไม่มีอะไรเปลี่ยนไม่มีข้อความ
 */
export function syncNotices(result: SourceSync): SyncNotice[] {
  const notices: SyncNotice[] = [];
  const name = (list: SourceSync['removed']) => (list.length === 1 ? `“${list[0]?.title ?? ''}”` : `${formatCount(list.length)} กิจกรรม`);
  if (result.removed.length > 0) {
    notices.push({
      kind: 'removed',
      title: `นำ ${name(result.removed)} ออกจากคลังแล้ว`,
      description: 'โฟลเดอร์ถูกลบหรือย้ายไปแล้ว · ไม่มีไฟล์ใดถูกแตะ ชื่อบุคคลบนรูปยังอยู่ · นำกลับได้จาก “กิจกรรมที่นำออก”',
    });
  }
  if (result.restored.length > 0) {
    notices.push({
      kind: 'restored',
      title: `พบโฟลเดอร์ของ ${name(result.restored)} อีกครั้ง นำกลับเข้าคลังแล้ว`,
      description: 'รูป ชื่อบุคคล และป้ายเดิมกลับมาครบ',
    });
  }
  return notices;
}
