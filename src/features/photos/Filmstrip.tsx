import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Ban, Check, Flag, SlidersHorizontal, Upload, X } from 'lucide-react';
import type { PickedPhotos } from '@/app/navigation';
import { cn } from '@/lib/cn';
import { formatCount } from '@/lib/format';
import type { Id, PhotoFlag } from '@/lib/ipc/types';
import { BarButton } from './BarButton';
import { FILM_ITEM, FILM_PITCH, filmRange } from './filmLogic';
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
  /** คัดไว้แล้วหรือยัง — เห็นทั้งชุดว่าเหลือรูปไหนที่ยังไม่ได้คัด */
  flagOf: (id: Id) => PhotoFlag | null;
  onPick: (id: Id) => void;
  /** รูปที่เลือกไว้ (⌘A · Shift+คลิก · ⌘+คลิก) — ไม่มี = เปิดรูปมาโดยไม่มีชุดผล จึงเลือกไม่ได้ */
  picked?: PickedPhotos;
  onMatchEdit: () => void;
  onExport: () => void;
  /** ใกล้ท้ายของรูปที่โหลดแล้ว: โหลดเพิ่ม */
  onNearEnd: () => void;
  memory: FilmMemory;
}

/**
 * แถวภาพย่อของ "ทุกรูป" ในชุดนี้ใต้ภาพใหญ่ (ตัวดูภาพและหน้าแต่งภาพ): เกินความกว้างก็เลื่อนด้วยล้อเมาส์หรือแถบเลื่อน
 * รูปที่ดูอยู่เลื่อนมากลางเองเมื่อไปรูปอื่นด้วย ← → · สร้างเฉพาะช่องที่เห็น ชุดหลายพันรูปจึงไม่หน่วง
 */
export function Filmstrip({ ids, photoId, srcOf, flagOf, onPick, picked, onMatchEdit, onExport, onNearEnd, memory }: FilmstripProps) {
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
  const count = picked?.count ?? 0;
  return (
    <>
      {picked && count > 0 && <PickedBar picked={picked} others={count - (picked.has(photoId) ? 1 : 0)} onMatchEdit={onMatchEdit} onExport={onExport} />}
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
          {ids.slice(from, to).map((id, k) => {
            const flag = flagOf(id);
            const chosen = count > 0 && picked!.has(id);
            return (
              <li key={id} className="absolute top-1" style={{ left: (from + k) * FILM_PITCH + (FILM_PITCH - FILM_ITEM) / 2 }}>
                <button
                  type="button"
                  aria-label={`${id === photoId ? 'รูปที่กำลังดู' : 'เปิดรูปนี้'}${flag ? ` (${flag === 'pick' ? 'เลือกไว้' : 'ไม่เอา'})` : ''}${chosen ? ' · อยู่ในชุดที่เลือก' : ''}`}
                  aria-current={id === photoId || undefined}
                  data-picked={chosen || undefined}
                  onClick={(e) => {
                    if (picked && e.shiftKey) picked.range(photoId, id);
                    else if (picked && (e.metaKey || e.ctrlKey)) picked.toggle(id, photoId);
                    else onPick(id);
                  }}
                  data-testid="film-thumb"
                  data-photo-id={id}
                  data-flag={flag ?? undefined}
                  style={{ width: FILM_ITEM }}
                  className={cn(
                    'relative block h-[58px] overflow-hidden rounded-lg bg-white/5',
                    id === photoId ? 'ring-[3px] ring-brand' : chosen ? 'ring-2 ring-white/80' : flag === 'reject' ? 'opacity-35 hover:opacity-80' : 'opacity-70 hover:opacity-100',
                  )}
                >
                  <FilmThumb id={id} src={srcOf(id)} loaded={memory.loaded} />
                  {chosen && (
                    <span className="absolute top-1 left-1 flex size-[18px] items-center justify-center rounded-md bg-action text-on-action" aria-hidden>
                      <Check className="size-3" strokeWidth={3.5} />
                    </span>
                  )}
                  {flag && (
                    <span className={cn('absolute top-1 right-1 flex size-[18px] items-center justify-center rounded-md text-white', flag === 'pick' ? 'bg-ok' : 'bg-black/70')} aria-hidden>
                      {flag === 'pick' ? <Flag className="size-2.5" fill="currentColor" /> : <Ban className="size-3" />}
                    </span>
                  )}
                </button>
              </li>
            );
          })}
        </ul>
      </div>
    </>
  );
}

/** รูปที่เลือกไว้ และคำสั่งที่ทำกับทุกรูปที่เลือกพร้อมกัน — คำสั่งอื่นอยู่ในแถบเลือกของตาราง ซึ่งเป็นรูปชุดเดียวกัน */
function PickedBar({ picked, others, onMatchEdit, onExport }: { picked: PickedPhotos; others: number; onMatchEdit: () => void; onExport: () => void }) {
  const box = 'gap-1.5 rounded-lg border border-white/20 px-3';
  return (
    <div role="region" aria-label="รูปที่เลือก" className="flex shrink-0 flex-wrap items-center gap-2 border-t border-white/10 px-3 py-1.5" data-testid="film-picked-bar">
      <p className="mr-1 text-[13px] font-semibold text-white tabular-nums" aria-live="polite" data-testid="film-picked-count">
        เลือก {formatCount(picked.count)} รูป
      </p>
      <BarButton
        tip={others > 0 ? `วางการแต่งของรูปที่กำลังดู ให้อีก ${formatCount(others)} รูปที่เลือก` : 'เลือกรูปอื่นด้วยก่อน'}
        disabled={others === 0}
        onClick={onMatchEdit}
        className={box}
        data-testid="film-match-edit"
      >
        <SlidersHorizontal className="size-4" aria-hidden /> แต่งเหมือนรูปนี้
      </BarButton>
      <BarButton tip={`ส่งออกสำเนาของ ${formatCount(picked.count)} รูปที่เลือก`} onClick={onExport} className={box} data-testid="film-export">
        <Upload className="size-4" aria-hidden /> ส่งออก
      </BarButton>
      <BarButton tip="ล้างที่เลือก" aria-label="ล้างที่เลือก" onClick={picked.clear} className="w-8 rounded-lg" data-testid="film-picked-clear">
        <X className="size-4" aria-hidden />
      </BarButton>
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
