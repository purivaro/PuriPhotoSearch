import { formatCount } from '@/lib/format';
import type { OperationEntry, OperationPerson, UndoResult } from '@/lib/ipc/types';

/** คนที่รายการพูดถึงแต่ไม่อยู่ในรายชื่อแล้ว และรายการไม่ได้จดชื่อไว้ */
export const UNKNOWN_PERSON = 'บุคคลที่ไม่อยู่ในรายชื่อแล้ว';

export function personLabel(person: OperationPerson | null): string {
  return person?.name ?? UNKNOWN_PERSON;
}

function joinNames(people: OperationPerson[]): string {
  const names = people.map((p) => p.name).filter((n): n is string => n !== null);
  // ไม่รู้ชื่อบางคน (การรวมก่อนรุ่นที่จดชื่อไว้): บอกจำนวนแทนชื่อที่ไม่ครบ
  if (names.length !== people.length) return `${formatCount(people.length)} คน`;
  if (names.length <= 1) return names[0] ?? '';
  return `${names.slice(0, -1).join(', ')} และ ${names[names.length - 1]}`;
}

/** ประโยคบอกว่ารายการนี้เปลี่ยนอะไร — ใช้ในแท็บ "การแก้ข้อมูล" (S19) */
export function operationTitle(entry: OperationEntry): string {
  const faces = `${formatCount(entry.count)} ใบหน้า`;
  const person = personLabel(entry.person);
  const fresh = entry.createdPerson ? ' (บุคคลใหม่)' : '';
  switch (entry.kind) {
    case 'assign_faces':
      return `ยืนยัน ${faces}เป็น ${person}${fresh}`;
    case 'create_manual_face':
      return `วาดกรอบใบหน้าเองและใส่ชื่อ ${person}${fresh}`;
    case 'unassign_faces':
      return `เอาชื่อออกจาก ${faces}`;
    case 'ignore_faces':
      return `เอากรอบใบหน้าออก ${formatCount(entry.count)} กรอบ`;
    case 'reject_suggestions':
      return `แจ้งว่า ${faces}ไม่ใช่ ${person}`;
    case 'restore_suggestions':
      return `ยกเลิกคำแจ้งว่า ${faces}ไม่ใช่ ${person}`;
    case 'merge_persons':
      return `รวม ${joinNames(entry.others)} เข้ากับ ${person}`;
    case 'split_faces':
      return entry.others.length > 0 ? `ย้าย ${faces}จาก ${person} ไปเป็น ${personLabel(entry.others[0] ?? null)}${fresh}` : `ย้าย ${faces}ออกจาก ${person} ไปรอตั้งชื่อ`;
    case 'relink':
      return `ชี้ที่อยู่ใหม่ของโฟลเดอร์ ${formatCount(entry.count)} กิจกรรม`;
    case 'carry_names':
      return `ชื่อตามไปกับรูปที่ส่งออก ${faces} · ${entry.eventTitle ?? ''}`;
    case 'auto_edit':
      return `แต่งให้เลย ${formatCount(entry.count)} รูปของ “${entry.eventTitle ?? ''}” ด้วย preset “${entry.presetName ?? ''}”`;
    case 'undo_operation':
      return entry.original ? `เลิกทำ: ${operationTitle(entry.original)}` : 'เลิกทำรายการก่อนหน้า';
    default:
      return `แก้ข้อมูล (${entry.kind})`;
  }
}

export interface UndoPrompt {
  title: string;
  /** ผลของการย้อน บอกก่อนกดยืนยัน */
  effects: string[];
  confirmLabel: string;
}

/** ผลของการเลิกทำ “แต่งให้เลย” — ใช้ทั้งในรายการนี้และที่หน้ากิจกรรม */
export const AUTO_EDIT_UNDO_EFFECTS = ['รูปที่แต่งครั้งนั้นกลับเป็นยังไม่ได้แต่ง', 'รูปที่แต่งต่อเองหลังจากนั้นคงไว้ตามเดิม', 'รูปต้นฉบับไม่ถูกแตะ'];

