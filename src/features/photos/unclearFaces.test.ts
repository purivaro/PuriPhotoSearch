import { describe, expect, it } from 'vitest';
import type { FaceBox } from '@/lib/ipc/types';
import { isUnclear, isUnnamed, shownFaces } from './unclearFaces';

const person = { id: 'p', displayName: 'คุณกานต์', coverAsset: null } as unknown as NonNullable<FaceBox['person']>;
const face = (id: string, extra: Partial<FaceBox>) => ({ id, clear: true, person: null, suggestion: null, ...extra }) as FaceBox;

describe('ใบหน้าที่เห็นไม่ชัด (DECISIONS ข้อ 91)', () => {
  const faces = [
    face('ชัด', {}),
    face('ไม่ชัด', { clear: false }),
    face('ไม่ชัดแต่ยืนยันแล้ว', { clear: false, person }),
    face('ไม่ชัดแต่ AI จับคู่ได้', { clear: false, suggestion: { person, level: 'check' } }),
  ];

  it('ซ่อนเฉพาะใบที่ไม่ชัดและไม่มีชื่อ', () => {
    expect(faces.filter(isUnclear).map((f) => f.id)).toEqual(['ไม่ชัด']);
    expect(shownFaces(faces, false, null).map((f) => f.id)).toEqual(['ชัด', 'ไม่ชัดแต่ยืนยันแล้ว', 'ไม่ชัดแต่ AI จับคู่ได้']);
  });

  it('กดแสดงแล้วเห็นครบ และใบที่เลือกอยู่ไม่หายไปต่อหน้า', () => {
    expect(shownFaces(faces, true, null)).toHaveLength(4);
    expect(shownFaces(faces, false, 'ไม่ชัด')).toHaveLength(4);
  });
});

describe('เอากรอบที่ไม่มีชื่อออก (DECISIONS ข้อ 95)', () => {
  it('ไม่แตะใบที่ยืนยันแล้วและใบที่ AI เสนอชื่อไว้', () => {
    const faces = [face('ไม่รู้จัก', {}), face('ยืนยันแล้ว', { person }), face('AI เสนอ', { suggestion: { person, level: 'check' } }), face('ไม่ชัด', { clear: false })];
    expect(shownFaces(faces, false, null).filter(isUnnamed).map((f) => f.id)).toEqual(['ไม่รู้จัก']);
    expect(shownFaces(faces, true, null).filter(isUnnamed).map((f) => f.id)).toEqual(['ไม่รู้จัก', 'ไม่ชัด']);
  });
});
