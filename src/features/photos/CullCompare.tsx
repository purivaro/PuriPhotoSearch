import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Ban, Check, ChevronLeft, ChevronRight, Pin } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { cn } from '@/lib/cn';
import { formatCount } from '@/lib/format';
import { assetUrl } from '@/lib/ipc/client';
import type { Id } from '@/lib/ipc/types';
import { columnsFor, type CullPhoto, type CullSet } from './cullLogic';

const GAP = 10;

interface CullCompareProps {
  sets: CullSet[];
  filenames: Record<Id, string>;
  index: number;
  /** ไปชุดที่มีรูปนี้ */
  onGo: (photoId: Id) => void;
  changes: ReadonlyMap<Id, boolean>;
  onToggle: (id: Id, ai: boolean) => void;
}

/**
 * มุมมองเทียบรูปใหญ่ทีละชุด: ใบที่ตรึงอยู่ซ้ายสุด ใบที่เหลือเลื่อนซ้ายขวามาเทียบ (ล้อเมาส์ก็ได้) เก็บได้หลายใบต่อชุด
 * แถวล่างเป็นภาพย่อของทุกชุด กดเพื่อข้ามไป
 */
export function CullCompare({ sets, filenames, index, onGo, changes, onToggle }: CullCompareProps) {
  const set = sets[index] as CullSet;
  const root = useRef<HTMLDivElement>(null);
  // ใบที่ผู้ใช้ตรึงเองของแต่ละชุด (คีย์ = ใบแรกของชุด) — ไม่ได้ตรึงเอง = ใบที่ AI เก็บ
  const [pins, setPins] = useState<ReadonlyMap<Id, Id>>(new Map());
  const setKey = set.photos[0]?.id ?? '';
  const go = (to: number) => {
    const first = sets[to]?.photos[0];
    if (first) onGo(first.id);
  };

  // รูปใหญ่ของชุดถัดไปโหลดรอไว้ กดถัดไปแล้วเห็นชัดทันที
  useEffect(() => {
    const t = setTimeout(() => {
      for (const p of sets[index + 1]?.photos.slice(0, 3) ?? []) new Image().src = assetUrl('photo', p.id);
    }, 500);
    return () => clearTimeout(t);
  }, [sets, index]);

  const buttons = () => [...(root.current?.querySelectorAll<HTMLButtonElement>('[data-cull-photo]') ?? [])];
  const show = (button: HTMLButtonElement | undefined) => {
    button?.focus({ preventScroll: true });
    button?.scrollIntoView({ behavior: 'smooth', block: 'nearest', inline: 'nearest' });
  };
  const onKey = useRef<(e: KeyboardEvent) => void>(() => {});
  onKey.current = (e) => {
    const target = e.target as HTMLElement | null;
    // ช่องเลือกใช้ลูกศรของตัวเอง (แท็บรับเฉพาะ ← → และกันไว้เองแล้ว) · กล่องยืนยันที่เปิดซ้อนอยู่ไม่ใช่ของมุมมองนี้
    if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey || target?.closest('select, input, [role="alertdialog"]')) return;
    const list = buttons();
    const at = list.indexOf(document.activeElement as HTMLButtonElement);
    if (e.code === 'ArrowRight' || e.code === 'ArrowLeft') show(list[at < 0 ? 0 : Math.max(0, Math.min(list.length - 1, at + (e.code === 'ArrowRight' ? 1 : -1)))]);
    else if (e.code === 'ArrowDown' || e.code === 'PageDown') go(index + 1);
    else if (e.code === 'ArrowUp' || e.code === 'PageUp') go(index - 1);
    else if (/^(Digit|Numpad)[1-9]$/.test(e.code)) {
      const button = list.find((b) => b.dataset.cullPhoto === e.code.slice(-1));
      button?.click();
      show(button);
    } else return;
    e.preventDefault();
  };
  useEffect(() => {
    const listen = (e: KeyboardEvent) => onKey.current(e);
    window.addEventListener('keydown', listen);
    return () => window.removeEventListener('keydown', listen);
  }, []);

  const pinned = set.kind === 'similar' ? (set.photos.find((p) => p.id === pins.get(setKey)) ?? set.photos[0]) : undefined;
  const kept = set.photos.filter((p) => changes.get(p.id) ?? p.ai).length;

  return (
    <div ref={root} className="flex min-h-[320px] flex-1 flex-col gap-3" data-testid="cull-compare">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <p className="text-[15px] font-semibold text-ink" aria-live="polite" data-testid="cull-set-title">
          {set.kind === 'blurry' ? 'รูปที่เบลอ' : 'รูปที่ถ่ายซ้ำ'} ชุดที่ {formatCount(index + 1)} จาก {formatCount(sets.length)}
          <span className="ml-2 font-normal text-muted">
            เก็บ {formatCount(kept)} จาก {formatCount(set.photos.length)} รูป
          </span>
        </p>
        <p className="text-[13px] text-muted">กดที่รูปเพื่อเก็บหรือไม่เอา เก็บหลายใบก็ได้ · ← → เลือกรูป · เลข 1–9 เก็บ/ไม่เอา</p>
        <div className="ml-auto flex gap-2">
          <Button size="sm" icon={<ChevronLeft className="size-4" aria-hidden />} disabled={index === 0} onClick={() => go(index - 1)} aria-keyshortcuts="ArrowUp PageUp" data-testid="cull-set-prev">
            ชุดก่อน
            <Key>↑</Key>
          </Button>
          <Button size="sm" variant="outline" disabled={index >= sets.length - 1} onClick={() => go(index + 1)} aria-keyshortcuts="ArrowDown PageDown" data-testid="cull-set-next">
            ชุดถัดไป
            <Key>↓</Key>
            <ChevronRight className="size-4" aria-hidden />
          </Button>
        </div>
      </div>
      {/* key: ชุดใหม่เริ่มจากซ้ายสุดเสมอ */}
      <Stage
        key={setKey}
        photos={set.photos}
        filenames={filenames}
        pinned={pinned}
        blurry={set.kind === 'blurry'}
        onPin={(id) => setPins((prev) => new Map(prev).set(setKey, id))}
        changes={changes}
        onToggle={onToggle}
      />
      <SetStrip sets={sets} index={index} changes={changes} onPick={onGo} />
    </div>
  );
}

