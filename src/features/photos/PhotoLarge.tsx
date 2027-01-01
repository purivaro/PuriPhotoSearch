import { useEffect, useMemo, useRef, useState, type RefObject } from 'react';
import { Ban, Check, ChevronLeft, ChevronRight, Flag, LayoutGrid, Maximize2, SlidersHorizontal } from 'lucide-react';
import { useViewerOpen } from '@/app/navigation';
import { Button, IconButton } from '@/components/ui/Button';
import { cn } from '@/lib/cn';
import { formatCount } from '@/lib/format';
import { assetUrl } from '@/lib/ipc/client';
import type { Id, PhotoFlag, PhotoResult } from '@/lib/ipc/types';
import { useSettings } from '@/stores/settings';
import { currentIndex } from './largeLogic';
import { aiFlagReason, FlagBadge, flagForKey, useSetPhotoFlags } from './PhotoFlags';
import { PhotoThumb } from './PhotoThumb';
import { EMPTY_SELECTION, isSelected, selectionCount, selectRange, toggle, type Selection } from './selection';
import { useWheelSideways } from './useWheelSideways';
import { isTypingTarget, overlayOpen } from './viewerKeys';

interface PhotoLargeProps {
  items: PhotoResult[];
  /** ชื่อชุดรูปสำหรับ screen reader */
  label: string;
  total: number;
  /** รูปที่ดูอยู่ — อยู่ที่ผู้เรียก จึงยังเป็นรูปเดิมเมื่อสลับไปตารางแล้วกลับมา */
  photoId: Id | null;
  onPhotoChange: (id: Id) => void;
  selection: Selection;
  onSelectionChange: (selection: Selection) => void;
  /** แถบเลือกหลายรูปที่ลอยทับล่างของหน้า */
  selectionBar: RefObject<HTMLElement | null>;
  /** เปิดตัวดูภาพเต็ม (ซูม รายละเอียด ใบหน้า) · edit = เปิดที่หน้าแต่งภาพ */
  onOpen: (photo: PhotoResult, edit?: boolean) => void;
  hasMore: boolean;
  onLoadMore: () => void;
  showEvent?: boolean;
  /** เพิ่งสลับมามุมมองนี้: เลื่อนหน้าให้เห็นรูปเต็มพื้นที่ */
  reveal: boolean;
}

/**
 * มุมมองรูปใหญ่ของรายการรูป: รูปที่ดูอยู่เต็มพื้นที่ ภาพย่อของทุกรูปเรียงอยู่ข้างล่าง
 * ← → เปลี่ยนรูป · P / X / U คัด (แล้วไปรูปถัดไปเอง แบบเดียวกับตัวดูภาพ) · กดที่รูปเพื่อเปิดตัวดูภาพเต็ม · Esc กลับเป็นตาราง
 */
