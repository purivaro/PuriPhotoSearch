import { describe, expect, it } from 'vitest';
import type { OperationEntry, OperationPerson } from '@/lib/ipc/types';
import { operationTitle, undoPrompt, UNKNOWN_PERSON } from './operationText';

const who = (name: string | null, exists = true): OperationPerson => ({ id: name ?? 'gone', name, exists });
const entry = (kind: string, over: Partial<OperationEntry> = {}): OperationEntry => ({
  id: 'op',
  kind,
  createdAt: '2026-12-11T10:00:00Z',
  count: 2,
  person: who('คุณกานต์'),
  others: [],
  createdPerson: false,
  undo: 'none',
  original: null,
  ...over,
});

describe('operationTitle', () => {
  it('บอกสิ่งที่เปลี่ยนของแต่ละชนิด', () => {
    expect(operationTitle(entry('assign_faces'))).toBe('ยืนยัน 2 ใบหน้าเป็น คุณกานต์');
    expect(operationTitle(entry('unassign_faces', { person: null }))).toBe('เอาชื่อออกจาก 2 ใบหน้า');
    expect(operationTitle(entry('ignore_faces', { person: null, count: 1 }))).toBe('แจ้งว่า 1 กรอบไม่ใช่ใบหน้า');
    expect(operationTitle(entry('reject_suggestions'))).toBe('แจ้งว่า 2 ใบหน้าไม่ใช่ คุณกานต์');
    expect(operationTitle(entry('restore_suggestions'))).toBe('ยกเลิกคำแจ้งว่า 2 ใบหน้าไม่ใช่ คุณกานต์');
    expect(operationTitle(entry('create_manual_face', { count: 1, createdPerson: true }))).toBe('วาดกรอบใบหน้าเองและใส่ชื่อ คุณกานต์ (บุคคลใหม่)');
    expect(operationTitle(entry('relink', { person: null, count: 3 }))).toBe('ชี้ที่อยู่ใหม่ของโฟลเดอร์ 3 กิจกรรม');
  });

  it('การย้ายใบหน้า: ไปคนในรายชื่อ คนใหม่ หรือรอตั้งชื่อ', () => {
    expect(operationTitle(entry('split_faces', { others: [who('คุณเมย์')] }))).toBe('ย้าย 2 ใบหน้าจาก คุณกานต์ ไปเป็น คุณเมย์');
    expect(operationTitle(entry('split_faces', { others: [who('คนใหม่')], createdPerson: true }))).toBe('ย้าย 2 ใบหน้าจาก คุณกานต์ ไปเป็น คนใหม่ (บุคคลใหม่)');
    expect(operationTitle(entry('split_faces'))).toBe('ย้าย 2 ใบหน้าออกจาก คุณกานต์ ไปรอตั้งชื่อ');
  });

  it('การรวมบุคคล: เรียงชื่อ และบอกจำนวนเมื่อไม่รู้ชื่อครบ', () => {
    expect(operationTitle(entry('merge_persons', { others: [who('คุณเมย์', false)] }))).toBe('รวม คุณเมย์ เข้ากับ คุณกานต์');
    expect(operationTitle(entry('merge_persons', { others: [who('ก', false), who('ข', false), who('ค', false)] }))).toBe('รวม ก, ข และ ค เข้ากับ คุณกานต์');
    expect(operationTitle(entry('merge_persons', { others: [who('ก', false), who(null, false)] }))).toBe('รวม 2 คน เข้ากับ คุณกานต์');
  });

  it('คนที่ไม่อยู่แล้วและไม่รู้ชื่อ ชนิดที่ไม่รู้จัก และการเลิกทำ', () => {
    expect(operationTitle(entry('reject_suggestions', { person: who(null, false) }))).toBe(`แจ้งว่า 2 ใบหน้าไม่ใช่ ${UNKNOWN_PERSON}`);
    expect(operationTitle(entry('something_new'))).toBe('แก้ข้อมูล (something_new)');
    expect(operationTitle(entry('undo_operation', { original: entry('merge_persons', { others: [who('คุณเมย์')] }) }))).toBe('เลิกทำ: รวม คุณเมย์ เข้ากับ คุณกานต์');
    expect(operationTitle(entry('undo_operation'))).toBe('เลิกทำรายการก่อนหน้า');
  });
});

describe('undoPrompt', () => {
  it('บอกผลก่อนย้อนการรวม: ใครกลับมา และอะไรไม่ถูกย้อน', () => {
    const prompt = undoPrompt(entry('merge_persons', { others: [who('คุณเมย์', false)], undo: 'available' }));
    expect(prompt?.title).toBe('แยก คุณเมย์ กลับออกจาก คุณกานต์?');
    expect(prompt?.effects.join(' ')).toContain('รูปที่ใส่ชื่อ คุณกานต์ หลังรวมยังเป็นของ คุณกานต์');
  });

  it('บอกผลก่อนย้อนการย้าย: คนที่สร้างจากการย้ายถูกนำออก', () => {
    const created = undoPrompt(entry('split_faces', { others: [who('คนใหม่')], createdPerson: true, undo: 'available' }));
    expect(created?.title).toBe('คืน 2 ใบหน้าให้ คุณกานต์?');
    expect(created?.effects.some((line) => line.startsWith('คนใหม่ ที่สร้างจากการย้ายนี้ถูกนำออกจากรายชื่อ'))).toBe(true);
    const existing = undoPrompt(entry('split_faces', { others: [who('คุณเมย์')], undo: 'available' }));
    expect(existing?.effects.some((line) => line.includes('ถูกนำออก'))).toBe(false);
  });

  it('ชนิดที่ย้อนจากรายการไม่ได้', () => {
    expect(undoPrompt(entry('assign_faces'))).toBeNull();
  });
});
