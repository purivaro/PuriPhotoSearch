import { formatCount } from '@/lib/format';
import type { EditMask, EditParts, EditSettings, PersonPart, PhotoDetails } from '@/lib/ipc/types';
import { gradingIsActive, hasCurves, hasDenoise, hasHsl, hasLevels, hasSharpen, hasVignette, type Adjust, type SliderKey } from './adjust';
import { isGeometryIdentity } from './editGeometry';
import { describeFilter } from './filters';
import { maskIsActive } from './masks';
import type { EditSource } from '@/stores/editClipboard';
import { describeRetouch, hasBeauty, hasMakeup, looksByPerson, sharedIsActive, sharedMakeupIsActive } from './retouch';

/** ชื่อของบริเวณที่ปรับ (แผงปรับเฉพาะส่วน · สรุปการแต่ง) */
/** ชื่อส่วนของคน (Mask ส่วนของคน — DECISIONS ข้อ 43) */
export const PART_LABELS: Record<PersonPart, string> = { hair: 'ผม', faceSkin: 'ผิวหน้า', bodySkin: 'ผิวตัว', clothes: 'เสื้อผ้า' };

export function maskName(m: EditMask): string {
  // แก้ด้วยแปรง (DECISIONS ข้อ 46): บอกต่อท้ายบริเวณอื่น · Mask แปรงล้วนชื่อ "แปรง"
  const invert = (m.invert ? ' · กลับด้าน' : '') + (m.area.kind !== 'brush' && m.strokes?.length ? ' · แก้ด้วยแปรง' : '');
  if (m.area.kind === 'brush') return `แปรง${invert}`;
  if (m.area.kind === 'subject') return `ตัวคน (AI)${invert}`;
  if (m.area.kind === 'people') return `${m.area.parts.map((p) => PART_LABELS[p]).join(' + ')} (AI)${invert}`;
  if (m.area.kind === 'sky') return `ท้องฟ้า (AI)${invert}`;
  if (m.area.kind === 'linear') return `ไล่ระดับ${invert}`;
  if (m.area.kind === 'radial') return `วงกลม${invert}`;
  return `ใบหน้า ${formatCount(m.area.boxes.length)} คน${m.area.skin ? ' · เฉพาะผิว' : ''}${invert}`;
}

const LIGHT: [SliderKey, string][] = [
  ['exposure', 'ค่าแสง'],
  ['contrast', 'คอนทราสต์'],
  ['highlights', 'ส่วนสว่าง'],
  ['shadows', 'เงา'],
  ['whites', 'จุดขาว'],
  ['blacks', 'จุดดำ'],
  ['texture', 'พื้นผิว'],
  ['clarity', 'ความชัด'],
  ['dehaze', 'ลดหมอก'],
];
const COLOR: [SliderKey, string][] = [
  ['temperature', 'อุณหภูมิสี'],
  ['tint', 'โทนสี'],
  ['vibrance', 'ความสด'],
  ['saturation', 'ความอิ่ม'],
];

const value = (key: string, v: number) => (key === 'exposure' ? `${v > 0 ? '+' : ''}${v.toFixed(2)} EV` : `${v > 0 ? '+' : ''}${v}`);

function list(s: EditSettings, items: [SliderKey, string][], extra: (string | false)[]): string | null {
  const parts = items.filter(([k]) => s.adjust[k] !== 0).map(([k, label]) => `${label} ${value(k, s.adjust[k])}`);
  for (const e of extra) if (e) parts.push(e);
  return parts.length > 0 ? parts.join(' · ') : null;
}

/** ค่าที่หน้าแต่งภาพของรูปนี้เริ่มต้น (null = ภาพเดิม): ค่าจาก Lightroom ของคู่ RAW ที่แต่งจาก RAW หรือค่าตั้งต้นของไฟล์ RAW */
export const editStart = (d: PhotoDetails): EditSettings | null => (d.edit?.settings.fromRaw ? (d.rawPairInfo?.start ?? null) : d.rawStart);

/** การแต่งของรูปนี้สำหรับวางให้รูปอื่น (null = ยังไม่ได้แต่ง) */
export const editSource = (d: PhotoDetails): EditSource | null =>
  d.edit && { photoId: d.id, settings: d.edit.settings, filename: d.filename, start: editStart(d), people: looksByPerson(d.edit.settings.retouch, d.faces) };

// ช่องของ "สี" ในการวางการแต่ง — ที่เหลือของ adjust คือ "แสง" (แบ่งเหมือน `EditParts::merge` ใน Rust)
const COLOR_KEYS: (keyof Adjust)[] = ['temperature', 'tint', 'vibrance', 'saturation', 'hue', 'sat', 'lum', 'grading'];

