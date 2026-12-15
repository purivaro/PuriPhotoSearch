import { describe, expect, it } from 'vitest';
import { CARD_COVER_ASPECT, coverPosition } from './coverFocus';

const focus = (y: number, h: number, aspect: number, x = 0.4, w = 0.2) => ({ x, y, w, h, aspect });

describe('coverPosition', () => {
  it('ไม่มีใบหน้า หรือภาพพอดีช่อง: จัดกึ่งกลางตามเดิม', () => {
    expect(coverPosition(null, CARD_COVER_ASPECT)).toBeUndefined();
    expect(coverPosition(focus(0, 0.3, CARD_COVER_ASPECT), CARD_COVER_ASPECT)).toBeUndefined();
  });

  it('ภาพแนวนอน 3:2 ที่ศีรษะชิดขอบบน: เลื่อนภาพลงจนเห็นขอบบน', () => {
    expect(coverPosition(focus(0, 0.35, 3 / 2), CARD_COVER_ASPECT)).toBe('50% 0%');
  });

  it('ภาพแนวตั้ง 2:3: ใบหน้ามาอยู่กลางช่อง', () => {
    // ช่องเห็นได้ (2/3)/(16/9.5) ≈ 0.396 ของความสูง · ใบหน้า 0.15–0.35 กึ่งกลาง 0.25 → ช่องเริ่มที่ 0.052
    const position = coverPosition(focus(0.15, 0.2, 2 / 3), CARD_COVER_ASPECT);
    expect(position).toMatch(/^50% /);
    const percent = Number(position?.slice(4, -1));
    const visible = 2 / 3 / CARD_COVER_ASPECT;
    const top = (percent / 100) * (1 - visible);
    expect(top).toBeLessThan(0.15);
    expect(top + visible).toBeGreaterThan(0.35);
    expect(Math.abs(top + visible / 2 - 0.25)).toBeLessThan(0.001);
  });

  it('ใบหน้าอยู่ล่างสุดของภาพแนวตั้ง: หยุดที่ขอบล่าง', () => {
    expect(coverPosition(focus(0.8, 0.2, 2 / 3), CARD_COVER_ASPECT)).toBe('50% 100%');
  });

  it('ภาพกว้างกว่าช่อง (พาโนรามา): เลื่อนซ้าย-ขวาตามใบหน้า', () => {
    expect(coverPosition(focus(0.2, 0.3, 4, 0, 0.2), CARD_COVER_ASPECT)).toBe('0% 50%');
    expect(coverPosition(focus(0.2, 0.3, 4, 0.8, 0.2), CARD_COVER_ASPECT)).toBe('100% 50%');
  });
});
