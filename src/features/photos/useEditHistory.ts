import { useCallback, useEffect, useRef, useState, type SetStateAction } from 'react';
import type { EditSettings } from '@/lib/ipc/types';
import { Gestures, record, redo, startHistory, undo } from './editHistory';

/**
 * ค่าที่กำลังแต่ง + เลิกทำ/ทำซ้ำ (DECISIONS ข้อ 75) · `F` = ตัวเลือกที่ต้องย้อนไปด้วยกันแต่ไม่ได้บันทึก (สัดส่วนกรอบตัดที่เลือกไว้)
 * เปลี่ยนเฉพาะ `F` ไม่นับเป็นขั้น เพราะภาพไม่เปลี่ยน
 */
export function useEditHistory<F extends object>(saved: EditSettings, initialFrame: F, same: (a: EditSettings, b: EditSettings) => boolean) {
  const [history, setHistory] = useState(() => startHistory({ settings: saved, frame: initialFrame }));
  const gestures = useRef(new Gestures());

  useEffect(() => {
    const g = gestures.current;
    const press = (e: PointerEvent) => g.press(e.target, e.timeStamp);
    const release = () => g.release();
    const input = (e: Event) => g.begin('type', e.target, e.timeStamp);
    const double = (e: Event) => g.begin('press', e.target, e.timeStamp);
    const end = () => g.end();
    // ปล่อยเมาส์จบการลากก่อนที่ปุ่มจะได้รับ click
    const releases = ['pointerup', 'pointercancel', 'click'] as const;
    window.addEventListener('pointerdown', press, true);
    releases.forEach((name) => window.addEventListener(name, release, true));
    // หน้าต่างเสียโฟกัส = ปล่อย (ไม่ใช้ capture: การย้ายโฟกัสระหว่างปุ่มตอนกดแถบเลื่อนก็เป็น blur)
    window.addEventListener('blur', release);
    window.addEventListener('input', input, true);
    window.addEventListener('dblclick', double, true);
    window.addEventListener('input', end);
    window.addEventListener('dblclick', end);
    return () => {
      window.removeEventListener('pointerdown', press, true);
      releases.forEach((name) => window.removeEventListener(name, release, true));
      window.removeEventListener('blur', release);
      window.removeEventListener('input', input, true);
      window.removeEventListener('dblclick', double, true);
      window.removeEventListener('input', end);
      window.removeEventListener('dblclick', end);
    };
  }, []);

  /** `step`: เป็นขั้นของตัวเองเสมอ (ผลที่มาทีหลังจาก Rust อาจมาถึงตอนผู้ใช้กำลังลากอย่างอื่น) */
  const setSettings = useCallback(
    (next: SetStateAction<EditSettings>, { frame, step }: { frame?: Partial<F>; step?: boolean } = {}) => {
      const key = step ? null : gestures.current.key();
      setHistory((h) => {
        const settings = typeof next === 'function' ? next(h.now.settings) : next;
        const now = { settings, frame: frame ? { ...h.now.frame, ...frame } : h.now.frame };
        const continuing = key !== null && key === h.key;
        return !continuing && same(settings, h.now.settings) ? { ...h, now } : record(h, now, key);
      });
    },
    [same],
  );
  const setFrame = useCallback((frame: Partial<F>) => setHistory((h) => ({ ...h, now: { ...h.now, frame: { ...h.now.frame, ...frame } } })), []);

  // ระหว่างลากอยู่ไม่ย้อน: การลากที่ยังไม่ปล่อยจะเขียนทับค่าที่ย้อนทันที
  const back = useCallback(() => !gestures.current.held && setHistory((h) => undo(h, (a, b) => same(a.settings, b.settings))), [same]);
  const forward = useCallback(() => !gestures.current.held && setHistory(redo), []);

  return {
    settings: history.now.settings,
    frame: history.now.frame,
    setSettings,
    setFrame,
    undo: back,
    redo: forward,
    canUndo: history.past.length > 0,
    canRedo: history.future.length > 0,
  };
}
