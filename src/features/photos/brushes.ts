import type { BrushStroke, EditMask } from '@/lib/ipc/types';
import type { Mapper, Px } from './gradients';

/**
 * แปรงของการปรับเฉพาะส่วน (DECISIONS ข้อ 46) ฝั่ง UI: แปลงเส้นที่ระบายบนจอเป็นเส้นบนภาพเดิม — น้ำหนักคิดใน Rust
 * (`crates/core/src/brush.rs`) · ใช้ได้ทั้ง Mask แปรงล้วน และระบายเพิ่ม/ลบบน Mask อื่น
 */

/** จำนวนเส้นต่อ Mask · จุดต่อเส้น · จุดรวมต่อ Mask · รัศมีมากสุด (เท่ากับ brush.rs) */
export const MAX_STROKES = 300;
export const MAX_STROKE_POINTS = 2000;
export const MAX_TOTAL_POINTS = 20_000;
export const MAX_BRUSH_RADIUS = 0.5;

/** แปรงที่ใช้ระบาย: ขนาดเป็นเส้นผ่านศูนย์กลางบนจอ (พิกเซล) · ขอบนุ่ม · ความเข้ม (0–100) */
export interface BrushSettings {
  size: number;
  feather: number;
  flow: number;
}

export const BRUSH_DEFAULTS: BrushSettings = { size: 60, feather: 50, flow: 100 };
export const BRUSH_SIZE = { min: 4, max: 400 };

/** กำลังระบายบน Mask ไหน และระบายเพิ่มหรือลบ */
export interface Brushing {
  maskId: string;
  erase: boolean;
}

/** ขยาย/ย่อแปรงทีละขั้น (ปุ่ม [ ]) */
export const resizeBrush = (size: number, bigger: boolean) =>
  Math.round(Math.min(BRUSH_SIZE.max, Math.max(BRUSH_SIZE.min, bigger ? size * 1.2 : size / 1.2)));

const round = (v: number) => Math.round(v * 1e5) / 1e5;

/** เลือกจุดให้ไม่เกิน `max` จุด กระจายเท่า ๆ กันตามลำดับ (เก็บจุดแรกและจุดสุดท้าย) */
function thin(points: Px[], max: number): Px[] {
  if (points.length <= max) return points;
  const out: Px[] = [];
  for (let i = 0; i < max; i++) {
    const p = points[Math.round((i * (points.length - 1)) / (max - 1))];
    if (p) out.push(p);
  }
  return out;
}

/**
 * เส้นที่ระบายบนจอ (จุดเป็นพิกเซลในกรอบภาพที่แสดง) → เส้นบนภาพเดิม · รัศมีคิดจากขนาดแปรงบนจอเทียบกับภาพเดิม
 * (ภาพแสดงด้วยการหมุน + ย่อขยายเท่ากันทุกแนว วงกลมบนจอจึงเป็นวงกลมบนภาพเดิม) · ไม่มีจุด = null
 */
export function strokeFromScreen(m: Mapper, points: Px[], brush: BrushSettings, erase: boolean): BrushStroke | null {
  const kept = thin(points, MAX_STROKE_POINTS);
  const first = kept[0];
  if (!first) return null;
  const a = m.toSource(first);
  const b = m.toSource({ x: first.x + 1, y: first.y });
  // พิกเซลของภาพเดิมต่อหนึ่งพิกเซลบนจอ
  const scale = Math.hypot((b[0] - a[0]) * m.w, (b[1] - a[1]) * m.h);
  const radius = Math.min(MAX_BRUSH_RADIUS, Math.max(1e-4, ((brush.size / 2) * scale) / Math.max(m.w, m.h)));
  return {
    ...(erase ? { erase: true } : {}),
    radius: round(radius),
    feather: brush.feather,
    flow: brush.flow,
    points: kept.map((p) => {
      const [u, v] = m.toSource(p);
      return [round(u), round(v)];
    }),
  };
}

/** เพิ่มเส้นให้ Mask ได้ไหม (ไม่เกินจำนวนเส้นและจุดที่รับได้) */
export function canAddStroke(mask: EditMask, stroke: BrushStroke): boolean {
  const strokes = mask.strokes ?? [];
  const total = strokes.reduce((n, s) => n + s.points.length, 0) + stroke.points.length;
  return strokes.length < MAX_STROKES && total <= MAX_TOTAL_POINTS;
}
