import { describe, expect, it } from 'vitest';
import type { CullDecision } from '@/lib/ipc/types';
import { columnsFor, grouped, setIndex, setsOf, toggled, withChanges } from './cullLogic';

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
  it('ใบที่ผู้ใช้เลือกไว้ก่อนเป็นตัวแทนของช่วง (ไม่อยู่ในผลของ AI) ไม่เรียกว่า AI แนะนำ', () => {
    const { groups } = grouped([{ photoId: 'x2', flag: 'reject', reason: { kind: 'duplicate', of: 'x1' } }]);
    expect(groups).toEqual([{ keep: 'x1', own: true, others: [{ id: 'x2', eyesShut: false }] }]);
    expect(setsOf({ groups, blurry: [] })[0]?.photos[0]).toMatchObject({ id: 'x1', ai: true, own: true });
  });
  it('รูปที่ตาหลับอยู่ในช่วงเดียวกับใบที่เก็บ พร้อมเหตุผล — ไม่มีรูปที่ไม่เอาหายจากหน้าต่าง', () => {
    const withEyes: CullDecision[] = [...decisions, { photoId: 'd', flag: 'reject', reason: { kind: 'eyes', of: 'a' } }];
    const { groups, blurry } = grouped(withEyes);
    expect(groups).toEqual([{ keep: 'a', own: false, others: [{ id: 'b', eyesShut: false }, { id: 'd', eyesShut: true }] }]);
    expect(blurry).toEqual(['c']);
    expect(groups.flatMap((g) => g.others).length + blurry.length).toBe(withEyes.filter((d) => d.flag === 'reject').length);
  });
});

describe('มุมมองเทียบทีละชุด', () => {
  const sets = setsOf(grouped([...decisions, { photoId: 'e', flag: 'pick', reason: { kind: 'best' } }, { photoId: 'f', flag: 'reject', reason: { kind: 'eyes', of: 'e' } }]));

  it('ใบที่ AI เก็บอยู่หน้าชุด และรูปที่เบลอเป็นชุดสุดท้าย — ไม่มีรูปที่ไม่เอาหาย', () => {
    expect(sets.map((s) => [s.kind, s.photos.map((p) => p.id)])).toEqual([
      ['similar', ['a', 'b']],
      ['similar', ['e', 'f']],
      ['blurry', ['c']],
    ]);
    expect(sets[0]?.photos[0]?.ai).toBe(true);
    expect(sets[1]?.photos[1]).toEqual({ id: 'f', ai: false, eyesShut: true });
  });

  it('เปลี่ยนระดับแล้วยังอยู่ที่ชุดของรูปเดิม หรือใกล้ตำแหน่งเดิมเมื่อชุดนั้นหายไป', () => {
    expect(setIndex(sets, 'f', 0)).toBe(1);
    expect(setIndex(sets, 'gone', 1)).toBe(1);
    expect(setIndex(sets, 'gone', 9)).toBe(2);
    expect(setIndex([], null, 3)).toBe(0);
  });

  it('รูปนอนเห็น 2 ใบ รูปตั้งเห็น 3 ใบบนจอทั่วไป จอกว้างเห็นเพิ่มได้ถึง 4', () => {
    expect(columnsFor(1360, 560, 1.5, 5)).toBe(2);
    expect(columnsFor(1360, 560, 2 / 3, 5)).toBe(3);
    expect(columnsFor(3300, 900, 2 / 3, 9)).toBe(4);
    expect(columnsFor(1360, 560, 2 / 3, 2)).toBe(2);
    expect(columnsFor(1360, 560, 1.5, 1)).toBe(1);
    expect(columnsFor(0, 0, 1.5, 3)).toBe(1);
  });
});
