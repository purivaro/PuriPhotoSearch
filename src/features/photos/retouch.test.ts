import { describe, expect, it } from 'vitest';
import type { Retouch } from '@/lib/ipc/types';
import { AUTO_LOOKS, NO_LOOK, NO_RETOUCH, RETOUCH_ITEMS, bodyAmount, describeRetouch, levelsOf, lookOf, needsPoints, onBoxes, patchLook, retouchIsActive, retouchMoves, sameLook, setBody, shareLook, sharedIsActive, tidy } from './retouch';

describe('ตัวผอม (DECISIONS ข้อ 41)', () => {
  it('มีผลแม้ไม่มีกรอบใบหน้า และสรุปเป็นภาษาผู้ใช้', () => {
    const body = { ...NO_RETOUCH, body: 50 };
    expect(retouchIsActive(body)).toBe(true);
    expect(describeRetouch(body)).toBe('ตัวผอม 50');
  });

  it('รวมกับรีทัชใบหน้า · รีทัชใบหน้าไม่มีกรอบใบหน้า = ไม่มีผล', () => {
    const face: [number, number, number, number] = [0.3, 0.2, 0.2, 0.3];
    expect(describeRetouch({ ...NO_RETOUCH, faces: [face], smooth: 25, body: 80 })).toBe('ผิวเนียน 25 · ตัวผอม 80');
    expect(retouchIsActive({ ...NO_RETOUCH, smooth: 25 })).toBe(false);
    expect(describeRetouch({ ...NO_RETOUCH, smooth: 25, body: 25 })).toBe('ตัวผอม 25');
  });

  it('การแต่งรุ่นก่อนไม่มีค่าตัวผอม = 0', () => {
    expect(bodyAmount(NO_RETOUCH)).toBe(0);
    expect(retouchIsActive(NO_RETOUCH)).toBe(false);
  });
});

describe('แต่งหน้าทีละคน (DECISIONS ข้อ 98)', () => {
  const A: [number, number, number, number] = [0.1, 0.2, 0.2, 0.3];
  const B: [number, number, number, number] = [0.6, 0.2, 0.2, 0.3];
  const both = [A, B];

  it('ปรับทุกคน แล้วปรับเฉพาะคน · ปรับทุกคนอีกครั้ง คนที่ตั้งแยกไว้ได้แถบนั้นด้วย แถบอื่นของคนนั้นเท่าเดิม', () => {
    let r = patchLook(null, both, null, { smooth: 30 })!;
    expect(r).toEqual({ faces: both, ...NO_LOOK, smooth: 30 });
    r = patchLook(r, both, 1, { teeth: 60 })!;
    expect(r.own).toEqual([null, { ...NO_LOOK, smooth: 30, teeth: 60 }]);
    r = patchLook(r, both, null, { smooth: 50 })!;
    expect([lookOf(r, 0).smooth, lookOf(r, 1).smooth, lookOf(r, 1).teeth]).toEqual([50, 50, 60]);
    expect(describeRetouch(r)).toBe('ผิวเนียน 50 · ปรับแยก 1 คน');
    expect(describeRetouch(r, true)).toBe('ผิวเนียน 50');
  });

  it('เท่ากับของทุกคนแล้ว = ไม่ได้ตั้งแยก · กลับไปใช้ค่าของทุกคนได้ · ไม่เหลืออะไร = null', () => {
    const r = patchLook(patchLook(null, both, null, { smooth: 30 }), both, 0, { smooth: 80 })!;
    expect(patchLook(r, both, 0, { smooth: 30 })!.own).toBeUndefined();
    expect(shareLook(r, both, 0)!.own).toBeUndefined();
    const only = patchLook(null, both, 0, { slim: 40 })!;
    expect([retouchIsActive(only), retouchMoves(only), sharedIsActive(only)]).toEqual([true, true, false]);
    expect(describeRetouch(only, true)).toBeNull();
    expect(patchLook(only, both, 0, { slim: 0 })).toBeNull();
    // ไม่แต่งคนเดียวจากทุกคน: เก็บไว้ว่าคนนี้ไม่แต่ง
    expect(patchLook(patchLook(null, both, null, { smooth: 30 }), both, 1, { smooth: 0 })!.own).toEqual([null, NO_LOOK]);
  });

  it('กรอบใบหน้าเปลี่ยน (ลบ เพิ่ม เรียงใหม่): ค่าที่ตั้งแยกตามคนเดิมไป', () => {
    const r = patchLook(null, both, 1, { eyes: 40 })!;
    const moved: [number, number, number, number] = [0.61, 0.21, 0.2, 0.3];
    const next = onBoxes(r, [moved, [0.35, 0.1, 0.1, 0.1], A]);
    expect(next.own?.map((l) => l?.eyes ?? null)).toEqual([40, null, null]);
    expect(setBody(r, [A], 50)).toEqual({ faces: [A], ...NO_LOOK, body: 50 });
  });

  it('ค่าเดียวกันเก็บรูปแบบเดียวเสมอ ไม่ว่าจะมาจาก Rust หรือจากบนจอ', () => {
    const made: Retouch = { body: 0, own: [null, null], ...NO_LOOK, teeth: 20, spots: 10, even: 0, faces: both };
    expect(JSON.stringify(tidy(made))).toBe(JSON.stringify({ faces: both, ...NO_LOOK, spots: 10, teeth: 20 }));
  });

  it('แบบอัตโนมัติทั้งสามต่างกัน แรงขึ้นตามลำดับ และสรุปไม่ยาว', () => {
    const [natural, glow, full] = AUTO_LOOKS.map((a) => a.look);
    for (const { key } of RETOUCH_ITEMS) expect([natural![key] ?? 0, glow![key] ?? 0, full![key] ?? 0]).toEqual([natural![key] ?? 0, glow![key] ?? 0, full![key] ?? 0].sort((a, b) => a - b));
    expect(sameLook(natural!, glow!)).toBe(false);
    const r = patchLook(null, both, null, full!)!;
    expect(needsPoints(r)).toBe(true);
    expect(sameLook(r, full!)).toBe(true);
    expect(describeRetouch(r)).toBe('ผิวเนียน 65 · ลบสิวฝ้า 90 · ผิวเสมอ 60 · และอีก 9 อย่าง');
  });

  it('แถบที่ปรับได้สองทาง: เก็บค่าติดลบ สรุปเป็นคำ และนับว่าขยับเนื้อภาพ', () => {
    const r = patchLook(null, both, null, { chinLength: -40, mouthSize: 30 })!;
    expect(r).toEqual({ faces: both, ...NO_LOOK, chinLength: -40, mouthSize: 30 });
    expect(describeRetouch(r)).toBe('ปากใหญ่ขึ้น 30 · คางสั้นลง 40');
    expect([retouchIsActive(r), retouchMoves(r), needsPoints(r)]).toEqual([true, true, true]);
    expect(patchLook(r, both, null, { chinLength: 0, mouthSize: 0 })).toBeNull();
    for (const item of RETOUCH_ITEMS) expect(levelsOf(item).some((l) => l.value < 0)).toBe(!!item.ways);
  });

  it('ผิวเนียน ลดริ้วรอย หน้าเรียวไม่ต้องมีตัวหาจุด', () => {
    expect(needsPoints({ faces: both, ...NO_LOOK, smooth: 50, wrinkles: 20, slim: 30 })).toBe(false);
    expect(needsPoints({ faces: both, ...NO_LOOK, own: [null, { ...NO_LOOK, shine: 5 }] })).toBe(true);
  });
});
