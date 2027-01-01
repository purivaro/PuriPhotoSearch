import { parseFlagFilter } from '@/features/search/searchParams';
import type { FlagFilter, Id } from '@/lib/ipc/types';

const KEY = 'puriphoto.eventFlagFilter';

function readAll(): Record<Id, string> {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(KEY) ?? '{}');
    return value && typeof value === 'object' ? (value as Record<Id, string>) : {};
  } catch {
    return {}; // ค่าเสียหรืออ่านไม่ได้: เหมือนไม่เคยเลือก
  }
}

/** ตัวกรองการคัดที่เลือกไว้ครั้งล่าสุดของกิจกรรมนี้ — กลับเข้ามาใหม่หรือเปิดแอปใหม่ก็ยังอยู่ (DECISIONS ข้อ 84) */
export function rememberedFlag(eventId: Id): FlagFilter {
  return parseFlagFilter(readAll()[eventId] ?? null);
}

export function rememberFlag(eventId: Id, flag: FlagFilter) {
  const all = readAll();
  if (flag === 'any') delete all[eventId];
  else all[eventId] = flag;
  try {
    localStorage.setItem(KEY, JSON.stringify(all));
  } catch {
    /* ค่านี้เป็นเพียงความสะดวกของ UI */
  }
}
