import { useRef, useState } from 'react';
import type { BrushStroke } from '@/lib/ipc/types';
import { strokeFromScreen, type BrushSettings } from './brushes';
import type { Mapper, Px } from './gradients';

interface BrushOverlayProps {
  mapper: Mapper;
  /** มุมซ้ายบนของภาพบนพื้นที่แต่งภาพ: วงแปรงยึดกับตัวชี้ ไม่ใช่กับภาพ (ขยายหรือเลื่อนภาพแล้ววงต้องอยู่ที่เดิม) */
  origin: Px;
  /** กำลังเลื่อนภาพ: ไม่แสดงวงแปรง */
  hidden: boolean;
  brush: BrushSettings;
  /** โหมดที่เลือกไว้: ลบ (กด Option/Alt ค้างตอนเริ่มเส้น = สลับโหมดของเส้นนั้น) */
  erase: boolean;
  onStroke: (stroke: BrushStroke) => void;
}

/**
 * พื้นที่ระบายของ Mask แปรง (DECISIONS ข้อ 46) บนภาพที่แสดง: วงแปรง (ขอบนอก = ขนาด · ขอบในประ = ส่วนที่เริ่มนุ่ม)
 * และเส้นที่กำลังลาก — ปล่อยแล้วส่งเส้นบนภาพเดิมไปให้ Mask แล้วภาพวาดใหม่ด้วยผลจริงจาก Rust
 */
export function BrushOverlay({ mapper, origin, hidden, brush, erase, onStroke }: BrushOverlayProps) {
  const [stroke, setStroke] = useState<{ points: Px[]; erase: boolean } | null>(null);
  // เส้นที่กำลังลาก ฉบับล่าสุดเสมอ — pointermove มาถี่กว่าที่ React วาดใหม่ได้ อ่านจาก state อาจทำจุดหาย
  const live = useRef<{ points: Px[]; erase: boolean } | null>(null);
  const draw = (next: { points: Px[]; erase: boolean } | null) => {
    live.current = next;
    setStroke(next);
  };
  // ตัวชี้บนพื้นที่แต่งภาพ (ไม่ใช่บนภาพ)
  const [pointer, setPointer] = useState<{ p: Px; alt: boolean } | null>(null);
  const hover = pointer && { p: { x: pointer.p.x - origin.x, y: pointer.p.y - origin.y }, alt: pointer.alt };
  const local = (e: React.PointerEvent): Px => {
    const r = e.currentTarget.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };
  // เส้นที่กำลังลาก: ระบายเพิ่ม = แดงโปร่ง (สีเดียวกับบริเวณที่แสดง) · ลบ = ขาวโปร่ง
  const erasing = stroke ? stroke.erase : hover?.alt ? !erase : erase;
  const r = brush.size / 2;
  const inner = r * (1 - brush.feather / 100);

  return (
    <div
      className="absolute inset-0 z-20 cursor-none touch-none"
      data-testid="mask-brush-surface"
      data-erase={erasing ? 'true' : 'false'}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        e.stopPropagation();
        try {
          (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
        } catch {
          // จับ pointer ไม่ได้ (บางอุปกรณ์/บาง webview) — ยังระบายได้ตราบที่ pointer อยู่บนภาพ
        }
        draw({ points: [local(e)], erase: e.altKey ? !erase : erase });
      }}
      onPointerMove={(e) => {
        const p = local(e);
        setPointer({ p: { x: p.x + origin.x, y: p.y + origin.y }, alt: e.altKey });
        const now = live.current;
        const last = now?.points[now.points.length - 1];
        // เก็บจุดเมื่อขยับเกินราวหนึ่งในแปดของแปรง (เส้นเรียบ จุดไม่มากเกิน)
        if (now && last && Math.hypot(p.x - last.x, p.y - last.y) >= Math.max(1.5, brush.size / 8)) {
          draw({ ...now, points: [...now.points, p] });
        }
      }}
      onPointerLeave={() => setPointer(null)}
      onPointerUp={(e) => {
        const now = live.current;
        if (!now) return;
        const end = local(e);
        const last = now.points[now.points.length - 1];
        const points = last && (last.x !== end.x || last.y !== end.y) ? [...now.points, end] : now.points;
        const made = strokeFromScreen(mapper, points, brush, now.erase);
        draw(null);
        if (made) onStroke(made);
      }}
      onPointerCancel={() => draw(null)}
    >
      <svg aria-hidden className="pointer-events-none absolute inset-0 size-full overflow-visible">
        {stroke && (
          <polyline
            points={(stroke.points.length === 1 ? [...stroke.points, ...stroke.points] : stroke.points).map((p) => `${p.x},${p.y}`).join(' ')}
            fill="none"
            stroke={stroke.erase ? 'rgb(255 255 255 / 0.45)' : 'rgb(230 40 60 / 0.45)'}
            strokeWidth={brush.size}
            strokeLinecap="round"
            strokeLinejoin="round"
            data-testid="mask-brush-stroke"
          />
        )}
        {hover && !hidden && (
          <g data-testid="mask-brush-cursor">
            <circle cx={hover.p.x} cy={hover.p.y} r={r + 1.5} fill="none" stroke="black" strokeWidth={1} strokeOpacity={0.5} />
            <circle cx={hover.p.x} cy={hover.p.y} r={r} fill="none" stroke="white" strokeWidth={1.5} strokeOpacity={0.95} />
            {inner > 2 && inner < r - 2 && <circle cx={hover.p.x} cy={hover.p.y} r={inner} fill="none" stroke="white" strokeWidth={1} strokeOpacity={0.8} strokeDasharray="4 4" />}
            {/* เครื่องหมายกลางวง: + ระบายเพิ่ม · − ลบ */}
            {[true, false].map((under) => (
              <g key={String(under)} stroke={under ? 'black' : 'white'} strokeOpacity={under ? 0.5 : 1} strokeWidth={under ? 4 : 2} strokeLinecap="round">
                <line x1={hover.p.x - 5} y1={hover.p.y} x2={hover.p.x + 5} y2={hover.p.y} />
                {!erasing && <line x1={hover.p.x} y1={hover.p.y - 5} x2={hover.p.x} y2={hover.p.y + 5} />}
              </g>
            ))}
          </g>
        )}
      </svg>
    </div>
  );
}
