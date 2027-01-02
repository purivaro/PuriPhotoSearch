import { useContext, useMemo, useRef, useState, type ReactNode } from 'react';
import { ChevronDown } from 'lucide-react';
import { Tabs } from '@/components/ui/Form';
import { TIP_DELAY, Tooltip } from '@/components/ui/Overlay';
import { cn } from '@/lib/cn';
import { useRemembered } from '@/lib/useRemembered';
import type { Levels, Wheel } from '@/lib/ipc/types';
import {
  GRADING_NEUTRAL,
  HUE_NAMES,
  HUE_SWATCHES,
  LEVELS_IDENTITY,
  NEUTRAL,
  DENOISE_NEUTRAL,
  SHARPEN_NEUTRAL,
  VIGNETTE_NEUTRAL,
  curveFunction,
  gradingIsActive,
  hasCurves,
  hasHsl,
  hasLevels,
  hasDenoise,
  hasSharpen,
  hasVignette,
  hslTrack,
  type Adjust,
  type Histogram,
  type HslPart,
} from './adjust';
import { KeySliderContext, useKeySlider } from './keySliders';

const signed = (v: number) => (v > 0 ? `+${v}` : `${v}`);
const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), hi);

interface SliderRowProps {
  id: string;
  label: ReactNode;
  value: number;
  min: number;
  max: number;
  step: number;
  /** ผลเมื่อเลื่อนไปซ้าย/ขวา — บอกในคำอธิบายที่ขึ้นเมื่อชี้ชื่อค้างไว้ */
  ends?: [string, string];
  /** คำอธิบายเพิ่มเมื่อชี้ชื่อค้างไว้ */
  tip?: string;
  /** ระยะต่อการกด + − หนึ่งครั้ง (ดู `keySliders.ts`) */
  keyStep?: number;
  format?: (v: number) => string;
  /** ค่าที่ดับเบิลคลิกแล้วคืนให้ (ปกติ 0) */
  defaultValue?: number;
  /** พื้นหลังของแถบ (เช่น ไล่สีของเฉดสี) */
  track?: string;
  onChange: (value: number) => void;
}

/** พื้นหลังของแถบที่ + − ปรับอยู่ (เงาแผ่ออกไปรอบกล่อง ไม่ดันแถบอื่น) */
export const KEY_TARGET = 'rounded-md bg-sunken shadow-[0_0_0_6px_var(--sunken)]';
const SLIDER_TIP = 'คลิกแล้วกด + − เพื่อปรับ · ดับเบิลคลิกเพื่อคืนค่า';

/** แถบเลื่อนหนึ่งค่า — คลิกแล้วแป้น + − ปรับแถบนี้ · ดับเบิลคลิกชื่อหรือแถบเพื่อคืนค่าเริ่มต้นแบบ Lightroom · ปุ่มลูกศรเลื่อนทีละขั้น */
export function SliderRow({ id, label, value, min, max, step, ends, tip, keyStep, format, defaultValue = 0, track, onChange }: SliderRowProps) {
  const changed = value !== defaultValue;
  const text = format ? format(value) : signed(value);
  const key = useKeySlider(id, { label, value, min, max, step, keyStep, text, onChange });
  return (
    <div {...key.bind} className={cn(key.active && KEY_TARGET)} data-key-target={key.active || undefined}>
      <div className="flex items-baseline justify-between gap-2">
        <Tooltip label={[tip, ends && `${ends[0]} ← → ${ends[1]}`, SLIDER_TIP].filter(Boolean).join('\n')} delay={TIP_DELAY} side="left">
          <label htmlFor={id} className="flex min-w-0 cursor-default items-center gap-1.5 text-[13.5px] text-ink select-none" onDoubleClick={() => onChange(defaultValue)}>
            {label}
          </label>
        </Tooltip>
        <span className={cn('shrink-0 text-[13px] tabular-nums', changed ? 'font-semibold text-action' : 'text-muted')}>{text}</span>
      </div>
      <input
        id={id}
        type="range"
        min={min}
        max={max}
        step={step}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
        onDoubleClick={() => onChange(defaultValue)}
        className={cn('h-1.5 w-full cursor-pointer accent-[var(--action)]', track && 'appearance-none rounded-full')}
        style={track ? { background: track } : undefined}
        data-testid={id}
      />
    </div>
  );
}

interface CollapsibleProps {
  title: string;
  icon?: ReactNode;
  tip?: string;
  active: boolean;
  onReset: () => void;
  children: ReactNode;
  testId: string;
  /** ยังไม่เคยกดเปิด/พับเอง: เปิดไว้เลย (ไม่ระบุ = เปิดเมื่อส่วนนี้มีค่าที่ปรับไว้) */
  startOpen?: boolean;
  /** สรุปค่าที่ปรับไว้ — ขึ้นแทนจุดสีส้มตอนพับอยู่ */
  summary?: string | null;
  /** สถานะที่ต้องเห็นแม้พับอยู่ (กำลังทำ / ทำไม่สำเร็จ) */
  status?: ReactNode;
  /** มีเครื่องมือของส่วนนี้ค้างอยู่ในมือ: เปิดไว้เสมอ ไม่ให้เครื่องมือทำงานโดยมองไม่เห็นที่ปิด */
  busy?: boolean;
  /** พับ: วางเครื่องมือที่ค้างอยู่ */
  onFold?: () => void;
}