/** แป้นลัดบนปุ่ม */
function Key({ children }: { children: string }) {
  return (
    <kbd className="rounded-md border border-line bg-sunken px-1.5 font-sans text-[12px] font-semibold text-muted" aria-hidden>
      {children}
    </kbd>
  );
}

interface StageProps {
  photos: CullPhoto[];
  filenames: Record<Id, string>;
  pinned: CullPhoto | undefined;
  blurry: boolean;
  onPin: (id: Id) => void;
  changes: ReadonlyMap<Id, boolean>;
  onToggle: (id: Id, ai: boolean) => void;
}

function Stage({ photos, filenames, pinned, blurry, onPin, changes, onToggle }: StageProps) {
  const box = useRef<HTMLDivElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [aspect, setAspect] = useState(1.5);
  const [more, setMore] = useState({ left: false, right: false });
  const rest = photos.filter((p) => p !== pinned);

  const measure = () => {
    const el = scroller.current;
    if (!el) return;
    const left = el.scrollLeft > 4;
    const right = el.scrollLeft + el.clientWidth < el.scrollWidth - 4;
    setMore((m) => (m.left === left && m.right === right ? m : { left, right }));
  };
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const observer = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    observer.observe(el);
    setSize({ w: el.clientWidth, h: el.clientHeight });
    return () => observer.disconnect();
  }, []);

  // ความสูงของภาพ = พื้นที่ทั้งหมดลบแถบชื่อใต้ภาพ
  const columns = columnsFor(size.w, size.h - 48, aspect, photos.length);
  const overflow = photos.length > columns;
  const slot = (size.w - GAP * (columns - 1)) / columns;
  // มีรูปล้นออกไป: แคบลงเล็กน้อยให้เห็นขอบของใบถัดไป จะได้รู้ว่าเลื่อนได้
  const width = overflow ? slot * 0.94 : slot;
  useLayoutEffect(measure, [width, photos.length, pinned]);

  // ล้อเมาส์ขึ้นลง = เลื่อนซ้ายขวา (ต้องเป็น listener แบบไม่ passive จึงจะกันการเลื่อนหน้าต่างได้)
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      const s = scroller.current;
      if (!s || e.ctrlKey || s.scrollWidth <= s.clientWidth) return;
      // ปัดแนวนอนบนรูปที่เลื่อนได้: เบราว์เซอร์เลื่อนให้เองอยู่แล้ว
      if (Math.abs(e.deltaX) >= Math.abs(e.deltaY) && s.contains(e.target as Node)) return;
      e.preventDefault();
      const delta = Math.abs(e.deltaY) > Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
      s.scrollLeft += delta * (e.deltaMode === 1 ? 32 : 1);
    };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => el.removeEventListener('wheel', wheel);
  }, []);
  const slide = (direction: 1 | -1) => scroller.current?.scrollBy({ left: direction * (width + GAP), behavior: 'smooth' });

  const card = (p: CullPhoto) => (
    <BigPhoto
      key={p.id}
      photo={p}
      filename={filenames[p.id] ?? ''}
      // เลขประจำรูปในชุด: ตรึงใบอื่นแล้วเลขไม่เปลี่ยน
      number={photos.indexOf(p) + 1}
      width={width}
      blurry={blurry}
      pin={pinned && overflow ? (p === pinned ? 'pinned' : 'free') : null}
      onPin={() => {
        onPin(p.id);
        scroller.current?.scrollTo({ left: 0 });
      }}
      changed={changes.has(p.id)}
      keep={changes.get(p.id) ?? p.ai}
      onToggle={() => onToggle(p.id, p.ai)}
      onAspect={p === photos[0] ? setAspect : undefined}
    />
  );

  return (
    <div ref={box} className="relative flex min-h-0 flex-1" style={{ gap: GAP }} data-testid="cull-stage" data-columns={columns}>
      {size.w > 0 && (
        <>
          {pinned && card(pinned)}
          {rest.length > 0 && (
            <div className="relative min-w-0 flex-1">
              <div ref={scroller} onScroll={measure} className="flex h-full overflow-x-auto overflow-y-hidden [scrollbar-width:none] [&::-webkit-scrollbar]:hidden" style={{ gap: GAP }} data-testid="cull-scroller">
                {rest.map(card)}
              </div>
              {more.left && <Slide side="left" onClick={() => slide(-1)} />}
              {more.right && <Slide side="right" onClick={() => slide(1)} />}
            </div>
          )}
        </>
      )}
    </div>
  );
}