export function PhotoLarge({ items, label, total, photoId, onPhotoChange, selection, onSelectionChange, selectionBar, onOpen, hasMore, onLoadMore, showEvent, reveal }: PhotoLargeProps) {
  const root = useRef<HTMLDivElement>(null);
  const ids = useMemo(() => items.map((p) => p.id), [items]);
  const last = useRef(0);
  const index = currentIndex(ids, photoId, last.current);
  useEffect(() => {
    last.current = index;
  }, [index]);
  const photo = items[index] as PhotoResult;
  const viewerOpen = useViewerOpen();
  const selecting = selectionCount(selection) > 0;
  const setView = useSettings((s) => s.setPhotoView);

  // สูงเท่าพื้นที่ที่เห็นจริงของหน้า: ใต้แถบบนที่ค้างอยู่ และเหนือแถบเลือกหลายรูปที่ลอยอยู่ล่างสุด — เลื่อนลงมาแล้วเห็นทั้งรูปใหญ่และแถวภาพย่อพอดีจอ
  const [room, setRoom] = useState({ page: 0, head: 0, bar: 0 });
  useEffect(() => {
    const scroller = root.current?.closest<HTMLElement>('[data-page-scroll]');
    if (!scroller) return;
    const head = scroller.querySelector('header');
    const bar = selecting ? selectionBar.current : null;
    // แถบเลือกห่างขอบล่างและห่างรูปด้านละ 16 px (`bottom-4 mt-4`)
    const measure = () => setRoom({ page: scroller.clientHeight, head: head?.offsetHeight ?? 0, bar: bar ? bar.offsetHeight + 24 : 0 });
    const observer = new ResizeObserver(measure);
    for (const el of [scroller, head, bar]) if (el) observer.observe(el);
    measure();
    return () => observer.disconnect();
  }, [selecting, selectionBar]);
  const { page } = room;
  const height = Math.max(360, page - room.head - 16 - room.bar);

  // โฟกัสมาอยู่ที่กรอบนี้ด้วย: Enter หลังกดลูกศรจึงเปิดรูปที่ดูอยู่ ไม่ใช่กดซ้ำที่ปุ่มซึ่งคลิกไว้ก่อนหน้า
  const show = () => {
    root.current?.focus({ preventScroll: true });
    root.current?.scrollIntoView({ block: 'start', behavior: 'smooth' });
  };
  const revealOnce = useRef(reveal);
  useEffect(() => {
    if (!revealOnce.current || page === 0) return;
    revealOnce.current = false;
    show();
  }, [page]);

  // ใกล้ท้ายของที่โหลดแล้ว: โหลดหน้าถัดไปรอไว้
  const more = useRef(onLoadMore);
  more.current = onLoadMore;
  useEffect(() => {
    if (hasMore && index >= items.length - 12) more.current();
  }, [hasMore, index, items.length]);

  // ผลการคัดเห็นทันทีก่อนรายการโหลดใหม่ · รายการใหม่มาแล้วใช้ค่าจากรายการ
  const [pending, setPending] = useState<{ id: Id; flag: PhotoFlag | null } | null>(null);
  useEffect(() => setPending(null), [items]);
  const flag = pending?.id === photo.id ? pending.flag : photo.flag;
  const setFlags = useSetPhotoFlags();

  // กดแป้นถี่กว่าที่ React วาดทัน: ทุกครั้งต้องนับจากรูปล่าสุดที่สั่งไป ไม่ใช่รูปที่ยังวาดค้างอยู่
  const now = useRef(index);
  now.current = index;
  const go = (to: number) => {
    const next = items[to];
    if (!next) return;
    now.current = to;
    onPhotoChange(next.id);
  };
  const applyFlag = (value: PhotoFlag | null, advance: boolean) => {
    const target = items[now.current];
    if (!target) return;
    setPending({ id: target.id, flag: value });
    setFlags.mutate({ selection: { kind: 'explicit', photoIds: [target.id] }, flag: value });
    if (advance) go(now.current + 1);
  };

  const onKey = useRef<(e: KeyboardEvent) => void>(() => {});
  onKey.current = (e) => {
    if (viewerOpen || e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey || isTypingTarget(e.target) || overlayOpen()) return;
    const value = flagForKey(e);
    if (value !== undefined) applyFlag(value, value !== null);
    else if (e.key === 'ArrowRight') go(now.current + 1);
    else if (e.key === 'ArrowLeft') go(now.current - 1);
    else if (e.key === 'Home') go(0);
    else if (e.key === 'End') go(items.length - 1);
    else if (e.key === 'Escape') {
      // มีรูปที่เลือกอยู่: Esc ล้างที่เลือกก่อน แบบเดียวกับตาราง
      e.preventDefault();
      if (selecting) onSelectionChange(EMPTY_SELECTION);
      else setView('grid');
      return;
    } else if (e.key === 'Enter' && (e.target === document.body || e.target === root.current)) onOpen(photo);
    else return;
    e.preventDefault();
    show();
  };
  useEffect(() => {
    const listen = (e: KeyboardEvent) => onKey.current(e);
    window.addEventListener('keydown', listen);
    return () => window.removeEventListener('keydown', listen);
  }, []);

  return (
    <div
      ref={root}
      tabIndex={-1}
      role="region"
      aria-label={label}
      data-testid="photo-large"
      data-photo-id={photo.id}
      className="flex flex-col overflow-hidden rounded-2xl bg-viewer outline-none"
      style={{ height, scrollMarginTop: room.head + 8 }}
    >
      <div className="flex min-h-12 shrink-0 items-center gap-2 px-3 text-white">
        <p className="min-w-0 flex-1 truncate text-[14px]" aria-live="polite">
          <span className="text-white/70 tabular-nums" data-testid="photo-large-position">
            {formatCount(index + 1)} / {formatCount(Math.max(total, items.length))}
          </span>
          <span className="ml-3 font-semibold" data-testid="photo-large-filename">
            {photo.filename}
          </span>
          {showEvent && <span className="ml-2 text-white/70">{photo.eventTitle}</span>}
        </p>
        <FlagButton value="pick" flag={flag} onSet={(v) => applyFlag(v, false)} />
        <FlagButton value="reject" flag={flag} onSet={(v) => applyFlag(v, false)} />
        <span className="mx-1 h-5 w-px bg-white/20" aria-hidden />
        <Button
          size="sm"
          icon={<SlidersHorizontal className="size-4" aria-hidden />}
          disabled={!photo.available || photo.width <= 0}
          title={photo.available ? undefined : 'แต่งภาพได้เมื่อไฟล์ต้นฉบับพร้อม'}
          onClick={() => onOpen(photo, true)}
          data-testid="photo-large-edit"
        >
          แต่งภาพ
        </Button>
        <IconButton size="sm" tone="onDark" label="เปิดตัวดูภาพเต็ม (Enter) — ซูม รายละเอียด ใบหน้า" onClick={() => onOpen(photo)} data-testid="photo-large-open">
          <Maximize2 className="size-4" aria-hidden />
        </IconButton>
        {/* ปุ่มสลับมุมมองของหน้าเลื่อนพ้นจอไปแล้วเมื่ออยู่ในมุมมองนี้ จึงต้องมีทางกลับอยู่ในกรอบเอง */}
        <Button size="sm" icon={<LayoutGrid className="size-4" aria-hidden />} title="กลับไปดูเป็นตาราง (Esc)" onClick={() => setView('grid')} data-testid="photo-large-grid">
          ตาราง
        </Button>
      </div>

      <div className="relative min-h-0 flex-1">
        <BigImage key={`${photo.id}:${photo.editId ?? photo.revisionId}`} photo={photo} near={[items[index + 1], items[index - 1]]} onOpen={() => onOpen(photo)} />
        {flag && (
          <span
            className={cn(
              'pointer-events-none absolute top-2 left-3 inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-[13px] font-semibold text-white shadow-card',
              flag === 'pick' ? 'bg-ok' : 'bg-black/70',
            )}
            data-testid="photo-large-flag"
          >
            {flag === 'pick' ? <Flag className="size-3.5" fill="currentColor" aria-hidden /> : <Ban className="size-3.5" aria-hidden />}
            {photo.flagAi && !pending ? 'AI ' : ''}
            {flag === 'pick' ? 'เลือกไว้' : 'ไม่เอา'}
            {photo.flagAi && !pending && <span className="font-normal opacity-90">· {aiFlagReason(photo.flagAi)}</span>}
          </span>
        )}
        <Arrow side="left" disabled={index === 0} onClick={() => go(index - 1)} />
        <Arrow side="right" disabled={index >= items.length - 1} onClick={() => go(index + 1)} />
      </div>

      <Strip
        items={items}
        index={index}
        selection={selection}
        onPick={(i, event) => {
          const target = items[i] as PhotoResult;
          // Shift/⌘+คลิก = เลือกหลายรูป แบบเดียวกับตาราง
          if (event.shiftKey) onSelectionChange(selectRange(selection, ids, target.id));
          else if (event.metaKey || event.ctrlKey) onSelectionChange(toggle(selection, target.id));
          else go(i);
        }}
        onToggle={(id, shift) => onSelectionChange(shift ? selectRange(selection, ids, id) : toggle(selection, id))}
        onNearEnd={() => {
          if (hasMore) onLoadMore();
        }}
      />
    </div>
  );
}

