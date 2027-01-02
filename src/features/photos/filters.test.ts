import { describe, expect, it } from 'vitest';
import { coverPosition } from '@/features/events/coverFocus';
import { IDENTITY, facesFocus, isIdentity } from './editGeometry';
import { describeEdit, touchedParts } from './editSummary';
import { ALL_FILTERS, FILTER_GROUPS, describeFilter, startAmount } from './filters';

describe('ฟิลเตอร์ (DECISIONS ข้อ 97)', () => {
  it('ชื่อไม่ซ้ำกัน และทุกหมวดมีให้เลือก', () => {
    expect(new Set(ALL_FILTERS.map((f) => f.label)).size).toBe(ALL_FILTERS.length);
    expect(FILTER_GROUPS.every((g) => g.items.length >= 2)).toBe(true);
  });

  it('ใส่ฟิลเตอร์อย่างเดียวก็นับว่าแต่งแล้ว · ความแรง 0 = ไม่ได้ใส่', () => {
    expect(isIdentity({ ...IDENTITY, filter: { id: 'seoul', amount: 80 } })).toBe(false);
    expect(isIdentity({ ...IDENTITY, filter: { id: 'seoul', amount: 0 } })).toBe(true);
    expect(describeEdit({ ...IDENTITY, filter: { id: 'seoul', amount: 60 } }).filter).toBe('เกาหลีใส 60');
    expect(describeEdit(IDENTITY).filter).toBeNull();
    expect(describeFilter({ id: 'from-the-future', amount: 50 })).toBe('ฟิลเตอร์จากแอปรุ่นใหม่กว่า 50');
  });

  it('ความคมตั้งต้นของไฟล์ RAW ไม่นับว่าแต่ง: วางฟิลเตอร์แล้วไม่ล้างแสงของรูปอื่น', () => {
    const start = { ...IDENTITY, adjust: { ...IDENTITY.adjust, sharpen: { amount: 40, radius: 1, detail: 25, masking: 0 }, denoise: { luminance: 0, detail: 50, color: 25 } } };
    const filtered = { ...start, filter: { id: 'seoul', amount: 60 } };
    expect(describeEdit(filtered, start).light).toBeNull();
    expect(describeEdit(filtered).light).toBe('ความคม · ลดนอยส์');
    const sharper = { ...filtered, adjust: { ...start.adjust, sharpen: { ...start.adjust.sharpen, amount: 70 } } };
    expect(describeEdit(sharper, start).light).toBe('ความคม');
    expect(touchedParts(filtered, start)).toMatchObject({ light: false, color: false, filter: true });
    expect(touchedParts(sharper, start)).toMatchObject({ light: true, color: false });
  });

  it('รูปคู่ RAW: ค่าจาก Lightroom ที่ไม่ได้แตะ ไม่ถูกติ๊กให้วางทับรูปอื่น', () => {
    const start = { ...IDENTITY, adjust: { ...IDENTITY.adjust, exposure: 0.4, temperature: 12 } };
    expect(touchedParts({ ...start, filter: { id: 'seoul', amount: 80 } }, start)).toMatchObject({ light: false, color: false, filter: true });
    expect(touchedParts({ ...start, adjust: { ...start.adjust, temperature: 20 } }, start)).toMatchObject({ light: false, color: true });
    expect(touchedParts({ ...start, adjust: { ...start.adjust, exposure: 0 } }, start).light).toBe(true);
    // แต่งจากภาพเดิม: ค่าที่ไม่ใช่ศูนย์ = แต่ง
    expect(touchedParts(start, null)).toMatchObject({ light: true, color: true, filter: false });
  });

  it('ขาวดำกดแล้วเต็มที่ แบบอื่นเผื่อให้เพิ่มได้', () => {
    expect(startAmount('mono-soft')).toBe(100);
    expect(startAmount('film-gold')).toBe(80);
  });
});

describe('ภาพย่อแบบจัตุรัสเห็นใบหน้า', () => {
  const face = { x: 0.7, y: 0.2, w: 0.1, h: 0.15 };
  it('เลื่อนไปทางที่มีใบหน้า และคิดจากส่วนที่ตัดแล้ว', () => {
    const wide = facesFocus([face], null, 1.5)!;
    expect(wide.x).toBeCloseTo(0.67);
    expect(coverPosition(wide, 1)).toBe('100% 50%');
    // ตัดเหลือครึ่งขวา: ใบหน้าอยู่ค่อนไปทางซ้ายของภาพที่เหลือ
    const cropped = facesFocus([face], { x: 0.5, y: 0, w: 0.5, h: 1 }, 0.75)!;
    expect(cropped.x).toBeCloseTo(0.34);
    expect(cropped.w).toBeCloseTo(0.32);
  });

  it('ไม่มีใบหน้า หรือใบหน้าอยู่นอกกรอบที่ตัด = กึ่งกลาง · หน้าเล็กที่อยู่ไกลไม่นับ', () => {
    expect(facesFocus([], null, 1.5)).toBeNull();
    expect(facesFocus([face], { x: 0, y: 0, w: 0.5, h: 1 }, 1)).toBeNull();
    expect(facesFocus([face, { x: 0.01, y: 0.5, w: 0.02, h: 0.03 }], null, 1.5)).toEqual(facesFocus([face], null, 1.5));
  });
});