/** หัวข้อที่พับได้ — เปิดเองเมื่อส่วนนั้นมีค่าที่ปรับไว้ จนกว่าจะเคยกดเปิด/พับเอง แล้วใช้ตามนั้นกับทุกรูป */
export function Collapsible({ title, icon, tip, active, onReset, children, testId, startOpen, summary, status, busy = false, onFold }: CollapsibleProps) {
  const [choice, setChoice] = useRemembered<'auto' | 'open' | 'closed'>(`section.${testId}`, 'auto');
  const [auto] = useState(startOpen ?? active);
  const open = busy || (choice === 'auto' ? auto : choice === 'open');
  const toggle = (
    <button
      type="button"
      aria-expanded={open}
      onClick={() => {
        setChoice(open ? 'closed' : 'open');
        if (open) onFold?.();
      }}
      className="flex min-h-10 min-w-0 flex-1 items-center gap-1.5 rounded-xl px-3 text-left text-sm font-semibold text-ink"
      data-testid={`${testId}-toggle`}
    >
      <ChevronDown className={cn('size-4 shrink-0 text-muted transition-transform', !open && '-rotate-90')} aria-hidden />
      {icon}
      <span className="shrink-0">{title}</span>
      {status}
      {!open && summary ? (
        <span className="ml-auto truncate pl-1 text-[12.5px] font-normal text-muted tabular-nums" title={summary} data-testid={`${testId}-summary`}>
          {summary}
        </span>
      ) : (
        active && <span className="size-1.5 shrink-0 rounded-full bg-action" aria-label="มีค่าที่ปรับไว้" />
      )}
    </button>
  );
  return (
    <section className="rounded-xl border border-line">
      <div className="flex items-center gap-1 pr-2">
        {tip ? (
          <Tooltip label={tip} delay={TIP_DELAY} side="left">
            {toggle}
          </Tooltip>
        ) : (
          toggle
        )}
        {active && (
          <button type="button" onClick={onReset} className="shrink-0 rounded-md px-1.5 py-1 text-[12.5px] font-semibold text-action hover:bg-sunken" data-testid={`${testId}-reset`}>
            รีเซ็ต
          </button>
        )}
      </div>
      {open && (
        <div className="space-y-3 border-t border-line px-3 pt-3 pb-3.5" data-testid={`${testId}-panel`}>
          {children}
        </div>
      )}
    </section>
  );
}

type Channel = 'rgb' | 'red' | 'green' | 'blue';
const CHANNELS: { value: Channel; label: string; color: string }[] = [
  { value: 'rgb', label: 'RGB', color: 'var(--ink)' },
  { value: 'red', label: 'แดง', color: '#e5484d' },
  { value: 'green', label: 'เขียว', color: '#3fa34d' },
  { value: 'blue', label: 'น้ำเงิน', color: '#3b6fd8' },
];

const isChannel = (v: Channel) => CHANNELS.some((c) => c.value === v);

/** ฮิสโตแกรมของภาพที่แสดง (หลังแต่ง) — ช่องแดง เขียว น้ำเงินซ้อนกัน แบบ Lightroom */
export function HistogramView({ data }: { data: Histogram | null }) {
  const paths = useMemo(() => {
    if (!data) return null;
    // ตัดค่าสุดขอบ (0 และ 255) ออกจากการหาความสูงสูงสุด ไม่ให้พิกเซลที่ดำ/ขาวสนิทกดกราฟจนแบน
    const peak = Math.max(1, ...[data.r, data.g, data.b].flatMap((c) => Array.from(c.subarray(1, 255))));
    const toPath = (c: Uint32Array) => {
      let d = 'M0,100';
      for (let i = 0; i < 256; i += 1) d += ` L${((i / 255) * 100).toFixed(2)},${(100 - Math.min(1, Math.sqrt(c[i]! / peak)) * 100).toFixed(2)}`;
      return `${d} L100,100 Z`;
    };
    return [
      { d: toPath(data.r), color: '#ff4d4d' },
      { d: toPath(data.g), color: '#3ddc5a' },
      { d: toPath(data.b), color: '#4d7dff' },
    ];
  }, [data]);
  return (
    <svg viewBox="0 0 100 100" preserveAspectRatio="none" className="h-20 w-full rounded-lg bg-viewer" role="img" aria-label="ฮิสโตแกรมของภาพ" data-testid="editor-histogram">
      {paths?.map((p) => <path key={p.color} d={p.d} fill={p.color} fillOpacity={0.55} style={{ mixBlendMode: 'screen' }} />)}
    </svg>
  );
}

