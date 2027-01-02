import { useContext, useEffect, useLayoutEffect, useMemo, useRef } from 'react';
import { Star } from 'lucide-react';
import { cn } from '@/lib/cn';
import type { CoverFocus, EditSettings, Filter, Id, PreviewRequest, PreviewSource } from '@/lib/ipc/types';
import { useRemembered } from '@/lib/useRemembered';
import { coverPosition } from '@/features/events/coverFocus';
import { SliderRow } from './AdjustControls';
import { FULL } from './editGeometry';
import { ALL_FILTERS, FILTER_GROUPS, filterName, startAmount, type FilterGroupKey, type FilterItem } from './filters';
import { KeySliderContext } from './keySliders';
import { usePreviewImages } from './usePreviewImages';

/** ด้านสั้นของภาพย่อ (พิกเซล): ช่องกว้างราว 88 px บนจอ Retina · ด้านยาวไม่เกินที่ Rust รับ */
const SHORT = 176;
const LONGEST = 640;
/** ชี้ค้างเท่านี้จึงลองบนภาพใหญ่: เลื่อนเมาส์ผ่านหลายช่องแล้วภาพไม่กะพริบตาม */
const HOVER_DELAY = 120;
const AMOUNT_ID = 'editor-filter-amount';

// ช่อง "ไม่ใส่" ใช้ฟิลเตอร์ที่ความแรง 0 = ภาพที่แต่งไว้ก่อนใส่ฟิลเตอร์ · ที่เหลือเรียงตาม ALL_FILTERS
const LOOKS: Filter[] = [{ id: ALL_FILTERS[0]!.id, amount: 0 }, ...ALL_FILTERS.map(({ id }) => ({ id, amount: startAmount(id) }))];

type View = 'all' | 'starred' | FilterGroupKey;
const VIEWS: { key: View; label: string }[] = [{ key: 'all', label: 'ทั้งหมด' }, { key: 'starred', label: 'โปรด' }, ...FILTER_GROUPS];

interface FilterPanelProps {
  photoId: Id;
  source: PreviewSource;
  settings: EditSettings;
  /** false = เพิ่งมาถึงรูปนี้ ยังไม่ขอภาพย่อ */
  settled: boolean;
  /** ขนาดของภาพที่แต่งแล้ว (สัดส่วนของภาพย่อ) */
  size: { w: number; h: number };
  /** เปลี่ยน = ภาพน้ำหนักของ Mask หรือฉากที่เติมเพิ่งพร้อม */
  token: number;
  /** ส่วนที่มีใบหน้าในภาพที่แต่งแล้ว — ช่องจัตุรัสตัดภาพให้เห็นหน้า */
  focus: CoverFocus | null;
  /** step = กดเลือก (หนึ่งขั้นของเลิกทำ) · ลากความแรง = ขั้นเดียวทั้งการลาก */
  onChange: (filter: Filter | null, step: boolean) => void;
  /** ชี้ค้าง: ลองบนภาพใหญ่ก่อนใช้ · undefined = เลิกลอง */
  onPreview: (filter: Filter | null | undefined) => void;
}

