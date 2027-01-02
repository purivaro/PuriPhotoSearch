import { describe, expect, it } from 'vitest';
import type { OperationEntry, OperationPerson } from '@/lib/ipc/types';
import { autoEditUndone, operationTitle, undoBlockedText, undoneMessage, undoPrompt, UNKNOWN_PERSON } from './operationText';

const who = (name: string | null, exists = true): OperationPerson => ({ id: name ?? 'gone', name, exists });
const entry = (kind: string, over: Partial<OperationEntry> = {}): OperationEntry => ({
  id: 'op',
  kind,
  createdAt: '2026-12-11T10:00:00Z',
  count: 2,
  changed: 2,
  person: who('คุณกานต์'),
  others: [],
  createdPerson: false,
  eventTitle: null,
  presetName: null,
  undo: 'none',
  undoBlocked: null,
  original: null,
  ...over,
});

describe('operationTitle', () => {
  it('บอกสิ่งที่เปลี่ยนของแต่ละชนิด', () => {
    expect(operationTitle(entry('assign_faces'))).toBe('ยืนยัน 2 ใบหน้าเป็น คุณกานต์');
    expect(operationTitle(entry('unassign_faces', { person: null }))).toBe('เอาชื่อออกจาก 2 ใบหน้า');
    expect(operationTitle(entry('ignore_faces', { person: null, count: 1 }))).toBe('เอากรอบใบหน้าออก 1 กรอบ');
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

  it('บอกผลก่อนย้อนการแก้ใบหน้า: กลับเป็นอย่างก่อนแก้ ทั้งชุดหรือไม่ย้อนเลย', () => {
    const confirm = undoPrompt(entry('assign_faces', { createdPerson: true }));
    expect(confirm?.title).toBe('ยกเลิกการยืนยัน 2 ใบหน้าเป็น คุณกานต์?');
    expect(confirm?.effects.some((line) => line.startsWith('คุณกานต์ ที่สร้างจากรายการนี้ถูกนำออกจากรายชื่อ ถ้ายังไม่ได้ใช้ทำอย่างอื่น'))).toBe(true);
    expect(confirm?.effects.at(-1)).toContain('ไม่ย้อนครึ่งชุด');
    expect(undoPrompt(entry('assign_faces'))?.effects.some((line) => line.includes('ถูกนำออก'))).toBe(false);
    // ยืนยันสองใบโดยใบหนึ่งเป็นของเขาอยู่แล้ว: ถามถึงจำนวนที่จะกลับจริง และบอกว่าอีกใบไม่เปลี่ยน
    const partial = undoPrompt(entry('assign_faces', { changed: 1 }));
    expect(partial?.title).toBe('ยกเลิกการยืนยัน 1 ใบหน้าเป็น คุณกานต์?');
    expect(partial?.effects).toContain('อีก 1 ใบหน้าในรายการนี้เป็นของ คุณกานต์ อยู่ก่อนแล้ว จึงไม่เปลี่ยน');
    expect(undoPrompt(entry('unassign_faces', { person: null }))?.title).toBe('ใส่ชื่อเดิมคืนให้ 2 ใบหน้า?');
    expect(undoPrompt(entry('ignore_faces', { person: null, count: 1, changed: 1 }))?.title).toBe('นำ 1 กรอบกลับมา?');
  });

  it('ชนิดที่ย้อนจากรายการไม่ได้', () => {
    for (const kind of ['create_manual_face', 'reject_suggestions', 'restore_suggestions', 'relink', 'undo_operation']) expect(undoPrompt(entry(kind))).toBeNull();
  });
});

describe('undoneMessage', () => {
  const result = { operationId: 'op', restored: 2, removedPerson: false, restoredPeople: 0, kept: 0 };
  it('บอกสิ่งที่กลับมาตามชนิดของรายการ', () => {
    expect(undoneMessage(entry('merge_persons'), { ...result, restored: 0, restoredPeople: 1 })).toBe('แยก 1 คนกลับออกจาก คุณกานต์ แล้ว');
    expect(undoneMessage(entry('split_faces', { others: [who('คนใหม่')] }), { ...result, removedPerson: true })).toBe('คืน 2 ใบหน้าให้ คุณกานต์ แล้ว · นำ คนใหม่ ออกจากรายชื่อ');
    expect(undoneMessage(entry('assign_faces'), result)).toBe('ยกเลิกการยืนยัน 2 ใบหน้าแล้ว');
    expect(undoneMessage(entry('assign_faces'), { ...result, removedPerson: true })).toBe('ยกเลิกการยืนยัน 2 ใบหน้าแล้ว · นำ คุณกานต์ ออกจากรายชื่อ');
    expect(undoneMessage(entry('unassign_faces', { person: null }), result)).toBe('ใส่ชื่อเดิมคืนให้ 2 ใบหน้าแล้ว');
    expect(undoneMessage(entry('ignore_faces', { person: null }), { ...result, restored: 1 })).toBe('นำ 1 กรอบกลับมาแล้ว');
  });
});

describe('undoBlockedText', () => {
  it('บอกเหตุที่ย้อนไม่ได้', () => {
    expect(undoBlockedText(entry('merge_persons', { undo: 'unavailable', undoBlocked: 'old' }))).toContain('รวมก่อนรุ่นที่ย้อนได้');
    expect(undoBlockedText(entry('assign_faces', { undo: 'unavailable', undoBlocked: 'old' }))).toContain('ทำก่อนรุ่นที่ย้อนได้');
    expect(undoBlockedText(entry('split_faces', { undo: 'unavailable', undoBlocked: 'gone' }))).toContain('ไม่อยู่ในรายชื่อแล้ว');
    expect(undoBlockedText(entry('unassign_faces', { undo: 'unavailable', undoBlocked: 'edited' }))).toContain('ถูกแก้ต่อ');
  });
});

describe('แต่งให้เลย', () => {
  const run = entry('auto_edit', { person: null, count: 120, changed: 120, eventTitle: 'งานบุญ', presetName: 'สดใส', undo: 'available' });

  it('บอกจำนวนรูป กิจกรรม และ preset · ถามก่อนเลิกทำว่ารูปที่แต่งต่อคงไว้', () => {
    expect(operationTitle(run)).toBe('แต่งให้เลย 120 รูปของ “งานบุญ” ด้วย preset “สดใส”');
    expect(undoPrompt(run)?.title).toBe('เลิกทำการแต่ง 120 รูปของ “งานบุญ”?');
    expect(undoPrompt(run)?.effects.join(' ')).toContain('แต่งต่อเองหลังจากนั้นคงไว้');
    expect(undoBlockedText({ ...run, undo: 'unavailable', undoBlocked: 'edited' })).toContain('ทุกรูปถูกแต่งต่อ');
  });

  it('ผลการเลิกทำบอกรูปที่คงไว้เมื่อมี', () => {
    const result = { operationId: 'op', restored: 118, removedPerson: false, restoredPeople: 0, kept: 2 };
    expect(undoneMessage(run, result)).toBe('เลิกทำแล้ว 118 รูปกลับเป็นยังไม่ได้แต่ง · คงไว้ 2 รูปที่แต่งต่อเอง');
    expect(autoEditUndone({ ...result, kept: 0 })).toBe('เลิกทำแล้ว 118 รูปกลับเป็นยังไม่ได้แต่ง');
  });
});

it('ชื่อที่ตามไปกับรูปที่ส่งออก บอกจำนวนใบหน้าและกิจกรรมที่ได้', () => {
  expect(operationTitle(entry('carry_names', { person: null, count: 12, changed: 12, eventTitle: 'ตักบาตร' }))).toBe('ชื่อตามไปกับรูปที่ส่งออก 12 ใบหน้า · ตักบาตร');
});
