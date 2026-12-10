import { describe, expect, it } from 'vitest';
import type { EditMask, EditSettings } from '@/lib/ipc/types';
import { NEUTRAL } from './adjust';
import { BRUSH_DEFAULTS, MAX_STROKE_POINTS, MAX_STROKES, canAddStroke, resizeBrush, strokeFromScreen } from './brushes';
import { FULL, IDENTITY } from './editGeometry';
import { mapper } from './gradients';

// ภาพเดิม 3000×2000 แสดงเต็มกรอบที่ 600×400 พิกเซลบนจอ (1 พิกเซลบนจอ = 5 พิกเซลของภาพ)
const plain = mapper(3000, 2000, IDENTITY, FULL, 600, 400);
const close = (a: number, b: number, digits = 4) => expect(a).toBeCloseTo(b, digits);

describe('แปรงของการปรับเฉพาะส่วน (DECISIONS ข้อ 46)', () => {
  it('turns a stroke on screen into points and a radius on the photo', () => {
    const s = strokeFromScreen(plain, [{ x: 150, y: 100 }, { x: 300, y: 200 }], { ...BRUSH_DEFAULTS, size: 60 }, false)!;
    expect(s.points).toEqual([
      [0.25, 0.25],
      [0.5, 0.5],
    ]);
    // แปรง 60 พิกเซลบนจอ = รัศมี 30 × 5 = 150 พิกเซลของภาพ = 0.05 ของด้านยาว 3000
    close(s.radius, 0.05);
    expect(s.erase).toBeUndefined();
    expect([s.feather, s.flow]).toEqual([BRUSH_DEFAULTS.feather, BRUSH_DEFAULTS.flow]);
    expect(strokeFromScreen(plain, [{ x: 10, y: 10 }], BRUSH_DEFAULTS, true)?.erase).toBe(true);
    expect(strokeFromScreen(plain, [], BRUSH_DEFAULTS, false)).toBeNull();
  });

  it('keeps the brush where it was painted after the photo is turned and cropped', () => {
    const turned: EditSettings = { ...IDENTITY, rotate: 90 };
    // ภาพหมุนแล้ว 2000×3000 · แสดงครึ่งบนของกรอบที่ 400×300 พิกเซล (1 พิกเซลบนจอ = 5 พิกเซลของภาพ)
    const m = mapper(3000, 2000, turned, { x: 0, y: 0, w: 1, h: 0.5 }, 400, 300);
    const s = strokeFromScreen(m, [{ x: 400, y: 0 }], { ...BRUSH_DEFAULTS, size: 20 }, false)!;
    // มุมขวาบนของภาพที่หมุน 90° ตามเข็ม = มุมซ้ายบนของภาพเดิม
    expect(s.points[0]?.[0]).toBeCloseTo(0, 4);
    expect(s.points[0]?.[1]).toBeCloseTo(0, 4);
    close(s.radius, (10 * 5) / 3000);
  });

  it('keeps long strokes within what the app stores', () => {
    const many = Array.from({ length: MAX_STROKE_POINTS * 3 }, (_, i) => ({ x: i / 10, y: 100 }));
    const s = strokeFromScreen(plain, many, BRUSH_DEFAULTS, false)!;
    expect(s.points).toHaveLength(MAX_STROKE_POINTS);
    expect(s.points[0]?.[0]).toBe(0);
    expect(s.points.at(-1)?.[0]).toBeCloseTo((MAX_STROKE_POINTS * 3 - 1) / 10 / 600, 4);
    const mask: EditMask = { id: 'b', area: { kind: 'brush' }, adjust: NEUTRAL, amount: 100, invert: false };
    expect(canAddStroke(mask, s)).toBe(true);
    expect(canAddStroke({ ...mask, strokes: Array(MAX_STROKES).fill(s) }, s)).toBe(false);
    expect(canAddStroke({ ...mask, strokes: Array(9).fill(s) }, s)).toBe(true);
    expect(canAddStroke({ ...mask, strokes: Array(10).fill(s) }, s)).toBe(false);
  });

  it('resizes the brush in steps within limits', () => {
    expect(resizeBrush(60, true)).toBe(72);
    expect(resizeBrush(60, false)).toBe(50);
    expect(resizeBrush(400, true)).toBe(400);
    expect(resizeBrush(4, false)).toBe(4);
  });
});
