import { describe, expect, it } from 'vitest';
import { currentIndex } from './largeLogic';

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