function Slide({ side, onClick }: { side: 'left' | 'right'; onClick: () => void }) {
  const Icon = side === 'left' ? ChevronLeft : ChevronRight;
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={side === 'left' ? 'เลื่อนไปรูปทางซ้าย' : 'เลื่อนไปรูปทางขวา'}
      data-testid={`cull-slide-${side}`}
      className={cn(
        'absolute top-1/2 inline-flex size-11 -translate-y-1/2 items-center justify-center rounded-full bg-black/65 text-white shadow-pop hover:bg-black/85 focus-visible:outline-2 focus-visible:outline-action',
        side === 'left' ? 'left-2' : 'right-2',
      )}
    >
      <Icon className="size-6" aria-hidden />
    </button>
  );
}

interface BigPhotoProps {
  photo: CullPhoto;
  filename: string;
  number: number;
  width: number;
  blurry: boolean;
  /** null = เห็นครบทุกใบอยู่แล้ว ไม่ต้องตรึง */
  pin: 'pinned' | 'free' | null;
  onPin: () => void;
  keep: boolean;
  changed: boolean;
  onToggle: () => void;
  onAspect?: (aspect: number) => void;
}

function BigPhoto({ photo, filename, number, width, blurry, pin, onPin, keep, changed, onToggle, onAspect }: BigPhotoProps) {
  const [sharp, setSharp] = useState<'loading' | 'ready' | 'failed'>('loading');
  const notes = [photo.ai && (photo.own ? 'เลือกเองไว้' : 'AI แนะนำ'), photo.eyesShut && 'ตาหลับ', blurry && 'เบลอ', changed && 'เปลี่ยนเอง', sharp === 'failed' && 'เปิดไฟล์เต็มไม่ได้'].filter(Boolean).join(' · ');
  return (
    <div className={cn('flex h-full shrink-0 flex-col overflow-hidden rounded-xl border-2 bg-sunken', keep ? 'border-ok' : 'border-line')} style={{ width }}>
      <button
        type="button"
        data-cull-photo={number}
        data-photo-id={photo.id}
        data-testid={keep ? 'cull-big-keep' : 'cull-big-drop'}
        aria-pressed={keep}
        aria-label={`รูปที่ ${number} ${filename} ${keep ? 'เก็บ' : 'ไม่เอา'}${notes ? ` (${notes})` : ''}`}
        title={keep ? 'กดเพื่อไม่เอารูปนี้' : 'กดเพื่อเก็บรูปนี้'}
        onClick={onToggle}
        className="relative min-h-0 w-full flex-1 focus-visible:outline-2 focus-visible:outline-offset-[-4px] focus-visible:outline-action"
      >
        {/* ภาพย่อขึ้นทันที แล้วภาพใหญ่ทับเมื่อโหลดเสร็จ */}
        <img
          src={assetUrl('thumb', photo.id)}
          alt=""
          draggable={false}
          onLoad={(e) => onAspect?.(e.currentTarget.naturalWidth / e.currentTarget.naturalHeight)}
          className="absolute inset-0 size-full object-contain"
        />
        <img
          src={assetUrl('photo', photo.id)}
          alt=""
          loading="lazy"
          decoding="async"
          draggable={false}
          data-sharp={sharp}
          onLoad={() => setSharp('ready')}
          onError={() => setSharp('failed')}
          className={cn('absolute inset-0 size-full object-contain', sharp !== 'ready' && 'opacity-0')}
        />
      </button>
      <div className="flex h-11 shrink-0 items-center gap-2 px-2.5 text-[13px]">
        <span className={cn('inline-flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 font-semibold text-white', keep ? 'bg-ok' : 'bg-black/65')}>
          {keep ? <Check className="size-3.5" aria-hidden /> : <Ban className="size-3.5" aria-hidden />}
          {number} {keep ? 'เก็บ' : 'ไม่เอา'}
        </span>
        {/* สองบรรทัด: คอลัมน์แคบก็ยังเห็นทั้งชื่อไฟล์และเหตุผล (เช่น ตาหลับ) */}
        <span className="flex min-w-0 flex-col leading-[18px]">
          <span className="truncate text-ink" title={filename} data-testid="cull-filename">
            {filename}
          </span>
          {notes && <span className={cn('truncate text-[12px]', photo.eyesShut ? 'font-semibold text-warn' : 'text-muted')}>{notes}</span>}
        </span>
        {pin === 'pinned' && (
          <span className="ml-auto inline-flex shrink-0 items-center gap-1 text-muted" data-testid="cull-pinned">
            <Pin className="size-3.5" fill="currentColor" aria-hidden /> ตรึงอยู่
          </span>
        )}
        {pin === 'free' && (
          <button
            type="button"
            onClick={onPin}
            title="ตรึงรูปนี้ไว้ซ้ายสุดเพื่อเทียบกับใบอื่น"
            data-testid="cull-pin"
            className="ml-auto inline-flex h-8 shrink-0 items-center gap-1 rounded-lg px-2 font-semibold text-ink hover:bg-surface focus-visible:outline-2 focus-visible:outline-action"
          >
            <Pin className="size-3.5" aria-hidden /> ตรึง
          </button>
        )}
      </div>
    </div>
  );
}