const LEVEL_KEYS: Record<Channel, 'levels' | 'levelsRed' | 'levelsGreen' | 'levelsBlue'> = { rgb: 'levels', red: 'levelsRed', green: 'levelsGreen', blue: 'levelsBlue' };

/** Levels แบบ Photoshop: รวมทุกช่อง หรือแยกช่องแดง/เขียว/น้ำเงิน */
export function LevelsPanel({ adjust, onChange }: { adjust: Adjust; onChange: (patch: Partial<Adjust>) => void }) {
  const [channel, setChannel] = useRemembered<Channel>('editor.levels', 'rgb', isChannel);
  const key = LEVEL_KEYS[channel];
  const l = adjust[key];
  const set = (patch: Partial<Levels>) => onChange({ [key]: { ...l, ...patch } });
  // แกมมาเลื่อนแบบลอการิทึม: กึ่งกลางแถบ = 1.00
  const gammaStep = Math.round(Math.log10(l.gamma) * 100);
  return (
    <Collapsible
      title="Levels"
      active={hasLevels(adjust)}
      onReset={() => onChange({ levels: LEVELS_IDENTITY, levelsRed: LEVELS_IDENTITY, levelsGreen: LEVELS_IDENTITY, levelsBlue: LEVELS_IDENTITY })}
      testId="editor-levels"
    >
      <Tabs<Channel>
        variant="pill"
        className="w-full [&>button]:flex-1"
        value={channel}
        onChange={setChannel}
        label="ช่องสีของ Levels"
        testId="editor-levels-channel"
        items={CHANNELS.map((c) => ({ value: c.value, label: c.label }))}
      />
      <p className="text-[12.5px] font-semibold text-muted">ค่าเข้า</p>
      <SliderRow
        id={`editor-levels-${channel}-inBlack`}
        label="จุดดำ"
        value={l.inBlack}
        min={0}
        max={253}
        step={1}
        format={(v) => `${v}`}
        onChange={(v) => set({ inBlack: clamp(v, 0, l.inWhite - 2) })}
      />
      <SliderRow
        id={`editor-levels-${channel}-gamma`}
        label="ช่วงกลาง (แกมมา)"
        value={gammaStep}
        min={-100}
        max={100}
        step={1}
        format={() => l.gamma.toFixed(2)}
        ends={['มืดลง', 'สว่างขึ้น']}
        onChange={(v) => set({ gamma: Math.round(clamp(10 ** (v / 100), 0.1, 9.99) * 100) / 100 })}
      />
      <SliderRow
        id={`editor-levels-${channel}-inWhite`}
        label="จุดขาว"
        value={l.inWhite}
        min={2}
        max={255}
        step={1}
        defaultValue={255}
        format={(v) => `${v}`}
        onChange={(v) => set({ inWhite: clamp(v, l.inBlack + 2, 255) })}
      />
      <p className="text-[12.5px] font-semibold text-muted">ค่าออก</p>
      <SliderRow
        id={`editor-levels-${channel}-outBlack`}
        label="ดำสุด"
        value={l.outBlack}
        min={0}
        max={254}
        step={1}
        format={(v) => `${v}`}
        onChange={(v) => set({ outBlack: clamp(v, 0, l.outWhite - 1) })}
      />
      <SliderRow
        id={`editor-levels-${channel}-outWhite`}
        label="ขาวสุด"
        value={l.outWhite}
        min={1}
        max={255}
        step={1}
        defaultValue={255}
        format={(v) => `${v}`}
        onChange={(v) => set({ outWhite: clamp(v, l.outBlack + 1, 255) })}
      />
    </Collapsible>
  );
}

/** ชื่อ Parametric curve เรียงจากสว่างลงมืดแบบ Lightroom (ค่าเก็บเรียงมืด → สว่าง) */
const REGIONS: { index: number; label: string }[] = [
  { index: 3, label: 'สว่างจัด' },
  { index: 2, label: 'สว่าง' },
  { index: 1, label: 'มืด' },
  { index: 0, label: 'มืดจัด' },
];

const CURVE_KEYS: Record<Channel, 'curve' | 'curveRed' | 'curveGreen' | 'curveBlue'> = { rgb: 'curve', red: 'curveRed', green: 'curveGreen', blue: 'curveBlue' };
const STRAIGHT: [number, number][] = [
  [0, 0],
  [255, 255],
];
const MAX_POINTS = 16;

