import { describe, expect, it } from 'vitest';
import { syncNotices } from './sourceSyncLogic';

const event = (title: string) => ({ eventId: title, title });

describe('syncNotices', () => {
  it('รอบที่ไม่มีอะไรเปลี่ยน ไม่แจ้งอะไร (กิจกรรมที่ไดรฟ์ไม่ได้ต่อไม่ใช่เรื่องที่ต้องแจ้ง)', () => {
    expect(syncNotices({ removed: [], restored: [], unavailableCount: 3 })).toEqual([]);
  });

  it('กิจกรรมเดียว: บอกชื่อ · หลายกิจกรรม: บอกจำนวน — และบอกทางนำกลับเสมอ', () => {
    const [one] = syncNotices({ removed: [event('งานบุญ')], restored: [], unavailableCount: 0 });
    expect(one?.kind).toBe('removed');
    expect(one?.title).toContain('“งานบุญ”');
    expect(one?.description).toContain('กิจกรรมที่นำออก');
    const many = Array.from({ length: 203 }, (_, i) => event(`งาน ${i}`));
    expect(syncNotices({ removed: many, restored: [], unavailableCount: 0 })[0]?.title).toContain('203 กิจกรรม');
  });

  it('นำออกและนำกลับในรอบเดียวกัน: แจ้งแยกกัน', () => {
    const notices = syncNotices({ removed: [event('ก')], restored: [event('ข'), event('ค')], unavailableCount: 0 });
    expect(notices.map((n) => n.kind)).toEqual(['removed', 'restored']);
    expect(notices[1]?.title).toContain('2 กิจกรรม');
  });
});
