import type { Filter } from '@/lib/ipc/types';

/**
 * ฟิลเตอร์ (DECISIONS ข้อ 97) ฝั่ง UI: ชื่อ หมวด และความแรงเมื่อกดเลือก — สูตรสีอยู่ใน Rust (`crates/core/src/filters.rs`
 * เทสต์ที่นั่นอ่านไฟล์นี้ตรวจว่า `id` ตรงกันครบ)
 */
export interface FilterItem {
  id: string;
  label: string;
}
export type FilterGroupKey = 'people' | 'soft' | 'film' | 'retro' | 'cinema' | 'merit' | 'travel' | 'mono';

export const FILTER_GROUPS: { key: FilterGroupKey; label: string; items: FilterItem[] }[] = [
  {
    key: 'people',
    label: 'คน',
    items: [
      { id: 'clear-skin', label: 'ผิวใส' },
      { id: 'cream', label: 'ครีมนวล' },
      { id: 'seoul', label: 'เกาหลีใส' },
      { id: 'peach', label: 'พีชละมุน' },
      { id: 'honey', label: 'น้ำผึ้ง' },
    ],
  },
  {
    key: 'merit',
    label: 'งานบุญ',
    items: [
      { id: 'saffron', label: 'จีวรสวย' },
      { id: 'golden-hall', label: 'โบสถ์ทอง' },
      { id: 'candle', label: 'แสงเทียน' },
      { id: 'ceremony', label: 'พิธีสะอาด' },
    ],
  },
  {
    key: 'soft',
    label: 'ละมุน',
    items: [
      { id: 'japan-air', label: 'ญี่ปุ่นโปร่ง' },
      { id: 'clear-blue', label: 'ฟ้าใส' },
      { id: 'dream', label: 'ฝันละมุน' },
      { id: 'pastel', label: 'พาสเทล' },
    ],
  },
  {
    key: 'film',
    label: 'ฟิล์ม',
    items: [
      { id: 'film-warm', label: 'ฟิล์มอุ่น' },
      { id: 'film-gold', label: 'ฟิล์มทอง' },
      { id: 'film-green', label: 'ฟิล์มเขียว' },
      { id: 'film-slide', label: 'ฟิล์มสไลด์' },
    ],
  },
  {
    key: 'travel',
    label: 'เที่ยว',
    items: [
      { id: 'sea', label: 'ฟ้าทะเล' },
      { id: 'forest', label: 'ป่าเขียว' },
      { id: 'sunset', label: 'แสงเย็น' },
      { id: 'tasty', label: 'น่ากิน' },
      { id: 'cafe', label: 'คาเฟ่' },
    ],
  },
  {
    key: 'retro',
    label: 'ย้อนยุค',
    items: [
      { id: 'hongkong', label: 'ฮ่องกง 90' },
      { id: 'digicam', label: 'กล้องดิจิ' },
      { id: 'instant', label: 'อินสแตนต์' },
      { id: 'old-photo', label: 'รูปเก่า' },
    ],
  },
  {
    key: 'cinema',
    label: 'หนัง',
    items: [
      { id: 'teal-orange', label: 'ฟ้าส้ม' },
      { id: 'moody', label: 'หนังหม่น' },
      { id: 'bleach', label: 'บลีชเงิน' },
      { id: 'neon-night', label: 'นีออน' },
    ],
  },
  {
    key: 'mono',
    label: 'ขาวดำ',
    items: [
      { id: 'mono-soft', label: 'ขาวดำนุ่ม' },
      { id: 'mono-bold', label: 'ขาวดำเข้ม' },
    ],
  },
];

export const ALL_FILTERS: FilterItem[] = FILTER_GROUPS.flatMap((g) => g.items);

/** ความแรงเมื่อกดเลือก: เผื่อที่ให้เพิ่มได้ · ขาวดำเต็มที่เลย (น้อยกว่านั้นยังมีสีเดิมปนอยู่) */
export const startAmount = (id: string): number => (id.startsWith('mono') ? 100 : 80);

export const filterName = (id: string): string => ALL_FILTERS.find((f) => f.id === id)?.label ?? 'ฟิลเตอร์จากแอปรุ่นใหม่กว่า';

export const filterIsActive = (f: Filter | null | undefined): f is Filter => !!f && f.amount > 0;

/** สรุปเป็นภาษาผู้ใช้ เช่น "ผิวใส 80" */
export const describeFilter = (f: Filter | null | undefined): string | null => (filterIsActive(f) ? `${filterName(f.id)} ${f.amount}` : null);
