import { EVENT_TAG_COLORS, type EventSummary, type EventTag, type EventTagColor, type Id } from '@/lib/ipc/types';

/** ชื่อสีสำหรับป้ายกำกับและโปรแกรมอ่านจอ */
export const TAG_COLOR_NAMES: Record<EventTagColor, string> = {
  red: 'แดง',
  orange: 'ส้ม',
  amber: 'เหลืองอำพัน',
  green: 'เขียว',
  teal: 'เขียวน้ำทะเล',
  blue: 'ฟ้า',
  indigo: 'คราม',
  purple: 'ม่วง',
  pink: 'ชมพู',
  gray: 'เทา',
};

type Tagged = Pick<EventSummary, 'tags'>;

/** กิจกรรมที่เลือกติดป้ายนี้ครบทุกกิจกรรม บางกิจกรรม หรือไม่มีเลย */
export function tagState(events: Tagged[], tagId: Id): 'all' | 'some' | 'none' {
  const tagged = events.filter((event) => event.tags.some((tag) => tag.id === tagId)).length;
  if (tagged === 0) return 'none';
  return tagged === events.length ? 'all' : 'some';
}

/**
 * กรองรายการกิจกรรมตามป้าย: แสดงกิจกรรมที่ติด **ป้ายใดป้ายหนึ่ง** ที่เลือก (เลือกหลายป้าย = รวมกัน ไม่ใช่ต้องมีครบ)
 * `untagged` = รวมกิจกรรมที่ยังไม่มีป้ายด้วย · ไม่เลือกอะไรเลย = ไม่กรอง
 */
export function filterByTags<T extends Tagged>(events: T[], tagIds: readonly Id[], untagged: boolean): T[] {
  if (tagIds.length === 0 && !untagged) return events;
  return events.filter((event) => (event.tags.length === 0 ? untagged : event.tags.some((tag) => tagIds.includes(tag.id))));
}

/** สีตั้งต้นของป้ายใหม่: สีแรกในชุดที่ยังไม่มีป้ายไหนใช้ — ใช้ครบแล้วเริ่มจากสีที่ใช้น้อยที่สุด */
export function nextColor(tags: Pick<EventTag, 'color'>[]): EventTagColor {
  const used = new Map<EventTagColor, number>(EVENT_TAG_COLORS.map((color) => [color, 0]));
  for (const tag of tags) used.set(tag.color, (used.get(tag.color) ?? 0) + 1);
  return EVENT_TAG_COLORS.reduce((best, color) => ((used.get(color) ?? 0) < (used.get(best) ?? 0) ? color : best));
}

const key = (text: string) => text.trim().normalize('NFC').toLowerCase();

/** ป้ายที่ชื่อมีคำที่พิมพ์ (ไม่สนตัวพิมพ์) และบอกว่ามีป้ายชื่อนี้ตรงตัวอยู่แล้วหรือไม่ (มีแล้ว = ไม่เสนอสร้างซ้ำ) */
export function matchTags<T extends Pick<EventTag, 'name'>>(tags: T[], text: string): { shown: T[]; exact: boolean } {
  const term = key(text);
  if (!term) return { shown: tags, exact: false };
  return { shown: tags.filter((tag) => key(tag.name).includes(term)), exact: tags.some((tag) => key(tag.name) === term) };
}