/** เส้นโค้งแบบจุดที่ลากได้: คลิกที่ว่างเพื่อเพิ่มจุด ลากจุดเพื่อปรับ ดับเบิลคลิกจุดเพื่อลบ · เลือกจุดแล้วใช้ลูกศร/Delete ได้ */
function CurveEditor({ points, color, onChange }: { points: [number, number][]; color: string; onChange: (points: [number, number][]) => void }) {
  const svg = useRef<SVGSVGElement>(null);
  const drag = useRef<number | null>(null);
  // ดับเบิลคลิกตรวจเองจาก pointerdown (preventDefault ของ pointerdown ทำให้บาง WebView ไม่ส่ง dblclick)
  const lastDown = useRef<{ index: number; at: number } | null>(null);
  const [active, setActive] = useState<number | null>(null);
  const pts = points.length >= 2 ? points : STRAIGHT;
  const path = useMemo(() => {
    const f = curveFunction(pts);
    let d = '';
    for (let x = 0; x <= 256; x += 4) {
      const xi = Math.min(x, 255);
      d += `${d ? ' L' : 'M'}${xi},${(255 - f(xi / 255) * 255).toFixed(2)}`;
    }
    return d;
  }, [pts]);

  const at = (event: React.PointerEvent) => {
    // viewBox เผื่อขอบ 4 หน่วยรอบกราฟ (กว้าง 263 เริ่มที่ −4) ให้จุดที่ปลายไม่ถูกตัด
    const r = svg.current!.getBoundingClientRect();
    const x = ((event.clientX - r.left) / r.width) * 263 - 4;
    const y = ((event.clientY - r.top) / r.height) * 263 - 4;
    return [clamp(Math.round(x), 0, 255), clamp(Math.round(255 - y), 0, 255)] as const;
  };
  /** ย้ายจุด i ไปที่ (x, y) โดยไม่ข้ามจุดข้างเคียง */
  const move = (list: [number, number][], i: number, x: number, y: number): [number, number][] => {
    const lo = i === 0 ? 0 : list[i - 1]![0] + 1;
    const hi = i === list.length - 1 ? 255 : list[i + 1]![0] - 1;
    return list.map((p, k) => (k === i ? [clamp(x, lo, hi), clamp(y, 0, 255)] : p));
  };

  const down = (event: React.PointerEvent<SVGSVGElement>) => {
    event.preventDefault();
    try {
      svg.current?.setPointerCapture(event.pointerId);
    } catch {
      /* ตัวชี้สังเคราะห์ */
    }
    const [x, y] = at(event);
    const hit = pts.findIndex(([px, py]) => Math.abs(px - x) <= 8 && Math.abs(py - y) <= 8);
    if (hit >= 0) {
      const now = event.timeStamp;
      if (lastDown.current?.index === hit && now - lastDown.current.at < 400) {
        lastDown.current = null;
        remove(hit);
        return;
      }
      lastDown.current = { index: hit, at: now };
      drag.current = hit;
      setActive(hit);
      return;
    }
    if (pts.length >= MAX_POINTS || pts.some(([px]) => px === x)) return;
    // เพิ่มจุดบนเส้นเดิม แล้วลากต่อได้ทันที
    const next = [...pts, [x, Math.round(curveFunction(pts)(x / 255) * 255)] as [number, number]].sort((a, b) => a[0] - b[0]);
    const index = next.findIndex(([px]) => px === x);
    drag.current = index;
    setActive(index);
    onChange(next);
  };
  const moveTo = (event: React.PointerEvent<SVGSVGElement>) => {
    if (drag.current === null) return;
    const [x, y] = at(event);
    onChange(move(pts, drag.current, x, y));
  };
  const remove = (i: number) => {
    if (i === 0 || i === pts.length - 1) return;
    onChange(pts.filter((_, k) => k !== i));
    setActive(null);
  };
  const key = (event: React.KeyboardEvent, i: number) => {
    const step = event.shiftKey ? 10 : 1;
    const [x, y] = pts[i]!;
    const delta: Record<string, [number, number]> = { ArrowUp: [0, step], ArrowDown: [0, -step], ArrowLeft: [-step, 0], ArrowRight: [step, 0] };
    if (delta[event.key]) {
      event.preventDefault();
      onChange(move(pts, i, x + delta[event.key]![0], y + delta[event.key]![1]));
    } else if (event.key === 'Delete' || event.key === 'Backspace') {
      event.preventDefault();
      remove(i);
    }
  };

  return (
    <svg
      ref={svg}
      viewBox="-4 -4 263 263"
      className="aspect-square w-full touch-none rounded-lg border border-line bg-sunken"
      role="group"
      aria-label="เส้นโค้งโทน คลิกที่ว่างเพื่อเพิ่มจุด ลากจุดเพื่อปรับ ดับเบิลคลิกจุดเพื่อลบ"
      onPointerDown={down}
      onPointerMove={moveTo}
      onPointerUp={() => (drag.current = null)}
      onPointerCancel={() => (drag.current = null)}
      data-testid="editor-curve-graph"
    >
      {[64, 128, 192].map((v) => (
        <g key={v} stroke="var(--line)" strokeWidth="1">
          <line x1={v} y1="0" x2={v} y2="255" />
          <line x1="0" y1={v} x2="255" y2={v} />
        </g>
      ))}
      <line x1="0" y1="255" x2="255" y2="0" stroke="var(--line-strong)" strokeWidth="1" strokeDasharray="4 4" />
      <path d={path} fill="none" stroke={color} strokeWidth="2.5" strokeLinejoin="round" />
      {pts.map(([x, y], i) => (
        <circle
          key={i}
          cx={x}
          cy={255 - y}
          r={active === i ? 7 : 5.5}
          fill={active === i ? color : 'var(--surface)'}
          stroke={color}
          strokeWidth="2.5"
          tabIndex={0}
          role="slider"
          aria-label={`จุดที่ ${i + 1}`}
          aria-valuetext={`ค่าเข้า ${x} ค่าออก ${y}`}
          aria-valuenow={y}
          aria-valuemin={0}
          aria-valuemax={255}
          className="cursor-grab outline-none focus-visible:stroke-[4]"
          onFocus={() => setActive(i)}
          onKeyDown={(e) => key(e, i)}
          data-testid="editor-curve-point"
        />
      ))}
    </svg>
  );
}