function FlagButton({ value, flag, onSet }: { value: PhotoFlag; flag: PhotoFlag | null; onSet: (flag: PhotoFlag | null) => void }) {
  const on = flag === value;
  const Icon = value === 'pick' ? Flag : Ban;
  const label = value === 'pick' ? (on ? 'เลือกไว้แล้ว — กดอีกครั้งเพื่อล้าง (U)' : 'เลือกรูปนี้ (P)') : on ? 'ไม่เอาแล้ว — กดอีกครั้งเพื่อล้าง (U)' : 'ไม่เอารูปนี้ (X) — ไฟล์ไม่ถูกลบ';
  return (
    <IconButton
      size="sm"
      tone="onDark"
      label={label}
      aria-pressed={on}
      onClick={() => onSet(on ? null : value)}
      data-testid={`photo-large-${value}`}
      className={cn('border', on ? (value === 'pick' ? 'border-ok bg-ok text-white hover:bg-ok' : 'border-white bg-white text-black hover:bg-white hover:text-black') : 'border-white/30')}
    >
      <Icon className="size-4" fill={on && value === 'pick' ? 'currentColor' : 'none'} aria-hidden />
    </IconButton>
  );
}

function Arrow({ side, disabled, onClick }: { side: 'left' | 'right'; disabled: boolean; onClick: () => void }) {
  if (disabled) return null;
  const Icon = side === 'left' ? ChevronLeft : ChevronRight;
  return (
    <button
      type="button"
      aria-label={side === 'left' ? 'รูปก่อนหน้า' : 'รูปถัดไป'}
      title={side === 'left' ? 'รูปก่อนหน้า (←)' : 'รูปถัดไป (→)'}
      onClick={onClick}
      data-testid={`photo-large-${side === 'left' ? 'prev' : 'next'}`}
      className={cn(
        'absolute top-1/2 flex size-11 -translate-y-1/2 items-center justify-center rounded-full bg-black/45 text-white opacity-70 hover:bg-black/65 hover:opacity-100 focus-visible:opacity-100',
        side === 'left' ? 'left-3' : 'right-3',
      )}
    >
      <Icon className="size-6" aria-hidden />
    </button>
  );
}

