import { describe, expect, it } from 'vitest';
import { FILM_PITCH, currentIndex, filmRange } from './largeLogic';

describe('รูปที่ดูอยู่ในมุมมองรูปใหญ่', () => {
  it('ตามรูปเดิมแม้ลำดับเปลี่ยน', () => {
    expect(currentIndex(['a', 'b', 'c'], 'c', 0)).toBe(2);
    expect(currentIndex(['a', 'b', 'c'], null, 0)).toBe(0);
  });
  it('รูปหลุดจากรายการ: อยู่ที่รูปถัดไปของรูปนั้น และไม่เกินรูปสุดท้าย', () => {
    expect(currentIndex(['a', 'c'], 'b', 1)).toBe(1);
    expect(currentIndex(['a', 'b'], 'c', 2)).toBe(1);
  });
});

describe('แถวภาพย่อใต้ภาพใหญ่', () => {
  it('สร้างเฉพาะช่องที่เห็นและข้างเคียง ไม่เกินจำนวนรูป', () => {
    expect(filmRange(0, FILM_PITCH * 10, 164)).toEqual([0, 16]);
    expect(filmRange(FILM_PITCH * 100, FILM_PITCH * 10, 164)).toEqual([94, 116]);
    expect(filmRange(FILM_PITCH * 154, FILM_PITCH * 10, 164)).toEqual([148, 164]);
    expect(filmRange(0, FILM_PITCH * 20, 8)).toEqual([0, 8]);
  });
});
