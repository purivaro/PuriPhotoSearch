import { describe, expect, it } from 'vitest';
import { Gestures, record, redo, startHistory, undo, type History } from './editHistory';

const same = (a: number, b: number) => a === b;
const back = (h: History<number>) => undo(h, same);

describe('เลิกทำ / ทำซ้ำของหน้าแต่งภาพ (DECISIONS ข้อ 75)', () => {
  it('goes back and forward one step at a time', () => {
    let h = [1, 2, 3].reduce((acc, v) => record(acc, v, null), startHistory(0));
    h = back(back(h));
    expect([h.now, h.past, h.future]).toEqual([1, [0], [2, 3]]);
    h = redo(h);
    expect([h.now, h.past, h.future]).toEqual([2, [0, 1], [3]]);
    // ย้อนสุดแล้ว / ไปข้างหน้าสุดแล้ว กดต่อไม่มีอะไรเปลี่ยน
    expect(back(back(back(h))).now).toBe(0);
    expect(redo(redo(redo(h))).now).toBe(3);
  });

  it('keeps one drag as one step, and a new change after undo drops what could be redone', () => {
    let h = record(startHistory(0), 5, null);
    for (const v of [6, 7, 8]) h = record(h, v, 'drag 1');
    expect(h.past).toEqual([0, 5]);
    h = back(h);
    expect(h.now).toBe(5);
    // ลากครั้งเดิมที่ยังส่งค่ามาหลังย้อน = ขั้นใหม่ ไม่ทับค่าที่ย้อนไป
    h = record(h, 9, 'drag 1');
    expect([h.past, h.now, h.future]).toEqual([[0, 5], 9, []]);
  });

  it('skips a step that ended where it started', () => {
    let h = record(startHistory(0), 5, null);
    for (const v of [6, 5]) h = record(h, v, 'drag 1');
    h = back(h);
    expect([h.now, h.past, h.future]).toEqual([0, [], [5]]);
    // มีแต่ขั้นที่ไม่เปลี่ยนอะไร: เหมือนไม่มีอะไรให้ย้อน
    const none = back(record(record(startHistory(1), 2, 'a'), 1, 'a'));
    expect([none.now, none.past, none.future]).toEqual([1, [], []]);
  });

  it('tells which changes belong to the same gesture', () => {
    const g = new Gestures();
    const [slider, other] = [{}, {}];
    expect(g.key()).toBeNull();
    g.press(slider, 0);
    const drag = g.key();
    expect(drag).not.toBeNull();
    // input ระหว่างลากยังเป็นการลากเดิม
    g.begin('type', slider, 50);
    expect(g.key()).toBe(drag);
    g.end();
    g.release();
    expect(g.key()).toBeNull();
    // ดับเบิลคลิก: คลิกแรกขยับแถบ คลิกที่สองคืนค่า = ครั้งเดียว
    g.press(slider, 300);
    g.release();
    g.begin('press', slider, 320);
    expect(g.key()).toBe(drag);
    g.end();
    // ลากใหม่บนแถบเดิมหลังหยุดไป หรือบนแถบอื่น = ครั้งใหม่
    g.press(slider, 2000);
    const second = g.key();
    g.release();
    g.press(other, 2100);
    expect(new Set([drag, second, g.key()]).size).toBe(3);
    g.release();
  });

  it('joins arrow keys pressed in a row on one slider, not on two', () => {
    const g = new Gestures();
    const [slider, other] = [{}, {}];
    const press = (target: object, at: number) => {
      g.begin('type', target, at);
      const key = g.key();
      g.end();
      return key;
    };
    const first = press(slider, 0);
    expect(press(slider, 700)).toBe(first);
    expect(press(slider, 1400)).toBe(first);
    expect(press(slider, 2300)).not.toBe(first);
    const a = press(slider, 2400);
    expect(press(other, 2450)).not.toBe(a);
  });
});
