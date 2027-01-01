import type { EditMask } from '@/lib/ipc/types';
import { sameAdjust, type Adjust } from './adjust';
import { addMasks } from './masks';

/**
 * ใช้ / เลิกใช้ preset ในหน้าแต่งภาพ (DECISIONS ข้อ 20): กด preset ที่ติ๊กอยู่อีกครั้ง = กลับไปเป็นค่าก่อนใช้
 */
interface Look {
  adjust: Adjust;
  masks: EditMask[];
}
type Preset = Look & { id: string };

/** preset ที่เพิ่งใช้ และค่าก่อนใช้ */
export interface PresetUse {
  preset: Preset;
  was: Look;
}

/** รูปนี้เป็นค่าของ preset นี้อยู่: แสงและสีตรงกัน และ Mask ของ preset อยู่ครบ */
export const presetIsOn = (now: Look, preset: Look) => sameAdjust(preset.adjust, now.adjust) && preset.masks.every((m) => now.masks.some((x) => x.id === m.id));

/** เอา Mask ของ preset ออก อันที่ preset แทนไว้กลับมา · Mask ที่ทำเพิ่มทีหลังอยู่ครบ */
function withoutMasks(masks: EditMask[], { preset, was }: PresetUse): EditMask[] {
  const theirs = (m: EditMask) => preset.masks.some((p) => p.id === m.id);
  return [...was.masks.filter(theirs), ...masks.filter((m) => !theirs(m))];
}

/** เปลี่ยนจาก preset หนึ่งไปอีกอันโดยยังไม่ได้ปรับต่อ = แทนกัน ไม่ซ้อนกัน และยังจำค่าก่อนใช้อันแรกไว้ */
export function applyPreset(now: Look, preset: Preset, last?: PresetUse): Look & { use: PresetUse } {
  const was = last && presetIsOn(now, last.preset) ? { adjust: last.was.adjust, masks: withoutMasks(now.masks, last) } : now;
  return { adjust: preset.adjust, masks: addMasks(was.masks, preset.masks), use: { preset, was } };
}

/** `start` = ค่าตั้งต้นของรูป ใช้เมื่อไม่รู้ค่าก่อนใช้ (preset ติดมากับการแต่งที่บันทึกไว้) */
export function removePreset(now: Look, preset: Preset, last: PresetUse | undefined, start: Adjust): Look {
  const use = last?.preset.id === preset.id ? last : { preset, was: { adjust: start, masks: [] } };
  return { adjust: use.was.adjust, masks: withoutMasks(now.masks, use) };
}
