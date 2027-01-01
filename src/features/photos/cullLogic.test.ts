import { describe, expect, it } from 'vitest';
import type { CullDecision } from '@/lib/ipc/types';
import { grouped, toggled, withChanges } from './cullLogic';

const decisions: CullDecision[] = [
  { photoId: 'a', flag: 'pick', reason: { kind: 'best' } },
  { photoId: 'b', flag: 'reject', reason: { kind: 'duplicate', of: 'a' } },
  { photoId: 'c', flag: 'reject', reason: { kind: 'blur' } },
];

describe('กดเปลี่ยนผลการคัดเอง', () => {
  it('เก็บเพิ่ม ไม่เอา และกดซ้ำเพื่อกลับ', () => {
    let changes = toggled(new Map(), 'b', false);
    expect(withChanges(decisions, changes)).toEqual({ keep: 2, changed: 1 });
    changes = toggled(changes, 'a', true);
    expect(withChanges(decisions, changes)).toEqual({ keep: 1, changed: 2 });
    changes = toggled(changes, 'b', false);
    expect([...changes]).toEqual([['a', false]]);
  });

  it('เปลี่ยนระดับแล้วรูปที่เปลี่ยนเองยังเป็นอย่างที่กดไว้', () => {
    const changes = toggled(new Map(), 'b', false);
    const looser = decisions.map((d) => ({ ...d, flag: 'pick' as const }));
    expect(withChanges(looser, changes).keep).toBe(3);
    // ระดับใหม่ AI เสนอให้เก็บเหมือนกัน กดอีกครั้ง = ไม่เอา
    expect(toggled(changes, 'b', true).get('b')).toBe(false);
  });
});

describe('จัดกลุ่มผลการคัดสำหรับแสดง', () => {
  it('รูปที่ตาหลับอยู่ในช่วงเดียวกับใบที่เก็บ พร้อมเหตุผล — ไม่มีรูปที่ไม่เอาหายจากหน้าต่าง', () => {
    const withEyes: CullDecision[] = [...decisions, { photoId: 'd', flag: 'reject', reason: { kind: 'eyes', of: 'a' } }];
    const { groups, blurry } = grouped(withEyes);
    expect(groups).toEqual([{ keep: 'a', others: [{ id: 'b', eyesShut: false }, { id: 'd', eyesShut: true }] }]);
    expect(blurry).toEqual(['c']);
    expect(groups.flatMap((g) => g.others).length + blurry.length).toBe(withEyes.filter((d) => d.flag === 'reject').length);
  });
});
