/**
 * เลิกทำ / ทำซ้ำของหน้าแต่งภาพ (DECISIONS ข้อ 75) — ประวัติอยู่ในหน่วยความจำจนปิดหน้าแต่งภาพ ไม่เก็บลงคลัง
 */
export interface History<T> {
  past: T[];
  now: T;
  future: T[];
  /** งานที่ทำให้เกิดขั้นล่าสุด (ลากหนึ่งครั้ง) — เปลี่ยนต่อด้วยงานเดียวกัน = ยังเป็นขั้นเดิม · null = ขั้นนี้จบแล้ว */
  key: string | null;
}

export const startHistory = <T>(now: T): History<T> => ({ past: [], now, future: [], key: null });

/** การเปลี่ยนที่เป็นขั้นใหม่ — หรือต่อขั้นเดิมถ้ามาจากการลากครั้งเดียวกัน (`key` ตรงกัน) */
export function record<T>(h: History<T>, next: T, key: string | null): History<T> {
  return { past: key !== null && key === h.key ? h.past : [...h.past, h.now], now: next, future: [], key };
}

/** ย้อนหนึ่งขั้น · ขั้นที่ลากไปแล้วลากกลับที่เดิม (`same`) ข้ามไป ไม่ให้กดแล้วเหมือนไม่มีอะไรเกิดขึ้น */
export function undo<T>(h: History<T>, same: (a: T, b: T) => boolean): History<T> {
  let n = h.past.length;
  while (n > 0 && same(h.past[n - 1]!, h.now)) n--;
  const to = h.past[n - 1];
  return to === undefined ? { ...h, past: [], key: null } : { past: h.past.slice(0, n - 1), now: to, future: [h.now, ...h.future], key: null };
}

export function redo<T>(h: History<T>): History<T> {
  const [to, ...future] = h.future;
  return to === undefined ? h : { past: [...h.past, h.now], now: to, future, key: null };
}

const TYPING_MS = 800;
const DOUBLE_CLICK_MS = 500;

/**
 * บอกว่าการเปลี่ยนค่าที่กำลังเกิดมาจากงานครั้งไหน: เมาส์กดค้างอยู่ = การลากครั้งนั้น (ดับเบิลคลิกนับเป็นครั้งเดียว) ·
 * แป้นลูกศรบนแถบเลื่อนเดิมที่กดถี่ ๆ = ครั้งเดียว · นอกนั้น (ปุ่ม ผลจาก Rust) = null คือขั้นของตัวเอง
 */
export class Gestures {
  private n = 0;
  private pressed: { target: unknown; at: number } | null = null;
  private typed: { target: unknown; at: number } | null = null;
  private source: 'press' | 'type' | null = null;
  /** เมาส์/นิ้วกดค้างอยู่ */
  held = false;

  press(target: unknown, at: number) {
    if (!this.pressed || this.pressed.target !== target || at - this.pressed.at > DOUBLE_CLICK_MS) this.n++;
    this.pressed = { target, at };
    this.typed = null;
    this.held = true;
  }
  release() {
    this.held = false;
  }
  /** ระหว่างส่งเหตุการณ์ `input` / `dblclick` ของ `target` */
  begin(kind: 'press' | 'type', target: unknown, at: number) {
    this.source = kind;
    if (kind === 'press' || this.held) return;
    if (!this.typed || this.typed.target !== target || at - this.typed.at > TYPING_MS) this.n++;
    this.typed = { target, at };
  }
  end() {
    this.source = null;
  }
  key(): string | null {
    return this.held || this.source ? String(this.n) : null;
  }
}