export function ToneCurvePanel({ adjust, onChange }: { adjust: Adjust; onChange: (patch: Partial<Adjust>) => void }) {
  const [channel, setChannel] = useRemembered<Channel>('editor.curve', 'rgb', isChannel);
  const key = CURVE_KEYS[channel];
  const reset = () => onChange({ parametric: NEUTRAL.parametric, parametricSplit: null, curve: [], curveRed: [], curveGreen: [], curveBlue: [] });
  return (
    <Collapsible title="เส้นโค้งโทน" tip={'คลิกที่ว่างเพื่อเพิ่มจุด · ลากเพื่อปรับ · ดับเบิลคลิกจุดเพื่อลบ'} active={hasCurves(adjust)} onReset={reset} testId="editor-curve">
      <Tabs<Channel>
        variant="pill"
        className="w-full [&>button]:flex-1"
        value={channel}
        onChange={setChannel}
        label="ช่องสีของเส้นโค้ง"
        testId="editor-curve-channel"
        items={CHANNELS.map((c) => ({ value: c.value, label: c.label }))}
      />
      <CurveEditor key={channel} points={adjust[key]} color={CHANNELS.find((c) => c.value === channel)!.color} onChange={(points) => onChange({ [key]: points })} />
      <p className="pt-1 text-[12.5px] font-semibold text-muted">ตามช่วงความสว่าง</p>
      {REGIONS.map(({ index, label }) => (
        <SliderRow
          key={index}
          id={`editor-parametric-${index}`}
          label={label}
          value={adjust.parametric[index] ?? 0}
          min={-100}
          max={100}
          step={1}
          onChange={(v) => onChange({ parametric: adjust.parametric.map((x, i) => (i === index ? v : x)) })}
        />
      ))}
    </Collapsible>
  );
}

const HSL_PARTS: { value: HslPart; label: string }[] = [
  { value: 'hue', label: 'เฉดสี' },
  { value: 'sat', label: 'ความอิ่ม' },
  { value: 'lum', label: 'ความสว่าง' },
];

