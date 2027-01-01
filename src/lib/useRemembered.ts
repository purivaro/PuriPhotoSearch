import { useCallback, useState } from 'react';

type Keep = 'always' | 'session';
const storeOf = (keep: Keep) => (keep === 'session' ? sessionStorage : localStorage);

function read<T>(key: string, initial: T, valid: (value: T) => boolean, keep: Keep): T {
  try {
    const value: unknown = JSON.parse(storeOf(keep).getItem(key) ?? 'null');
    return value !== null && typeof value === typeof initial && valid(value as T) ? (value as T) : initial;
  } catch {
    return initial; // ไม่เคยตั้ง ค่าเสีย หรือโหมดส่วนตัว
  }
}

/**
 * `useState` ที่จำค่าไว้ข้ามการปิดเปิดส่วนนั้นและข้ามการปิดแอป (`session` = จำจนปิดแอป เช่นข้อความที่พิมพ์) — ใช้กับการจัดหน้าจอและเครื่องมือ (แผงที่พับ ขนาดแปรง แท็บย่อย)
 * ไม่ใช้กับสิ่งที่มีผลกับข้อมูล (รูปที่เลือกไว้ การยืนยัน) · `valid` กันค่าเก่าที่รุ่นใหม่ไม่รู้จักแล้ว
 */
export function useRemembered<T>(name: string, initial: T, valid: (value: T) => boolean = () => true, keep: Keep = 'always'): [T, (value: T) => void] {
  const key = `puriphoto.ui.${name}`;
  const [value, setValue] = useState<T>(() => read(key, initial, valid, keep));
  const set = useCallback(
    (next: T) => {
      setValue(next);
      try {
        storeOf(keep).setItem(key, JSON.stringify(next));
      } catch {
        /* ค่านี้เป็นเพียงความสะดวกของ UI */
      }
    },
    [key, keep],
  );
  return [value, set];
}
