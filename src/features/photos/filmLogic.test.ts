import { describe, expect, it } from 'vitest';
import { FILM_PITCH, filmRange } from './filmLogic';

describe('แถวภาพย่อใต้ภาพใหญ่', () => {
  it('สร้างเฉพาะช่องที่เห็นและข้างเคียง ไม่เกินจำนวนรูป', () => {
    expect(filmRange(0, FILM_PITCH * 10, 164)).toEqual([0, 16]);
    expect(filmRange(FILM_PITCH * 100, FILM_PITCH * 10, 164)).toEqual([94, 116]);
    expect(filmRange(FILM_PITCH * 154, FILM_PITCH * 10, 164)).toEqual([148, 164]);
    expect(filmRange(0, FILM_PITCH * 20, 8)).toEqual([0, 8]);
  });
});
