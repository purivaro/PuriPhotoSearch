import { useRef } from 'react';
import { ChevronsLeftRight } from 'lucide-react';
import { cn } from '@/lib/cn';
import { dragLine, type Seen } from './compareLine';

interface CompareSliderProps {
  /** ส่วนของภาพที่เห็นบนพื้นที่แต่งภาพ (พิกเซล) — เส้นอยู่ในส่วนนี้เสมอแม้ขยายภาพอยู่ */
  seen: Seen;
  /** ตำแหน่งเส้น 0–1 ของส่วนที่เห็น */
  at: number;
  onMove: (at: number) => void;
}

const NUDGE = 0.02;

/** เส้นเทียบก่อน–หลังแต่ง (DECISIONS ข้อ 94): ซ้ายของเส้น = ก่อนปรับ ขวา = ที่แต่งอยู่ · จับตรงไหนของเส้นก็ลากได้ ภาพไม่เลื่อนตาม */
export function CompareSlider({ seen, at, onMove }: CompareSliderProps) {
  // ระยะจากเส้นถึงจุดที่จับ: เริ่มลากแล้วเส้นไม่กระโดดมาที่เมาส์
  const grab = useRef<{ pointer: number; at: number } | null>(null);
  const x = seen.x + seen.w * at;
  const drop = () => {
    grab.current = null;
  };
  return (
    <>
      <span aria-hidden className="pointer-events-none absolute z-30 rounded-full bg-black/60 px-2.5 py-0.5 text-[12.5px] font-semibold text-white" style={{ left: seen.x + 10, top: seen.y + 10, opacity: seen.w * at < 64 ? 0 : 1 }}>
        ก่อน
      </span>
      <span aria-hidden className="pointer-events-none absolute z-30 -translate-x-full rounded-full bg-black/60 px-2.5 py-0.5 text-[12.5px] font-semibold text-white" style={{ left: seen.x + seen.w - 10, top: seen.y + 10, opacity: seen.w * (1 - at) < 64 ? 0 : 1 }}>
        หลัง
      </span>
      <div
        role="slider"
        tabIndex={0}
        aria-label="เส้นเทียบก่อนและหลังแต่ง"
        aria-orientation="horizontal"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(at * 100)}
        aria-valuetext={`เห็นภาพก่อนแต่ง ${Math.round(at * 100)}% จากทางซ้าย`}
        className="group absolute z-30 flex w-7 -translate-x-1/2 cursor-ew-resize touch-none items-center justify-center outline-none"
        style={{ left: x, top: seen.y, height: seen.h }}
        // ลากด้วยเมาส์แล้วโฟกัสไม่ค้างที่เส้น: ← → ยังไปรูปก่อนหน้า/ถัดไป (เลื่อนเส้นด้วยแป้น = กด Tab มาที่เส้น)
        onMouseDown={(e) => e.preventDefault()}
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          e.stopPropagation();
          e.currentTarget.setPointerCapture(e.pointerId);
          grab.current = { pointer: e.clientX, at };
        }}
        onPointerMove={(e) => {
          if (!grab.current) return;
          e.stopPropagation();
          onMove(dragLine(grab.current.at, e.clientX - grab.current.pointer, seen.w));
        }}
        onPointerUp={drop}
        onPointerCancel={drop}
        onLostPointerCapture={drop}
        // ดับเบิลคลิกที่เส้น = กลับมากลางภาพ (ไม่ใช่การขยายภาพ)
        onDoubleClick={(e) => {
          e.stopPropagation();
          onMove(0.5);
        }}
        onKeyDown={(e) => {
          const step = e.key === 'ArrowLeft' ? -NUDGE : e.key === 'ArrowRight' ? NUDGE : 0;
          if (!step || e.metaKey || e.ctrlKey || e.altKey) return;
          // ลูกศรตอนโฟกัสอยู่ที่เส้น = เลื่อนเส้น ไม่ใช่ไปรูปถัดไป
          e.preventDefault();
          e.stopPropagation();
          onMove(dragLine(at, step * seen.w, seen.w));
        }}
        data-testid="editor-compare-line"
      >
        <span aria-hidden className="absolute inset-y-0 left-1/2 w-0.5 -translate-x-1/2 bg-white shadow-[0_0_0_1px_rgba(0,0,0,0.25)]" />
        <span
          aria-hidden
          className={cn(
            'relative flex size-10 shrink-0 items-center justify-center rounded-full border-2 border-white bg-black/60 text-white shadow-lg transition-transform',
            'group-hover:scale-110 group-focus-visible:ring-4 group-focus-visible:ring-white/50 motion-reduce:transition-none',
          )}
        >
          <ChevronsLeftRight className="size-5" />
        </span>
      </div>
    </>
  );
}