/** ข้อความถามยืนยันก่อนย้อนจากรายการ: บอกว่าอะไรกลับ อะไรไม่กลับ (null = ชนิดที่ย้อนจากที่นี่ไม่ได้) */
export function undoPrompt(entry: OperationEntry): UndoPrompt | null {
  const person = personLabel(entry.person);
  if (entry.kind === 'auto_edit') {
    return {
      title: `เลิกทำการแต่ง ${formatCount(entry.count)} รูปของ “${entry.eventTitle ?? ''}”?`,
      effects: AUTO_EDIT_UNDO_EFFECTS,
      confirmLabel: 'เลิกทำ',
    };
  }
  if (entry.kind === 'merge_persons') {
    const sources = joinNames(entry.others);
    return {
      title: `แยก ${sources} กลับออกจาก ${person}?`,
      effects: [
        `${sources} กลับมาอยู่ในรายชื่อ พร้อมรูปที่ยืนยัน ใบหน้าตัวอย่าง กลุ่ม ชื่ออื่น และหมุดที่เป็นของตัวเองตอนรวม`,
        `สิ่งที่แก้หลังรวมอยู่ตามที่แก้: รูปที่ใส่ชื่อ ${person} หลังรวมยังเป็นของ ${person} และข้อมูลของ ${person} ที่แก้หลังรวมไม่ถูกเปลี่ยน`,
        'รูปต้นฉบับไม่ถูกแตะ',
      ],
      confirmLabel: 'แยกกลับ',
    };
  }
  if (entry.kind === 'split_faces') {
    const destination = entry.others[0] ?? null;
    const effects = [`${formatCount(entry.count)} ใบหน้ากลับไปเป็นของ ${person} ทั้งชุด`];
    if (destination && entry.createdPerson) effects.push(`${personLabel(destination)} ที่สร้างจากการย้ายนี้ถูกนำออกจากรายชื่อ ถ้ายังไม่ได้ใช้ทำอย่างอื่น (ใช้แล้วยังอยู่ในรายชื่อ)`);
    effects.push('ถ้ามีใบหน้าใดถูกแก้ต่อหลังการย้าย แอปจะไม่ย้อนและบอกให้ทราบ ไม่ย้อนครึ่งชุด');
    return { title: `คืน ${formatCount(entry.count)} ใบหน้าให้ ${person}?`, effects, confirmLabel: 'คืนใบหน้า' };
  }
  // การแก้ใบหน้า: ย้อนทั้งชุดหรือไม่ย้อนเลย เหมือนการย้าย (DECISIONS ข้อ 60)
  const whole = 'ถ้ามีใบหน้าใดถูกแก้ต่อหลังรายการนี้ แอปจะไม่ย้อนและบอกให้ทราบ ไม่ย้อนครึ่งชุด';
  if (entry.kind === 'assign_faces') {
    const effects = ['ใบหน้ากลับไปเป็นอย่างก่อนยืนยัน: ใบที่เคยเป็นของคนอื่นกลับไปเป็นของคนนั้น ใบที่ยังไม่มีชื่อกลับไปรอตั้งชื่อ'];
    if (entry.changed < entry.count) effects.push(`อีก ${formatCount(entry.count - entry.changed)} ใบหน้าในรายการนี้เป็นของ ${person} อยู่ก่อนแล้ว จึงไม่เปลี่ยน`);
    if (entry.createdPerson) effects.push(`${person} ที่สร้างจากรายการนี้ถูกนำออกจากรายชื่อ ถ้ายังไม่ได้ใช้ทำอย่างอื่น (ใช้แล้วยังอยู่ในรายชื่อ)`);
    effects.push(whole);
    return { title: `ยกเลิกการยืนยัน ${formatCount(entry.changed)} ใบหน้าเป็น ${person}?`, effects, confirmLabel: 'ยกเลิกการยืนยัน' };
  }
  if (entry.kind === 'unassign_faces') {
    return { title: `ใส่ชื่อเดิมคืนให้ ${formatCount(entry.changed)} ใบหน้า?`, effects: ['ใบหน้ากลับไปเป็นของคนที่ยืนยันไว้ก่อนเอาชื่อออก', whole], confirmLabel: 'ใส่ชื่อคืน' };
  }
  if (entry.kind === 'ignore_faces') {
    return { title: `นำ ${formatCount(entry.changed)} กรอบกลับมา?`, effects: ['กรอบกลับมาอยู่บนรูป พร้อมชื่อที่ยืนยันไว้ก่อน (ถ้ามี)', whole], confirmLabel: 'นำกรอบกลับมา' };
  }
  return null;
}

export function autoEditUndone(result: UndoResult): string {
  const kept = result.kept > 0 ? ` · คงไว้ ${formatCount(result.kept)} รูปที่แต่งต่อเอง` : '';
  return `เลิกทำแล้ว ${formatCount(result.restored)} รูปกลับเป็นยังไม่ได้แต่ง${kept}`;
}

/** ข้อความแจ้งผลหลังย้อนจากรายการสำเร็จ */
export function undoneMessage(entry: OperationEntry, result: UndoResult): string {
  const person = entry.person?.name;
  const faces = `${formatCount(result.restored)} ใบหน้า`;
  switch (entry.kind) {
    case 'auto_edit':
      return autoEditUndone(result);
    case 'merge_persons':
      return `แยก ${formatCount(result.restoredPeople)} คนกลับออกจาก ${person ?? 'บุคคลนี้'} แล้ว`;
    case 'assign_faces':
      return `ยกเลิกการยืนยัน ${faces}แล้ว${result.removedPerson && person ? ` · นำ ${person} ออกจากรายชื่อ` : ''}`;
    case 'unassign_faces':
      return `ใส่ชื่อเดิมคืนให้ ${faces}แล้ว`;
    case 'ignore_faces':
      return `นำ ${formatCount(result.restored)} กรอบกลับมาแล้ว`;
    default: {
      const created = result.removedPerson ? entry.others[0]?.name : null;
      return `คืน ${faces}ให้ ${person ?? 'บุคคลเดิม'} แล้ว${created ? ` · นำ ${created} ออกจากรายชื่อ` : ''}`;
    }
  }
}

/** เหตุที่รายการชนิดที่ย้อนได้ ย้อนไม่ได้ในตอนนี้ */
export function undoBlockedText(entry: OperationEntry): string {
  switch (entry.undoBlocked) {
    case 'gone':
      return 'บุคคลในรายการนี้ไม่อยู่ในรายชื่อแล้ว จึงย้อนไม่ได้';
    case 'edited':
      if (entry.kind === 'auto_edit') return 'ทุกรูปถูกแต่งต่อหรือเปลี่ยนกลับแล้ว จึงไม่มีรูปให้เลิกทำ';
      return 'ใบหน้าถูกแก้ต่อหลังรายการนี้ จึงย้อนไม่ได้';
    default:
      return entry.kind === 'merge_persons' ? 'รวมก่อนรุ่นที่ย้อนได้ จึงย้อนจากที่นี่ไม่ได้' : 'ทำก่อนรุ่นที่ย้อนได้ จึงย้อนจากที่นี่ไม่ได้';
  }
}