/** สีแยกช่วง แบบ Color Mixer ของ Lightroom: ทีละสี (เลือกสี แล้วปรับสามแถบของสีนั้น) หรือทีละส่วน (แถบเดียวกันของทุกสี) */
export function HslPanel({ adjust, onChange }: { adjust: Adjust; onChange: (patch: Partial<Adjust>) => void }) {
  const [mode, setMode] = useRemembered<'color' | HslPart>('editor.hsl', 'color', (v) => v === 'color' || HSL_PARTS.some((p) => p.value === v));
  const [color, setColor] = useRemembered<number>('editor.hslColor', 0, (v) => HUE_NAMES[v] !== undefined);
  const keys = useContext(KeySliderContext);
  const changed = (i: number) => HSL_PARTS.some(({ value }) => adjust[value][i]);
  const pick = (i: number) => {
    setColor(i);
    // + − ปรับความอิ่มของสีแดงอยู่ แล้วเปลี่ยนเป็นสีส้ม = ปรับความอิ่มของสีส้มต่อ
    const part = /^editor-hsl-(hue|sat|lum)-/.exec(keys.target ?? '')?.[1];
    if (part) keys.choose(`editor-hsl-${part}-${i}`);
  };
  const slider = (part: HslPart, i: number, label: string) => (
    <SliderRow
      key={`${part}-${i}`}
      id={`editor-hsl-${part}-${i}`}
      label={
        <>
          <span aria-hidden className="size-2.5 shrink-0 rounded-full" style={{ backgroundColor: HUE_SWATCHES[i] }} />
          {label}
        </>
      }
      value={adjust[part][i] ?? 0}
      min={-100}
      max={100}
      step={1}
      track={hslTrack(part, i)}
      onChange={(v) => onChange({ [part]: adjust[part].map((x, k) => (k === i ? v : x)) })}
    />
  );
  return (
    <Collapsible title="สีแยกช่วง (HSL)" active={hasHsl(adjust)} onReset={() => onChange({ hue: NEUTRAL.hue, sat: NEUTRAL.sat, lum: NEUTRAL.lum })} testId="editor-hsl">
      <Tabs<'color' | HslPart>
        variant="pill"
        fill
        className="w-full"
        value={mode}
        onChange={setMode}
        label="วิธีปรับสี"
        testId="editor-hsl-mode"
        items={[{ value: 'color', label: 'ทีละสี' }, ...HSL_PARTS]}
      />
      {mode === 'color' ? (
        <>
          <div role="group" aria-label="สีที่ปรับ" className="flex justify-between">
            {HUE_NAMES.map((name, i) => (
              <Tooltip key={name} label={name}>
                <button type="button" aria-label={name} aria-pressed={i === color} onClick={() => pick(i)} className="flex flex-col items-center gap-1 rounded-md pt-0.5" data-testid={`editor-hsl-color-${i}`}>
                  <span
                    aria-hidden
                    className="flex size-[26px] items-center justify-center rounded-full border-[3px]"
                    style={{ borderColor: HUE_SWATCHES[i], backgroundColor: i === color ? HUE_SWATCHES[i] : undefined }}
                  >
                    {i === color && <span className="size-2 rounded-full bg-white" />}
                  </span>
                  {/* จุดใต้สี = สีนี้มีค่าที่ปรับไว้ */}
                  <span aria-hidden className={cn('size-1 rounded-full', changed(i) && 'bg-muted')} />
                </button>
              </Tooltip>
            ))}
          </div>
          <div className="flex min-h-7 items-center justify-between">
            <p className="text-[13.5px] font-semibold text-ink">{HUE_NAMES[color]}</p>
            {changed(color) && (
              <button
                type="button"
                onClick={() => onChange(Object.fromEntries(HSL_PARTS.map(({ value }) => [value, adjust[value].map((x, k) => (k === color ? 0 : x))])))}
                className="rounded-md px-1.5 py-1 text-[12.5px] font-semibold text-action hover:bg-sunken"
                data-testid="editor-hsl-color-reset"
              >
                รีเซ็ตสีนี้
              </button>
            )}
          </div>
          {HSL_PARTS.map(({ value, label }) => slider(value, color, label))}
        </>
      ) : (
        HUE_NAMES.map((name, i) => slider(mode, i, name))
      )}
    </Collapsible>
  );
}

const HUE_TRACK = 'linear-gradient(to right, hsl(0 85% 55%), hsl(60 85% 50%), hsl(120 70% 45%), hsl(180 70% 45%), hsl(240 75% 60%), hsl(300 75% 55%), hsl(360 85% 55%))';

