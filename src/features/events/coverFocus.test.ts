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

  // ตำแหน่งบนของช่อง (สัดส่วนของความสูงภาพ) จากค่า object-position
  const windowTop = (position: string | undefined, aspect: number) => (Number(position?.slice(4, -1)) / 100) * (1 - aspect / CARD_COVER_ASPECT);

  it('ภาพแนวตั้ง 2:3: ใบหน้าอยู่ที่เส้นหนึ่งในสามจากบนของช่อง (กฎสามส่วน)', () => {
    // ช่องเห็นได้ (2/3)/(16/9.5) ≈ 0.396 ของความสูง · ส่วนที่มีใบหน้า 0.3–0.5 กึ่งกลาง 0.4
    const position = coverPosition(focus(0.3, 0.2, 2 / 3), CARD_COVER_ASPECT);
    expect(position).toMatch(/^50% /);
    const visible = 2 / 3 / CARD_COVER_ASPECT;
    const top = windowTop(position, 2 / 3);
    expect(Math.abs((0.4 - top) / visible - 1 / 3)).toBeLessThan(0.005);
    expect(top).toBeLessThan(0.3);
    expect(top + visible).toBeGreaterThan(0.5);
  });

  it('ภาพปกจริงที่เจ้าของผลิตภัณฑ์แจ้ง (1080×1456 ใบหน้า y 0.289 สูง 0.147): ใบหน้าสูงขึ้นจากกลางช่อง', () => {
    // ส่วนที่มีใบหน้าตามที่ core ส่งมา: บน = y − 0.6h ล่าง = y + 1.3h
    const aspect = 1080 / 1456;
    const position = coverPosition(focus(0.289 - 0.6 * 0.147, 1.9 * 0.147, aspect), CARD_COVER_ASPECT);
    const visible = aspect / CARD_COVER_ASPECT;
    const top = windowTop(position, aspect);
    const faceCentre = (0.289 + 0.147 / 2 - top) / visible;
    expect(faceCentre).toBeGreaterThan(0.36); // เดิม 0.55 (กึ่งกลางช่อง)
    expect(faceCentre).toBeLessThan(0.4);
    expect(top).toBeLessThanOrEqual(0.289 - 0.6 * 0.147); // ศีรษะยังอยู่ในช่อง
  });

  it('ส่วนที่มีใบหน้าสูงเกินสองในสามของช่อง: เลื่อนได้แค่ที่ศีรษะยังไม่หลุดขอบบน', () => {
    const visible = 2 / 3 / CARD_COVER_ASPECT; // ≈ 0.396
    const top = windowTop(coverPosition(focus(0.3, 0.34, 2 / 3), CARD_COVER_ASPECT), 2 / 3);
    expect(Math.abs(top - 0.3)).toBeLessThan(0.001);
    expect(top + visible).toBeGreaterThan(0.64);
  });

  it('ส่วนที่มีใบหน้าสูงกว่าช่อง: จัดกึ่งกลางของส่วนนั้น', () => {
    const visible = 2 / 3 / CARD_COVER_ASPECT;
    const top = windowTop(coverPosition(focus(0.2, 0.5, 2 / 3), CARD_COVER_ASPECT), 2 / 3);
    expect(Math.abs(top + visible / 2 - 0.45)).toBeLessThan(0.001);
  });

  it('ช่องของตารางรูป (3:2): รูปแนวตั้งเลื่อนให้ศีรษะอยู่ในช่อง · รูป 3:2 พอดีช่อง ไม่เลื่อน', () => {
    // ตัวเลขของรูปจริงรูปหนึ่งที่จัดกึ่งกลางแล้วศีรษะขาด: ส่วนที่มีใบหน้าเริ่มที่ 10% ของความสูง แต่ช่องกึ่งกลางเริ่มที่ 27.8%
    const visible = 2 / 3 / (3 / 2);
    const top = (Number(coverPosition(focus(0.1, 0.33, 2 / 3), 3 / 2)?.slice(4, -1)) / 100) * (1 - visible);
    expect(top).toBeLessThanOrEqual(0.1);
    expect(top + visible).toBeGreaterThan(0.1 + 0.33);
    expect(coverPosition(focus(0.1, 0.33, 3 / 2), 3 / 2)).toBeUndefined();
  });

  it('ใบหน้าอยู่ล่างสุดของภาพแนวตั้ง: หยุดที่ขอบล่าง', () => {
    expect(coverPosition(focus(0.8, 0.2, 2 / 3), CARD_COVER_ASPECT)).toBe('50% 100%');
  });

  it('ภาพกว้างกว่าช่อง (พาโนรามา): เลื่อนซ้าย-ขวาตามใบหน้า', () => {
    expect(coverPosition(focus(0.2, 0.3, 4, 0, 0.2), CARD_COVER_ASPECT)).toBe('0% 50%');
    expect(coverPosition(focus(0.2, 0.3, 4, 0.8, 0.2), CARD_COVER_ASPECT)).toBe('100% 50%');
  });
});
