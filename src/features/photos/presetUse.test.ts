import { describe, expect, it } from 'vitest';
import type { EditMask } from '@/lib/ipc/types';
import { NEUTRAL } from './adjust';
import { applyPreset, presetIsOn, removePreset } from './presetUse';

const mask = (id: string, exposure = 0.3): EditMask => ({ id, area: { kind: 'subject' }, adjust: { ...NEUTRAL, exposure }, amount: 100, invert: false });
const bright = { id: 'bright', adjust: { ...NEUTRAL, shadows: 10 }, masks: [mask('m-bright')] };
const warm = { id: 'warm', adjust: { ...NEUTRAL, temperature: 20 }, masks: [] };
const mine = { adjust: { ...NEUTRAL, exposure: 0.5 }, masks: [mask('mine')] };

describe('ใช้ / เลิกใช้ preset', () => {
  it('กดอีกครั้ง = กลับเป็นค่าก่อนใช้ รวมทั้ง Mask', () => {
    const on = applyPreset(mine, bright);
    expect(on.masks.map((m) => m.id)).toEqual(['mine', 'm-bright']);
    expect(presetIsOn(on, bright)).toBe(true);
    expect(removePreset(on, bright, on.use, NEUTRAL)).toEqual(mine);
  });

  it('เปลี่ยนเป็นอีก preset แล้วเลิก = กลับไปก่อนใช้อันแรก และ Mask ของอันแรกไม่ค้าง', () => {
    const first = applyPreset(mine, bright);
    const second = applyPreset(first, warm, first.use);
    expect(second.masks.map((m) => m.id)).toEqual(['mine']);
    expect(removePreset(second, warm, second.use, NEUTRAL)).toEqual(mine);
  });

  it('ปรับต่อจาก preset แล้วใช้อีกอัน = ค่าก่อนใช้คือค่าที่ปรับต่อ', () => {
    const first = applyPreset(mine, bright);
    const moved = { ...first, adjust: { ...first.adjust, contrast: 12 } };
    const second = applyPreset(moved, warm, first.use);
    expect(removePreset(second, warm, second.use, NEUTRAL).adjust.contrast).toBe(12);
  });

  it('Mask ที่ทำเพิ่มหลังใช้ preset อยู่ครบ', () => {
    const on = applyPreset(mine, bright);
    const more = { ...on, masks: [...on.masks, mask('later')] };
    expect(removePreset(more, bright, on.use, NEUTRAL).masks.map((m) => m.id)).toEqual(['mine', 'later']);
  });

  it('preset ที่ติดมากับการแต่งที่บันทึกไว้: กลับเป็นค่าตั้งต้นของรูป', () => {
    const start = { ...NEUTRAL, contrast: 4 };
    expect(removePreset({ adjust: bright.adjust, masks: bright.masks }, bright, undefined, start)).toEqual({ adjust: start, masks: [] });
  });

  it('preset ที่มีแต่ Mask ไม่นับว่าใช้อยู่จนกว่า Mask จะอยู่ในรูป', () => {
    const only = { id: 'only', adjust: NEUTRAL, masks: [mask('m-only')] };
    expect(presetIsOn({ adjust: NEUTRAL, masks: [] }, only)).toBe(false);
    expect(presetIsOn(applyPreset({ adjust: NEUTRAL, masks: [] }, only), only)).toBe(true);
  });
});
