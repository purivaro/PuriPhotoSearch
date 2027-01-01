import { createContext, useCallback, useContext, useLayoutEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from 'react';
import { useRemembered } from '@/lib/useRemembered';

/**
 * แป้น + − ของหน้าแต่งภาพปรับแถบที่เลือกไว้ แบบ Lightroom (DECISIONS ข้อ 86): เริ่มที่ค่าแสง · คลิกชื่อหรือแถบไหน + − ปรับแถบนั้นแทน
 * จำแถบที่เลือกไว้แยกตามแท็บ ใช้ต่อกับทุกรูปจนปิดแอป · แถบที่เลือกไม่ได้แสดงอยู่ (พับไว้ ไม่มี Mask) = กลับไปที่ค่าแสง
 */
export interface KeySlider {
  label: ReactNode;
  value: number;
  min: number;
  max: number;
  step: number;
  /** ระยะต่อการกดหนึ่งครั้ง · ไม่ระบุ = 5 หรือเท่า `step` ถ้าแถบละเอียดกว่า 1 */
  keyStep?: number;
  /** ค่าตอนนี้เป็นข้อความ */
  text: string;
  onChange: (value: number) => void;
}

export const EXPOSURE_ID = 'editor-exposure';
const MASK_EXPOSURE_ID = 'mask-exposure';

/** แถบที่ + − จะปรับ: ที่เลือกไว้ถ้ายังแสดงอยู่ · ไม่งั้นค่าแสงของ Mask ที่เลือก · ไม่งั้นค่าแสงของทั้งภาพ */
export const keyTarget = (chosen: string | undefined, shown: { has: (id: string) => boolean }): string =>
  chosen && shown.has(chosen) ? chosen : shown.has(MASK_EXPOSURE_ID) ? MASK_EXPOSURE_ID : EXPOSURE_ID;

export function nudged({ value, min, max, step, keyStep = step < 1 ? step : 5 }: Pick<KeySlider, 'value' | 'min' | 'max' | 'step' | 'keyStep'>, direction: 1 | -1): number {
  return Math.min(max, Math.max(min, Math.round((value + direction * keyStep) * 1000) / 1000));
}

/** + = 1 · − = −1 · แป้นอื่น = 0 (event.code ด้วย: แป้นภาษาไทยส่ง key เป็นตัวอักษรไทย) */
export function plusMinus(event: Pick<KeyboardEvent, 'key' | 'code'>): 1 | -1 | 0 {
  if (event.key === '+' || event.key === '=' || event.code === 'Equal') return 1;
  return event.key === '-' || event.code === 'Minus' ? -1 : 0;
}

interface KeySliders {
  target: string | null;
  choose: (id: string) => void;
  register: (id: string, slider: RefObject<KeySlider>) => () => void;
}
export const KeySliderContext = createContext<KeySliders>({ target: null, choose: () => {}, register: () => () => {} });

/** ให้แถบเลื่อนนี้รับแป้น + − ได้ · `bind` ใส่ที่กล่องของแถบ: คลิกหรือโฟกัสตรงไหนของแถบก็เป็นการเลือก */
export function useKeySlider(id: string, slider: KeySlider) {
  const { target, choose, register } = useContext(KeySliderContext);
  const latest = useRef(slider);
  useLayoutEffect(() => {
    latest.current = slider;
  });
  useLayoutEffect(() => register(id, latest), [id, register]);
  const pick = () => choose(id);
  return { active: target === id, bind: { onPointerDown: pick, onFocus: pick } };
}

export function useKeySliders(tab: string) {
  const [chosen, setChosen] = useRemembered<Record<string, string>>('editor.keySlider', {}, undefined, 'session');
  const sliders = useRef(new Map<string, RefObject<KeySlider>>());
  const wanted = useRef<string | undefined>(undefined);
  wanted.current = chosen[tab];
  const [target, setTarget] = useState(() => chosen[tab] ?? EXPOSURE_ID);
  const refresh = useCallback(() => setTarget(keyTarget(wanted.current, sliders.current)), []);
  const register = useCallback(
    (id: string, slider: RefObject<KeySlider>) => {
      sliders.current.set(id, slider);
      refresh();
      return () => {
        if (sliders.current.get(id) === slider) sliders.current.delete(id);
        refresh();
      };
    },
    [refresh],
  );
  const choose = useCallback(
    (id: string) => {
      setTarget(id);
      if (chosen[tab] !== id) setChosen({ ...chosen, [tab]: id });
    },
    [chosen, setChosen, tab],
  );
  const context = useMemo(() => ({ target, choose, register }), [target, choose, register]);
  /** แถบที่ + − ปรับอยู่ตอนนี้ · undefined = ไม่มีแถบค่าแสงบนจอ (แท็บ Preset) */
  const current = () => sliders.current.get(keyTarget(wanted.current, sliders.current))?.current;
  return { context, target, current };
}