/** วงล้อสี: มุม = สี (แดงอยู่บนสุด วนตามเข็มนาฬิกา) ระยะจากกลาง = ความเข้มของสี · ลูกศรซ้าย/ขวา = สี บน/ล่าง = ความเข้ม */
function ColorWheel({ wheel, onChange, label }: { wheel: Wheel; onChange: (w: Wheel) => void; label: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const dragging = useRef(false);
  const pick = (event: React.PointerEvent) => {
    const r = ref.current!.getBoundingClientRect();
    const dx = event.clientX - (r.left + r.width / 2);
    const dy = event.clientY - (r.top + r.height / 2);
    const hue = Math.round(((Math.atan2(dx, -dy) * 180) / Math.PI + 360) % 360);
    const sat = Math.round(clamp(Math.hypot(dx, dy) / (r.width / 2), 0, 1) * 100);
    onChange({ ...wheel, hue, sat });
  };
  const rad = (wheel.hue * Math.PI) / 180;
  const key = (event: React.KeyboardEvent) => {
    const step = event.shiftKey ? 10 : 1;
    const next: Record<string, Partial<Wheel>> = {
      ArrowLeft: { hue: (wheel.hue - step + 360) % 360 },
      ArrowRight: { hue: (wheel.hue + step) % 360 },
      ArrowUp: { sat: clamp(wheel.sat + step, 0, 100) },
      ArrowDown: { sat: clamp(wheel.sat - step, 0, 100) },
    };
    if (next[event.key]) {
      event.preventDefault();
      onChange({ ...wheel, ...next[event.key] });
    }
  };
  return (
    <div
      ref={ref}
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-valuetext={`สี ${wheel.hue}° ความเข้ม ${wheel.sat}`}
      aria-valuenow={wheel.sat}
      aria-valuemin={0}
      aria-valuemax={100}
      onKeyDown={key}
      onPointerDown={(e) => {
        dragging.current = true;
        try {
          ref.current?.setPointerCapture(e.pointerId);
        } catch {
          /* ตัวชี้สังเคราะห์ */
        }
        pick(e);
      }}
      onPointerMove={(e) => dragging.current && pick(e)}
      onPointerUp={() => (dragging.current = false)}
      onPointerCancel={() => (dragging.current = false)}
      onDoubleClick={() => onChange({ ...wheel, hue: 0, sat: 0 })}
      className="relative mx-auto aspect-square w-40 cursor-crosshair touch-none rounded-full shadow-[inset_0_0_0_1px_rgba(0,0,0,0.15)] outline-none focus-visible:ring-2 focus-visible:ring-[var(--action)]"
      style={{
        background:
          'radial-gradient(circle closest-side, rgb(150 150 150) 0%, rgb(150 150 150 / 0) 100%), conic-gradient(from 0deg, hsl(0 90% 55%), hsl(60 90% 50%), hsl(120 75% 45%), hsl(180 75% 45%), hsl(240 80% 60%), hsl(300 80% 55%), hsl(360 90% 55%))',
      }}
      data-testid="editor-grading-wheel"
    >
      <span
        aria-hidden
        className="pointer-events-none absolute size-3.5 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-white shadow-[0_0_0_1px_rgba(0,0,0,0.5)]"
        style={{ left: `${50 + Math.sin(rad) * (wheel.sat / 2)}%`, top: `${50 - Math.cos(rad) * (wheel.sat / 2)}%` }}
      />
    </div>
  );
}

type Zone = 'shadows' | 'midtones' | 'highlights' | 'global';

/** Color Grading แบบ Lightroom: เติมสีให้เงา ช่วงกลาง ส่วนสว่าง หรือทั้งภาพ */
export function ColorGradingPanel({ adjust, onChange }: { adjust: Adjust; onChange: (patch: Partial<Adjust>) => void }) {
  const [zone, setZone] = useRemembered<Zone>('editor.grading', 'shadows', (v) => ['shadows', 'midtones', 'highlights', 'global'].includes(v));
  const g = adjust.grading;
  const wheel = g[zone];
  const setWheel = (w: Wheel) => onChange({ grading: { ...g, [zone]: w } });
  return (
    <Collapsible title="Color Grading" active={gradingIsActive(g)} onReset={() => onChange({ grading: GRADING_NEUTRAL })} testId="editor-grading">
      <Tabs<Zone>
        variant="pill"
        className="w-full [&>button]:flex-1"
        value={zone}
        onChange={setZone}
        label="ช่วงที่เติมสี"
        testId="editor-grading-zone"
        items={[
          { value: 'shadows', label: 'เงา' },
          { value: 'midtones', label: 'กลาง' },
          { value: 'highlights', label: 'สว่าง' },
          { value: 'global', label: 'ทั้งภาพ' },
        ]}
      />
      <ColorWheel wheel={wheel} onChange={setWheel} label={`วงล้อสีของ${{ shadows: 'เงา', midtones: 'ช่วงกลาง', highlights: 'ส่วนสว่าง', global: 'ทั้งภาพ' }[zone]}`} />
      <SliderRow id={`editor-grading-${zone}-hue`} label="สี" value={wheel.hue} min={0} max={359} step={1} track={HUE_TRACK} format={(v) => `${v}°`} onChange={(v) => setWheel({ ...wheel, hue: v })} />
      <SliderRow id={`editor-grading-${zone}-sat`} label="ความเข้มของสี" value={wheel.sat} min={0} max={100} step={1} format={(v) => `${v}`} onChange={(v) => setWheel({ ...wheel, sat: v })} />
      <SliderRow id={`editor-grading-${zone}-lum`} label="ความสว่าง" value={wheel.lum} min={-100} max={100} step={1} onChange={(v) => setWheel({ ...wheel, lum: v })} />
      <div className="border-t border-line pt-3">
        <SliderRow id="editor-grading-blending" label="การผสมช่วง (Blending)" value={g.blending} min={0} max={100} step={1} defaultValue={50} format={(v) => `${v}`} onChange={(v) => onChange({ grading: { ...g, blending: v } })} />
      </div>
      <SliderRow
        id="editor-grading-balance"
        label="สมดุล (Balance)"
        value={g.balance}
        min={-100}
        max={100}
        step={1}
        ends={['เน้นเงา', 'เน้นส่วนสว่าง']}
        onChange={(v) => onChange({ grading: { ...g, balance: v } })}
      />
    </Collapsible>
  );
}

/** ขอบภาพมืด/สว่าง (Vignette หลังตัด) */
/** ความคมแบบ Lightroom (DECISIONS ข้อ 36) — เห็นชัดในไฟล์ที่ส่งออกขนาดเต็ม ภาพตัวอย่างย่อจึงเห็นน้อย */
export function SharpenPanel({ adjust, onChange }: { adjust: Adjust; onChange: (patch: Partial<Adjust>) => void }) {
  const v = adjust.sharpen ?? SHARPEN_NEUTRAL;
  const set = (patch: Partial<typeof v>) => onChange({ sharpen: { ...v, ...patch } });
  return (
    <Collapsible title="ความคม (Sharpening)" tip="เห็นผลชัดที่ “ดูที่ 100%”" active={hasSharpen(adjust)} onReset={() => onChange({ sharpen: SHARPEN_NEUTRAL })} testId="editor-sharpen">
      <SliderRow id="editor-sharpen-amount" label="ปริมาณ" value={v.amount} min={0} max={150} step={1} defaultValue={0} format={(x) => `${x}`} onChange={(x) => set({ amount: x })} />
      <SliderRow id="editor-sharpen-radius" label="รัศมี" value={v.radius} min={0.5} max={3} step={0.1} defaultValue={1} format={(x) => x.toFixed(1)} onChange={(x) => set({ radius: x })} />
      <SliderRow id="editor-sharpen-detail" label="รายละเอียด" value={v.detail} min={0} max={100} step={1} defaultValue={25} format={(x) => `${x}`} ends={['กันขอบเกิน', 'ทุกรายละเอียด']} onChange={(x) => set({ detail: x })} />
      <SliderRow id="editor-sharpen-masking" label="มาสก์ขอบ" value={v.masking} min={0} max={100} step={1} defaultValue={0} format={(x) => `${x}`} ends={['ทั้งภาพ', 'เฉพาะขอบ']} onChange={(x) => set({ masking: x })} />
      {/* เตือนเฉพาะเมื่อปรับแถบอื่นไปแล้วแต่ยังไม่มีผล */}
      {v.amount === 0 && (v.radius !== 1 || v.detail !== 25 || v.masking !== 0) && <p className="text-[12.5px] text-warn">เลื่อน “ปริมาณ” ก่อนจึงมีผล</p>}
    </Collapsible>
  );
}

/** ลดนอยส์ (DECISIONS ข้อ 48) — ทำกับภาพก่อนปรับแสงสี · เห็นชัดในไฟล์ขนาดเต็มเหมือนความคม */
export function DenoisePanel({ adjust, onChange }: { adjust: Adjust; onChange: (patch: Partial<Adjust>) => void }) {
  const v = adjust.denoise ?? DENOISE_NEUTRAL;
  const set = (patch: Partial<typeof v>) => onChange({ denoise: { ...v, ...patch } });
  const plain = (x: number) => `${x}`;
  return (
    <Collapsible title="ลดนอยส์ (Denoise)" tip="เห็นผลชัดที่ “ดูที่ 100%”" active={hasDenoise(adjust)} onReset={() => onChange({ denoise: DENOISE_NEUTRAL })} testId="editor-denoise">
      <SliderRow id="editor-denoise-luminance" label="ความสว่าง" value={v.luminance} min={0} max={100} step={1} format={plain} ends={['ไม่ลด', 'เรียบที่สุด']} onChange={(x) => set({ luminance: x })} />
      <SliderRow id="editor-denoise-detail" label="รายละเอียด" value={v.detail} min={0} max={100} step={1} defaultValue={50} format={plain} ends={['เรียบกว่า', 'เก็บลวดลาย']} onChange={(x) => set({ detail: x })} />
      <SliderRow id="editor-denoise-color" label="สี" value={v.color} min={0} max={100} step={1} format={plain} ends={['ไม่ลด', 'ลบจุดสีทั้งหมด']} onChange={(x) => set({ color: x })} />
    </Collapsible>
  );
}

export function VignettePanel({ adjust, onChange }: { adjust: Adjust; onChange: (patch: Partial<Adjust>) => void }) {
  const v = adjust.vignette;
  const set = (patch: Partial<Adjust['vignette']>) => onChange({ vignette: { ...v, ...patch } });
  return (
    <Collapsible title="ขอบภาพ (Vignette)" active={hasVignette(adjust)} onReset={() => onChange({ vignette: VIGNETTE_NEUTRAL })} testId="editor-vignette">
      <SliderRow id="editor-vignette-amount" label="ปริมาณ" value={v.amount} min={-100} max={100} step={1} ends={['ขอบมืด', 'ขอบสว่าง']} onChange={(x) => set({ amount: x })} />
      <SliderRow id="editor-vignette-midpoint" label="จุดเริ่ม" value={v.midpoint} min={0} max={100} step={1} defaultValue={50} format={(x) => `${x}`} ends={['ใกล้กลางภาพ', 'ชิดขอบ']} onChange={(x) => set({ midpoint: x })} />
      <SliderRow id="editor-vignette-feather" label="ความนุ่ม" value={v.feather} min={0} max={100} step={1} defaultValue={50} format={(x) => `${x}`} onChange={(x) => set({ feather: x })} />
      <SliderRow id="editor-vignette-roundness" label="ความกลม" value={v.roundness} min={-100} max={100} step={1} ends={['เหลี่ยม', 'กลม']} onChange={(x) => set({ roundness: x })} />
      {v.amount === 0 && (v.midpoint !== 50 || v.feather !== 50 || v.roundness !== 0) && <p className="text-[12.5px] text-warn">เลื่อน “ปริมาณ” ก่อนจึงมีผล</p>}
    </Collapsible>
  );
}
