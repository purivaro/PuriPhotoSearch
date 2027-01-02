import { describe, expect, it } from 'vitest';
import { dragLine, hiddenRight, seenPart } from './compareLine';

const area = { w: 1000, h: 600 };

describe('เส้นเทียบก่อน–หลังแต่ง', () => {
  it('พอดีหน้าต่าง: ส่วนที่เห็น = ทั้งภาพ', () => {
    const image = { x: 300, y: 20, w: 400, h: 560 };
    expect(seenPart(image, area)).toEqual(image);
    expect(hiddenRight(image, image, 0.25)).toBeCloseTo(0.75);
  });

  it('ขยายจนล้นจอ: เส้นกลางจอตัดภาพตรงกลางจอ ไม่ใช่กลางภาพ', () => {
    const image = { x: -500, y: -300, w: 4000, h: 3000 };
    const seen = seenPart(image, area);
    expect(seen).toEqual({ x: 0, y: 0, w: 1000, h: 600 });
    // กลางจอ = พิกเซลที่ 1000 จาก 4000 ของภาพ
    expect(hiddenRight(image, seen, 0.5)).toBeCloseTo(0.75);
  });

  it('ลากไม่หลุดขอบภาพ', () => {
    expect(dragLine(0.5, 100, 400)).toBeCloseTo(0.75);
    expect(dragLine(0.5, 900, 400)).toBe(1);
    expect(dragLine(0.5, -900, 400)).toBe(0);
    expect(dragLine(0.5, 10, 0)).toBe(0.5);
  });
});