/** ภาพย่อขึ้นทันที แล้วภาพใหญ่ทับเมื่อโหลดเสร็จ · กดลูกศรค้างผ่านไปเร็ว ๆ ไม่ขอภาพใหญ่ของทุกรูปที่ผ่าน */
function BigImage({ photo, near, onOpen }: { photo: PhotoResult; near: (PhotoResult | undefined)[]; onOpen: () => void }) {
  const [state, setState] = useState<'waiting' | 'loading' | 'ready' | 'failed'>('waiting');
  useEffect(() => {
    const t = setTimeout(() => setState((s) => (s === 'waiting' ? 'loading' : s)), 90);
    return () => clearTimeout(t);
  }, []);
  const latest = useRef(near);
  latest.current = near;
  useEffect(() => {
    if (state !== 'ready') return;
    for (const p of latest.current) if (p?.available) new Image().src = assetUrl('photo', p.id, p.editId ?? p.revisionId);
  }, [state]);
  return (
    <button type="button" onClick={onOpen} aria-label={`เปิด ${photo.filename} ในตัวดูภาพเต็ม`} className="absolute inset-0 cursor-zoom-in focus-visible:outline-2 focus-visible:outline-offset-[-4px] focus-visible:outline-action">
      <PhotoThumb photo={photo} fit="contain" className="absolute inset-0 size-full bg-transparent" />
      {state !== 'waiting' && state !== 'failed' && (
        <img
          src={assetUrl('photo', photo.id, photo.editId ?? photo.revisionId)}
          alt=""
          draggable={false}
          data-sharp={state}
          onLoad={() => setState('ready')}
          onError={() => setState('failed')}
          className={cn('absolute inset-0 size-full object-contain', state !== 'ready' && 'opacity-0')}
        />
      )}
      {state === 'failed' && (
        <span className="absolute bottom-3 left-1/2 -translate-x-1/2 rounded-lg bg-black/70 px-3 py-1.5 text-[13px] text-white">เปิดไฟล์เต็มไม่ได้ — ที่เห็นคือภาพย่อ</span>
      )}
    </button>
  );
}