/** ภาพย่อของทุกชุด: ชุดที่ดูอยู่มีกรอบ และเลื่อนมาอยู่กลางแถวเอง (ภาพขนาดคงที่ ตำแหน่งจึงถูกแม้ภาพยังโหลดไม่เสร็จ) */
function SetStrip({ sets, index, changes, onPick }: { sets: CullSet[]; index: number; changes: ReadonlyMap<Id, boolean>; onPick: (id: Id) => void }) {
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => {
    const el = list.current;
    const item = el?.children[index] as HTMLElement | undefined;
    if (el && item) el.scrollTo({ left: item.offsetLeft - (el.clientWidth - item.offsetWidth) / 2, behavior: 'smooth' });
  }, [index]);
  return (
    <ul ref={list} className="relative flex shrink-0 gap-2.5 overflow-x-auto scroll-thin pb-1" aria-label="ทุกชุด" data-testid="cull-strip">
      {sets.map((s, i) => (
        <li key={s.photos[0]?.id} className="shrink-0">
          <button
            type="button"
            onClick={() => onPick(s.photos[0]?.id ?? '')}
            aria-current={i === index ? 'true' : undefined}
            aria-label={`ชุดที่ ${i + 1} มี ${s.photos.length} รูป`}
            data-testid="cull-strip-set"
            className={cn(
              'flex gap-0.5 rounded-lg border-2 p-0.5 focus-visible:outline-2 focus-visible:outline-action',
              i === index ? 'border-action bg-brand-soft' : 'border-transparent opacity-70 hover:opacity-100',
            )}
          >
            {s.photos.slice(0, 6).map((p) => (
              <span key={p.id} className={cn('block overflow-hidden rounded border-b-[3px]', (changes.get(p.id) ?? p.ai) ? 'border-ok' : 'border-transparent')}>
                <img src={assetUrl('thumb', p.id)} alt="" loading="lazy" draggable={false} className="size-12 object-cover" />
              </span>
            ))}
            {s.photos.length > 6 && <span className="self-center px-1 text-[12px] font-semibold text-muted">+{s.photos.length - 6}</span>}
          </button>
        </li>
      ))}
    </ul>
  );
}