/**
 * ส่วนที่ติ๊กไว้ให้เมื่อวางการแต่ง = ส่วนที่แต่งต่างจากค่าตั้งต้นของรูปนั้นจริง ๆ — ไม่ทับค่าของรูปอื่นด้วยค่าที่ผู้ใช้ไม่ได้แตะ (DECISIONS ข้อ 97)
 * · เมคอัพของทุกคนและการตัด/หมุนติ๊กให้เมื่อเป็นอย่างเดียวที่แต่ง: แต่ละรูปมักตัดต่างกัน และเมคอัพใส่ให้ทุกคนในรูปที่วาง (ข้อ 100)
 * · เมคอัพที่ตั้งแยกไว้ตามไปเฉพาะคนนั้น จึงติ๊กให้เลย (ข้อ 101)
 */
export function touchedParts(s: EditSettings, start: EditSettings | null, people: EditSource['people'] = []): EditParts {
  const d = describeEdit(s);
  const part = (a: Adjust, color: boolean) =>
    JSON.stringify(
      Object.entries(a)
        .filter(([k]) => COLOR_KEYS.includes(k as keyof Adjust) === color)
        .sort(([x], [y]) => x.localeCompare(y)),
    );
  const differs = (color: boolean) => (start ? part(s.adjust, color) !== part(start.adjust, color) : Boolean(color ? d.color : d.light));
  const touched = { light: differs(false), color: differs(true), masks: Boolean(d.masks), retouch: sharedIsActive(s.retouch) || people.some((p) => hasBeauty(p.look)), filter: Boolean(d.filter) };
  const makeup = sharedMakeupIsActive(s.retouch) ? !Object.values(touched).some(Boolean) : people.some((p) => hasMakeup(p.look));
  return { ...touched, makeup, geometry: !makeup && !Object.values(touched).some(Boolean) };
}

/**
 * สรุปการแต่งแต่ละส่วนเป็นภาษาผู้ใช้ (null = ส่วนนั้นไม่ได้แต่ง)
 * `start` = ค่าตั้งต้นของไฟล์ RAW: ความคมและลดนอยส์ที่ติดมากับ RAW ทุกรูปไม่นับว่าแต่ง (วางฟิลเตอร์แล้วค่าแสงของรูปอื่นจึงไม่ถูกล้าง)
 */
export function describeEdit(s: EditSettings, start: EditSettings | null = null) {
  const changed = (key: 'sharpen' | 'denoise') => JSON.stringify(s.adjust[key]) !== JSON.stringify(start?.adjust[key]);
  const geometry: string[] = [];
  if (s.rotate !== 0) geometry.push(`หมุน ${s.rotate}°`);
  if (s.straighten !== 0) geometry.push(`เอียง ${s.straighten.toFixed(1)}°`);
  if (s.crop && !isGeometryIdentity({ ...s, rotate: 0, straighten: 0 })) geometry.push('ตัดภาพ');
  const masks = (s.masks ?? []).filter(maskIsActive);
  return {
    geometry: geometry.length > 0 ? geometry.join(' · ') : null,
    masks:
      masks.length > 0
        ? `${formatCount(masks.length)} บริเวณ (${masks
            .map((m) =>
              m.area.kind === 'subject'
                ? 'ตัวคน'
                : m.area.kind === 'people'
                  ? m.area.parts.map((p) => PART_LABELS[p]).join('+')
                  : m.area.kind === 'sky'
                    ? 'ท้องฟ้า'
                    : m.area.kind === 'linear'
                      ? 'ไล่ระดับ'
                      : m.area.kind === 'radial'
                        ? 'วงกลม'
                        : m.area.kind === 'brush'
                          ? 'แปรง'
                          : m.area.skin
                    ? 'ผิวหน้า'
                    : 'ใบหน้า',
            )
            .join(', ')})`
        : null,
    retouch: describeRetouch(s.retouch),
    filter: describeFilter(s.filter),
    light: list(s, LIGHT, [hasLevels(s.adjust) && 'Levels', hasCurves(s.adjust) && 'เส้นโค้งโทน', hasVignette(s.adjust) && 'Vignette', hasSharpen(s.adjust) && changed('sharpen') && 'ความคม', hasDenoise(s.adjust) && changed('denoise') && 'ลดนอยส์']),
    color: list(s, COLOR, [hasHsl(s.adjust) && 'สีแยกช่วง (HSL)', gradingIsActive(s.adjust.grading) && 'Color Grading']),
  };
}