interface StripProps {
  items: PhotoResult[];
  index: number;
  selection: Selection;
  onPick: (index: number, event: React.MouseEvent) => void;
  onToggle: (id: Id, shift: boolean) => void;
  onNearEnd: () => void;
}

/** ภาพย่อของทุกรูปที่โหลดแล้ว: รูปที่ดูอยู่มีกรอบและเลื่อนมาอยู่กลางแถวเอง */
function Strip({ items, index, selection, onPick, onToggle, onNearEnd }: StripProps) {
  const list = useRef<HTMLUListElement>(null);
  useWheelSideways(list, list);
  const placed = useRef(false);
  useEffect(() => {
    const el = list.current;
    const item = el?.children[index] as HTMLElement | undefined;
    if (!el || !item) return;
    const left = item.offsetLeft - (el.clientWidth - item.offsetWidth) / 2;
    // เปิดมาครั้งแรกหรือข้ามไปไกล: ไปถึงเลย ไม่เลื่อนผ่านทุกรูป
    const far = !placed.current || Math.abs(left - el.scrollLeft) > el.clientWidth * 2;
    placed.current = true;
    el.scrollTo({ left, behavior: far ? 'auto' : 'smooth' });
  }, [index]);
  const anySelected = selectionCount(selection) > 0;
  return (
    <ul
      ref={list}
      aria-label="รูปทั้งหมดในชุดนี้"
      data-testid="photo-large-strip"
      onScroll={(e) => {
        const el = e.currentTarget;
        if (el.scrollLeft + el.clientWidth > el.scrollWidth - 800) onNearEnd();
      }}
      className="scroll-thin relative flex shrink-0 gap-2 overflow-x-auto px-3 pt-2 pb-2"
    >
      {items.map((p, i) => {
        const selected = isSelected(selection, p.id);
        return (
          <li key={p.id} className="group relative shrink-0">
            <button
              type="button"
              aria-label={`ดู ${p.filename}`}
              aria-current={i === index || undefined}
              title={p.filename}
              onClick={(e) => onPick(i, e)}
              data-testid="photo-large-thumb"
              data-photo-id={p.id}
              className={cn(
                'relative block h-[76px] w-[114px] overflow-hidden rounded-lg bg-white/5 focus-visible:outline-2 focus-visible:outline-action',
                i === index ? 'ring-[3px] ring-brand' : 'opacity-75 hover:opacity-100',
              )}
            >
              <PhotoThumb photo={p} focusAspect={3 / 2} className={cn('size-full', p.flag === 'reject' && 'opacity-40')} />
              {p.flag && (
                <span className="absolute top-1 right-1">
                  <FlagBadge flag={p.flag} compact ai={p.flagAi} />
                </span>
              )}
            </button>
            <button
              type="button"
              role="checkbox"
              aria-checked={selected}
              aria-label={`เลือกรูป ${p.filename}`}
              onClick={(e) => onToggle(p.id, e.shiftKey)}
              data-testid="photo-large-select"
              className={cn(
                'absolute top-1 left-1 flex size-5 items-center justify-center rounded border-2',
                selected ? 'border-action bg-action text-on-action' : 'border-white bg-black/35 text-transparent',
                !selected && !anySelected && 'opacity-0 group-hover:opacity-100 focus-visible:opacity-100',
              )}
            >
              <Check className="size-3.5" strokeWidth={3} aria-hidden />
            </button>
          </li>
        );
      })}
    </ul>
  );
}
