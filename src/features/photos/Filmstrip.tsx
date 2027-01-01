import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { cn } from '@/lib/cn';
import type { Id } from '@/lib/ipc/types';
import { FILM_ITEM, FILM_PITCH, filmRange } from './largeLogic';
import { useWheelSideways } from './useWheelSideways';

/** สิ่งที่ต้องจำข้ามการสร้างแถวใหม่ (หน้าแต่งภาพสร้างใหม่ทุกครั้งที่ไปรูปอื่น) — เก็บที่ตัวดูภาพ */
export interface FilmMemory {
  /** ภาพย่อล่าสุดที่โหลดได้ของแต่ละรูป */
  loaded: Map<Id, string>;
  /** ตำแหน่งที่เลื่อนไว้ (null = ยังไม่เคยแสดง) */
  left: number | null;
}

interface FilmstripProps {
  ids: Id[];
  photoId: Id;
  srcOf: (id: Id) => string;
  onPick: (id: Id) => void;
  /** ใกล้ท้ายของรูปที่โหลดแล้ว: โหลดเพิ่ม */
  onNearEnd: () => void;
  memory: FilmMemory;
}

/**
 * แถวภาพย่อของ "ทุกรูป" ในชุดนี้ใต้ภาพใหญ่ (ตัวดูภาพและหน้าแต่งภาพ): เกินความกว้างก็เลื่อนด้วยล้อเมาส์หรือแถบเลื่อน
 * รูปที่ดูอยู่เลื่อนมากลางเองเมื่อไปรูปอื่นด้วย ← → · สร้างเฉพาะช่องที่เห็น ชุดหลายพันรูปจึงไม่หน่วง
 */
export function Filmstrip({ ids, photoId, srcOf, onPick, onNearEnd, memory }: FilmstripProps) {
  const box = useRef<HTMLDivElement>(null);
  useWheelSideways(box, box);
  const [view, setView] = useState({ left: memory.left ?? 0, width: 0 });
  const index = ids.indexOf(photoId);
  const full = ids.length * FILM_PITCH;

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    if (memory.left !== null) el.scrollLeft = memory.left;
    const measure = () => setView({ left: el.scrollLeft, width: el.clientWidth });
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    return () => watch.disconnect();
  }, [memory]);

  useEffect(() => {
    const el = box.current;
    if (!el || index < 0) return;
    const left = (index + 0.5) * FILM_PITCH - el.clientWidth / 2;
    // เปิดมาครั้งแรกหรือข้ามไปไกล: ไปถึงเลย ไม่เลื่อนผ่านทุกรูป
    const far = memory.left === null || Math.abs(left - el.scrollLeft) > el.clientWidth * 2;
    memory.left = el.scrollLeft;
    el.scrollTo({ left, behavior: far ? 'auto' : 'smooth' });
  }, [index, memory]);

  const nearEnd = view.width > 0 && view.left + view.width > full - 800;
  const more = useRef(onNearEnd);
  more.current = onNearEnd;
  useEffect(() => {
    if (nearEnd) more.current();
  }, [nearEnd, ids.length]);

  const [from, to] = filmRange(view.left, view.width, ids.length);
  return (
    <div
      ref={box}
      data-testid="filmstrip"
      onScroll={(e) => {
        const el = e.currentTarget;
        memory.left = el.scrollLeft;
        setView({ left: el.scrollLeft, width: el.clientWidth });
      }}
      className="scroll-thin mx-3 shrink-0 overflow-x-auto overflow-y-hidden pt-1 pb-1.5"
    >
      <ul aria-label="รูปทั้งหมดในชุดนี้" className="relative mx-auto h-[66px]" style={{ width: full }}>
        {ids.slice(from, to).map((id, k) => (
          <li key={id} className="absolute top-1" style={{ left: (from + k) * FILM_PITCH + (FILM_PITCH - FILM_ITEM) / 2 }}>
            <button
              type="button"
              aria-label={id === photoId ? 'รูปที่กำลังดู' : 'เปิดรูปนี้'}
              aria-current={id === photoId || undefined}
              onClick={() => onPick(id)}
              data-testid="film-thumb"
              data-photo-id={id}
              style={{ width: FILM_ITEM }}
              className={cn('block h-[58px] overflow-hidden rounded-lg bg-white/5', id === photoId ? 'ring-[3px] ring-brand' : 'opacity-70 hover:opacity-100')}
            >
              <FilmThumb id={id} src={srcOf(id)} loaded={memory.loaded} />
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}

/**
 * ภาพย่อในแถวรูปใกล้เคียง: รูปที่เพิ่งแต่งใช้ภาพเดิมไปก่อนจนภาพย่อใหม่มาถึง (RAW ใช้เวลาเตรียมครู่หนึ่ง) ช่องจึงไม่ว่าง
 * `loaded` = ภาพล่าสุดที่โหลดได้ของแต่ละรูป เก็บที่ตัวดูภาพ เพราะทั้งแถวถูกสร้างใหม่ทุกครั้งที่หน้าแต่งภาพไปรูปอื่น
 */
function FilmThumb({ id, src, loaded }: { id: Id; src: string; loaded: Map<Id, string> }) {
  const [shown, setShown] = useState(loaded.get(id) ?? src);
  const [failed, setFailed] = useState<string | null>(null);
  return (
    <>
      {failed !== shown && <img src={shown} alt="" loading="lazy" draggable={false} className="size-full object-cover" onLoad={() => loaded.set(id, shown)} onError={() => setFailed(shown)} />}
      {shown !== src && <img src={src} alt="" className="hidden" onLoad={() => setShown(src)} />}
    </>
  );
}
