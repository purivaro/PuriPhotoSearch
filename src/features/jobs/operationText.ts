import { formatCount } from '@/lib/format';
import type { OperationEntry, OperationPerson } from '@/lib/ipc/types';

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
      return `ยืนยัน ${faces}เป็น ${person}`;
    case 'create_manual_face':
      return `วาดกรอบใบหน้าเองและใส่ชื่อ ${person}${fresh}`;
    case 'unassign_faces':
      return `เอาชื่อออกจาก ${faces}`;
    case 'ignore_faces':
      return `แจ้งว่า ${formatCount(entry.count)} กรอบไม่ใช่ใบหน้า`;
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

/** ข้อความถามยืนยันก่อนย้อนจากรายการ: บอกว่าอะไรกลับ อะไรไม่กลับ (null = ชนิดที่ย้อนจากที่นี่ไม่ได้) */
export function undoPrompt(entry: OperationEntry): UndoPrompt | null {
  const person = personLabel(entry.person);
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
  return null;
}
