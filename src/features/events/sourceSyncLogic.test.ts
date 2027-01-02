import { describe, expect, it } from 'vitest';
import { syncNotices } from './sourceSyncLogic';

const event = (title: string) => ({ eventId: title, title, kind: 'event' as const });
const job = (title: string) => ({ ...event(title), kind: 'edit' as const });

describe('syncNotices', () => {
  it('รอบที่ไม่มีอะไรเปลี่ยน ไม่แจ้งอะไร (กิจกรรมที่ไดรฟ์ไม่ได้ต่อไม่ใช่เรื่องที่ต้องแจ้ง)', () => {
    expect(syncNotices({ added: [], removed: [], restored: [], unavailableCount: 3 })).toEqual([]);
  });

  it('กิจกรรมเดียว: บอกชื่อ · หลายกิจกรรม: บอกจำนวน — และบอกทางนำกลับเสมอ', () => {
    const [one] = syncNotices({ added: [], removed: [event('งานบุญ')], restored: [], unavailableCount: 0 });
    expect(one?.kind).toBe('removed');
    expect(one?.title).toContain('“งานบุญ”');
    expect(one?.description).toContain('กิจกรรมที่นำออก');
    const many = Array.from({ length: 203 }, (_, i) => event(`งาน ${i}`));
    expect(syncNotices({ added: [], removed: many, restored: [], unavailableCount: 0 })[0]?.title).toContain('203 กิจกรรม');
  });

  it('กิจกรรมที่เข้าคลังเอง: งานเดียวพาไปเปิดงานนั้น หลายงานพาไปรายการที่เพิ่งเพิ่ม', () => {
    const added = (...titles: string[]) => syncNotices({ added: titles.map(event), removed: [], restored: [], unavailableCount: 0 })[0];
    expect(added('ตักบาตร')).toEqual({ kind: 'added', title: 'เพิ่มกิจกรรม “ตักบาตร” แล้ว', to: '/events/ตักบาตร' });
    expect(added('ก', 'ข')).toEqual({ kind: 'added', title: 'เพิ่ม 2 กิจกรรมแล้ว', to: '/events?sort=added' });
  });

  it('นำออกและนำกลับในรอบเดียวกัน: แจ้งแยกกัน', () => {
    const notices = syncNotices({ added: [], removed: [event('ก')], restored: [event('ข'), event('ค')], unavailableCount: 0 });
    expect(notices.map((n) => n.kind)).toEqual(['removed', 'restored']);
    expect(notices[1]?.title).toContain('2 กิจกรรม');
  });

  it('งานแต่งภาพแยกจากกิจกรรม และพาไปรายการของตัวเอง', () => {
    const notices = syncNotices({ added: [], removed: [event('งานบุญ'), job('700101'), job('700102')], restored: [], unavailableCount: 0 });
    expect(notices.map((n) => n.title)).toEqual(['นำ “งานบุญ” ออกจากคลังแล้ว', 'นำ 2 งาน ออกจากคลังแล้ว']);
    expect(notices.map((n) => n.to)).toEqual(['/events?removed=1', '/edit-jobs?show=removed']);
  });
});
