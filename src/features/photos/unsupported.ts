import { formatCount } from '@/lib/format';

/** คำอธิบายสั้น ๆ ของชื่อที่มาจาก Lightroom (ชื่อจาก `crates/core/src/preset.rs`) — ชื่อที่ไม่รู้จักแสดงตามเดิม */
const MEANING: [start: string, name: string | null, meaning: string][] = [
  ['Profile ', null, 'โทนสีตั้งต้นของ Lightroom'],
  ['แก้เลนส์', 'แก้เลนส์', 'ขอบภาพโค้งและมุมมืดที่เกิดจากเลนส์'],
  ['Grain ', null, 'เม็ดฟิล์ม'],
  ['Denoise (AI)', null, 'ลดนอยส์ด้วย AI'],
  ['Enhance (AI)', null, 'เพิ่มรายละเอียดด้วย AI'],
];

/** ส่วนของ Lightroom ที่แอปทำตามไม่ได้ ทีละบรรทัดพร้อมความหมาย · Mask หลายอันนับรวมเป็นหนึ่งรายการ */
export function missingParts(items: string[]): string[] {
  const masks = items.filter((i) => i.startsWith('Mask ')).length;
  const rest = items
    .filter((i) => !i.startsWith('Mask '))
    .map((item) => {
      const known = MEANING.find(([start]) => item.startsWith(start));
      return known ? `${known[1] ?? item} — ${known[2]}` : item;
    });
  return masks > 0 ? [...rest, `Mask ${formatCount(masks)} อัน`] : rest;
}

/** ข้อความในคำอธิบายที่ขึ้นเมื่อชี้ค้างไว้ · ไม่มีส่วนที่ขาด = ว่าง */
export const missingTip = (items: string[]) => (items.length > 0 ? `แอปยังทำตาม Lightroom ไม่ได้:\n${missingParts(items).map((p) => `• ${p}`).join('\n')}` : '');