/** แท็บฟิลเตอร์ (DECISIONS ข้อ 97): เลือกจากภาพย่อของรูปนี้เอง กดเพื่อใช้ กดซ้ำเพื่อเอาออก แล้วปรับความแรง */
export function FilterPanel({ photoId, source, settings, settled, size, token, focus, onChange, onPreview }: FilterPanelProps) {
  const [view, setView] = useRemembered<View>('editor.filterView', 'all', (v) => VIEWS.some((g) => g.key === v));
  const [starred, setStarred] = useRemembered<string[]>('editor.filterStars', [], Array.isArray);
  const keys = useContext(KeySliderContext);
  const chosen = settings.filter ?? null;

  // ภาพย่อขึ้นกับทุกอย่างที่แต่งไว้ ยกเว้นฟิลเตอร์ที่เลือกอยู่: เปลี่ยนฟิลเตอร์หรือความแรงแล้วไม่ต้องวาดใหม่
  const { adjust, crop, rotate, straighten, masks, retouch, removals, fromRaw } = settings;
  const request = useMemo<PreviewRequest | null>(() => {
    if (!settled) return null;
    const scale = Math.min(SHORT / Math.min(size.w, size.h), LONGEST / Math.max(size.w, size.h));
    const side = (v: number) => Math.max(1, Math.round(v * scale));
    const plain: EditSettings = { adjust, crop, rotate, straighten, masks, retouch, removals, fromRaw };
    return { photoId, source, settings: plain, width: side(size.w), height: side(size.h), view: crop ?? FULL, whole: true, adjust: true, show: null, looks: LOOKS };
    // token: คำขอเดิม แต่ภาพที่ได้ต่างจากเดิม
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settled, photoId, source, size.w, size.h, token, adjust, crop, rotate, straighten, masks, retouch, removals, fromRaw]);
  const images = usePreviewImages(request)?.images;
  const imageOf = (id: string) => images?.[1 + ALL_FILTERS.findIndex((f) => f.id === id)];
  const position = coverPosition(focus, 1);

  const timer = useRef(0);
  const stop = () => window.clearTimeout(timer.current);
  useEffect(() => stop, []);
  const point = (filter: Filter | null) => {
    stop();
    timer.current = window.setTimeout(() => onPreview(filter), HOVER_DELAY);
  };
  const leave = () => {
    stop();
    onPreview(undefined);
  };
  const choose = (filter: Filter | null) => {
    leave();
    onChange(filter, true);
    if (filter) keys.choose(AMOUNT_ID);
  };

  const tile = ({ id, label }: FilterItem) => {
    const on = chosen?.id === id;
    const star = starred.includes(id);
    return (
      <div key={id} className="group relative">
        <FilterTile
          label={label}
          image={imageOf(id)}
          position={position}
          on={on}
          onPoint={() => point(on ? chosen : { id, amount: startAmount(id) })}
          onLeave={leave}
          onClick={() => choose(on ? null : { id, amount: startAmount(id) })}
          testId={`filter-${id}`}
        />
        <button
          type="button"
          aria-label={star ? `เอา ${label} ออกจากโปรด` : `เก็บ ${label} ไว้ในโปรด`}
          aria-pressed={star}
          onClick={() => setStarred(star ? starred.filter((s) => s !== id) : [...starred, id])}
          className={cn(
            'absolute top-1 right-1 grid size-6 place-items-center rounded-full bg-black/45 text-white transition-opacity hover:bg-black/65 focus-visible:opacity-100',
            !star && 'opacity-0 group-hover:opacity-100',
          )}
          data-testid={`filter-star-${id}`}
        >
          <Star className={cn('size-3.5', star && 'fill-current')} aria-hidden />
        </button>
      </div>
    );
  };
  const none = (
    <FilterTile key="none" label="ไม่ใส่" image={images?.[0]} position={position} on={!chosen} onPoint={() => point(null)} onLeave={leave} onClick={() => choose(null)} testId="filter-none" />
  );
  const starredItems = starred.flatMap((id) => ALL_FILTERS.find((f) => f.id === id) ?? []);
  const shown = view === 'all' ? ALL_FILTERS : view === 'starred' ? starredItems : (FILTER_GROUPS.find((g) => g.key === view)?.items ?? []);

  return (
    <div data-testid="editor-filters">
      {/* หมวดและความแรงค้างอยู่บนสุดระหว่างเลื่อนดู */}
      <div className="sticky -top-4 z-10 -mx-4 -mt-4 space-y-2.5 border-b border-line bg-surface px-4 pt-3 pb-2.5">
        <div className="-mx-1.5 flex flex-wrap gap-0.5" role="group" aria-label="หมวดฟิลเตอร์">
          {VIEWS.map((v) => (
            <button
              key={v.key}
              type="button"
              aria-pressed={view === v.key}
              onClick={() => setView(v.key)}
              className={cn('h-7 rounded-full px-2 text-[12.5px] font-semibold transition-colors', view === v.key ? 'bg-ink text-surface' : 'text-muted hover:bg-sunken hover:text-ink')}
              data-testid={`filter-view-${v.key}`}
            >
              {v.label}
            </button>
          ))}
        </div>
        {/* ที่ของแถบความแรงมีอยู่เสมอ: กดเลือกแล้วช่องข้างล่างไม่เลื่อนหนีเมาส์ */}
        <div className="flex h-12 flex-col justify-center">
          {chosen ? (
            <SliderRow
              id={AMOUNT_ID}
              label={filterName(chosen.id)}
              value={chosen.amount}
              min={0}
              max={100}
              step={1}
              defaultValue={startAmount(chosen.id)}
              tip="ความแรงของฟิลเตอร์"
              format={String}
              onChange={(amount) => onChange({ ...chosen, amount }, false)}
            />
          ) : (
            <p className="text-center text-[12.5px] text-muted">ชี้เพื่อลองบนภาพ · กดเพื่อใช้</p>
          )}
        </div>
      </div>

      <div className="grid grid-cols-3 gap-x-1.5 gap-y-2.5 pt-3">
        {none}
        {shown.map(tile)}
      </div>
      {view === 'starred' && shown.length === 0 && <p className="pt-4 text-center text-[12.5px] text-muted">กดดาวที่มุมของฟิลเตอร์ที่ใช้บ่อย แล้วจะมาอยู่ตรงนี้</p>}
    </div>
  );
}

interface FilterTileProps {
  label: string;
  image: ImageData | undefined;
  position: string | undefined;
  on: boolean;
  onPoint: () => void;
  onLeave: () => void;
  onClick: () => void;
  testId: string;
}

function FilterTile({ label, image, position, on, onPoint, onLeave, onClick, testId }: FilterTileProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useLayoutEffect(() => {
    const el = canvas.current;
    if (!el || !image) return;
    el.width = image.width;
    el.height = image.height;
    el.getContext('2d')?.putImageData(image, 0, 0);
  }, [image]);
  return (
    <button
      type="button"
      aria-pressed={on}
      onPointerEnter={onPoint}
      onPointerLeave={onLeave}
      onFocus={onPoint}
      onBlur={onLeave}
      onClick={onClick}
      className="block w-full rounded-lg text-center"
      data-testid={testId}
    >
      <canvas
        ref={canvas}
        aria-hidden
        className={cn('block aspect-square w-full rounded-lg bg-sunken object-cover', on ? 'ring-[2.5px] ring-action' : 'ring-1 ring-line group-hover:ring-line-strong')}
        style={{ objectPosition: position }}
      />
      <span className={cn('mt-1 block truncate text-[12px] leading-tight font-semibold', on ? 'text-action' : 'text-ink')}>{label}</span>
    </button>
  );
}
