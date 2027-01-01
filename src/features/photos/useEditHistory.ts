import { useCallback, useEffect, useRef, useState, type SetStateAction } from 'react';
import type { EditSettings } from '@/lib/ipc/types';
import { Gestures, record, redo, startHistory, undo, type History } from './editHistory';

export type EditHistoryState<F> = History<{ settings: EditSettings; frame: F }>;

/**
 * ค่าที่กำลังแต่ง + เลิกทำ/ทำซ้ำ (DECISIONS ข้อ 75) · `F` = ตัวเลือกที่ต้องย้อนไปด้วยกันแต่ไม่ได้บันทึก (สัดส่วนกรอบตัดที่เลือกไว้)
 * เปลี่ยนเฉพาะ `F` ไม่นับเป็นขั้น เพราะภาพไม่เปลี่ยน · `kept` = ประวัติของรูปนี้ที่เก็บไว้ตอนไปรูปอื่น ใช้ต่อได้ถ้าค่าล่าสุดยังตรงกับที่บันทึก
 */
export function useEditHistory<F extends object>(saved: EditSettings, initialFrame: F, same: (a: EditSettings, b: EditSettings) => boolean, kept?: EditHistoryState<F>) {
  const [history, setHistory] = useState(() => (kept && same(kept.now.settings, saved) ? { ...kept, key: null } : startHistory({ settings: saved, frame: initialFrame })));
  const gestures = useRef(new Gestures());
  const now = useRef(history.now.settings);
  now.current = history.now.settings;
  /** นับการย้อน ทำซ้ำ และรีเซ็ตทั้งหมด */
  const jumps = useRef(0);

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
  /** การเปลี่ยนจากแป้นที่ไม่ได้ส่งเหตุการณ์ `input` (+ − ของแถบที่เลือก): กดถี่ ๆ ที่แถบเดิม = ขั้นเดียว */
  const typed = useCallback((target: unknown, at: number, change: () => void) => {
    gestures.current.begin('type', target, at);
    change();
    gestures.current.end();
  }, []);
  const reset = useCallback(
    (to: EditSettings) => {
      jumps.current += 1;
      setSettings(to);
    },
    [setSettings],
  );
  /**
   * เรียกตอนกดขอผลจาก Rust · คืนฟังก์ชันที่บอกว่าผลที่มาถึงยังใช้ได้ไหม: ระหว่างรอผู้ใช้รีเซ็ต เลิกทำ ทำซ้ำ หรือเปลี่ยนค่าเดียวกันนี้ (`part`) เองแล้ว
   * = สิ่งที่ทำทีหลังชนะ ผลเก่าต้องไม่ทับ
   */
  const ask = useCallback((part: (s: EditSettings) => unknown[]) => {
    const [at, was] = [jumps.current, String(part(now.current))];
    return () => jumps.current === at && String(part(now.current)) === was;
  }, []);
  const setFrame = useCallback((frame: Partial<F>) => setHistory((h) => ({ ...h, now: { ...h.now, frame: { ...h.now.frame, ...frame } } })), []);

  // ระหว่างลากอยู่ไม่ย้อน: การลากที่ยังไม่ปล่อยจะเขียนทับค่าที่ย้อนทันที
  const back = useCallback(() => {
    if (gestures.current.held) return;
    jumps.current += 1;
    setHistory((h) => undo(h, (a, b) => same(a.settings, b.settings)));
  }, [same]);
  const forward = useCallback(() => {
    if (gestures.current.held) return;
    jumps.current += 1;
    setHistory(redo);
  }, []);

  return {
    state: history,
    settings: history.now.settings,
    frame: history.now.frame,
    setSettings,
    typed,
    reset,
    ask,
    setFrame,
    undo: back,
    redo: forward,
    canUndo: history.past.length > 0,
    canRedo: history.future.length > 0,
  };
}
