import { useContext, useEffect, useRef, useState } from 'react';
import { Eye, PersonStanding, Sparkles, Users } from 'lucide-react';
import { TIP_DELAY, Tooltip } from '@/components/ui/Overlay';
import { cn } from '@/lib/cn';
import { formatCount } from '@/lib/format';
import { assetUrl } from '@/lib/ipc/client';
import { useRemembered } from '@/lib/useRemembered';
import type { FaceBox, FaceLook, Id, Retouch } from '@/lib/ipc/types';
import { Collapsible, SliderRow } from './AdjustControls';
import { FillModelsInstall } from './FillModelsInstall';
import { KeySliderContext } from './keySliders';
import {
  AUTO_LOOKS,
  EYE_ITEMS,
  NO_LOOK,
  NO_RETOUCH,
  RETOUCH_ITEMS,
  SHAPE_ITEMS,
  SKIN_ITEMS,
  bodyAmount,
  describeLook,
  faceBoxes,
  levelsOf,
  lookNeedsPoints,
  lookOf,
  onBoxes,
  patchLook,
  sameLook,
  setBody,
  shareLook,
  valueOf,
  type RetouchKey,
} from './retouch';
import { ToolGrid, ToolTile } from './ToolTile';
import { BodyIcon, BrightIcon, ChinIcon, EvenIcon, EyeSizeIcon, EyesIcon, MouthIcon, NoseIcon, ShineIcon, SlimIcon, SmileIcon, SmoothIcon, SpotsIcon, TeethIcon, ThinIcon, UnderEyeIcon, WrinkleIcon } from './toolIcons';
import { bodyReady, type FacePoints, type SubjectMapState } from './useSubjectMap';

interface BeautyPanelProps {
  retouch: Retouch | null;
  faces: FaceBox[];
  /** จุดบนใบหน้าของรูปนี้ (ลำดับเดียวกับ `faces`) */
  points: FacePoints;
  /** step = หนึ่งขั้นของเลิกทำ (กดปุ่ม) · ไม่ใช่ = ลากแถบ */
  onChange: (retouch: Retouch | null, step?: boolean) => void;
  /** ชี้ค้าง: ลองบนภาพใหญ่ก่อนใช้ · undefined = เลิกลอง */
  onPreview: (retouch: Retouch | null | undefined) => void;
  /** โมเดลของตัวผอมและของจุดบนใบหน้า */
  subject: SubjectMapState;
}

type ToolKey = RetouchKey | 'body';
const ICONS: Record<ToolKey, () => React.ReactNode> = {
  smooth: SmoothIcon,
  spots: SpotsIcon,
  even: EvenIcon,
  bright: BrightIcon,
  shine: ShineIcon,
  wrinkles: WrinkleIcon,
  underEye: UnderEyeIcon,
  eyes: EyesIcon,
  eyeSize: EyeSizeIcon,
  teeth: TeethIcon,
  smile: SmileIcon,
  mouthSize: MouthIcon,
  slim: SlimIcon,
  thin: ThinIcon,
  chinLength: ChinIcon,
  noseSlim: NoseIcon,
  body: BodyIcon,
};
const BODY = { key: 'body' as const, label: 'ตัวผอม', description: 'ลำตัวแคบลงทุกคนในรูป แอปเติมฉากหลังให้' };
type Tool = Omit<(typeof RETOUCH_ITEMS)[number], 'key'> & { key: ToolKey };
const TOOLS: Tool[] = [...RETOUCH_ITEMS, BODY];
/** ค่าบนช่องและแถบ: ปรับได้สองทาง = มีเครื่องหมายบอกทาง */
const shown = (v: number, { ways }: Tool) => (ways && v > 0 ? `+${formatCount(v)}` : formatCount(v));
const GROUPS = [
  { id: 'skin', title: 'ผิว', icon: Sparkles, items: SKIN_ITEMS },
  { id: 'eyes', title: 'ตาและปาก', icon: Eye, items: EYE_ITEMS },
  { id: 'shape', title: 'รูปหน้าและรูปร่าง', icon: PersonStanding, items: SHAPE_ITEMS },
];
const sliderId = (key: ToolKey) => `retouch-${key}-slider`;
/** ชี้ค้างเท่านี้จึงลองบนภาพใหญ่ (เท่ากับฟิลเตอร์) */
const HOVER_DELAY = 120;
const HIDDEN_FEATURES = 'ไม่เห็นตากับปากชัดพอ (หันข้าง ก้ม หรือหน้าเล็ก)';

/** รอดาวน์โหลดแล้วใช้ค่าที่เลือกไว้ให้เอง */
type Want = { model: 'eyes'; look: Partial<FaceLook> } | { model: 'body'; body: number };

/**
 * แท็บแต่งหน้า (DECISIONS ข้อ 98): กดครั้งเดียวได้ทั้งหน้า หรือเลือกเครื่องมือจากตารางแล้วปรับทีละอย่าง — มีผลกับทุกคน หรือเฉพาะคนที่เลือก
 * · เครื่องมือที่ต้องมีโมเดลถามดาวน์โหลดก่อน แล้วตั้งค่าที่เลือกไว้ให้เองเมื่อเสร็จ
 */
export function BeautyPanel({ retouch, faces, points, onChange, onPreview, subject }: BeautyPanelProps) {
  const [chosen, setTool] = useRemembered<ToolKey>('editor.beautyTool', 'smooth', (v) => TOOLS.some((t) => t.key === v));
  const [personId, setPersonId] = useState<Id | null>(null);
  const [want, setWant] = useState<Want | null>(null);
  const { choose } = useContext(KeySliderContext);

  // ใช้ใบหน้าของรูปตอนนี้ทุกครั้งที่ปรับ (ใบหน้าที่เพิ่ง/ลบในตัวดูภาพก็ตามทัน — ตัวผอมใช้หาคอของแต่ละคน)
  const boxes = faceBoxes(faces);
  const current = onBoxes(retouch ?? NO_RETOUCH, boxes);
  const index = faces.findIndex((f) => f.id === personId);
  const person = index >= 0 ? index : null;
  const look = person === null ? current : lookOf(current, person);
  const noFaces = faces.length === 0;
  const tool: ToolKey = noFaces || (chosen === 'body' && person === null) ? 'body' : chosen === 'body' ? 'smooth' : chosen;

  const status = subject.status;
  const ready = { eyes: status?.eyes.state === 'ready', body: bodyReady(status) };
  const apply = (patch: Partial<FaceLook>, step = true) => onChange(patchLook(retouch, boxes, person, patch), step);
  const applyBody = (body: number, step = true) => onChange(setBody(retouch, boxes, body), step);
  const wanted = want && ready[want.model];
  useEffect(() => {
    if (!wanted) return;
    if (want.model === 'body') applyBody(want.body);
    else apply(want.look);
    setWant(null);
    // ฟังก์ชันเปลี่ยนทุกครั้งที่วาดใหม่ — รอเฉพาะตอนพร้อม
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wanted]);

  /** คนที่เครื่องมือของตากับปากแต่งได้ ในขอบเขตที่เลือก */
  const scope = person === null ? faces.map((_, i) => i) : [person];
  const seen = points.found?.length === faces.length ? scope.filter((i) => points.found![i]).length : scope.length;

  const timer = useRef(0);
  const leave = () => {
    window.clearTimeout(timer.current);
    onPreview(undefined);
  };
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const point = (patch: Partial<FaceLook>) => {
    window.clearTimeout(timer.current);
    if (ready.eyes) timer.current = window.setTimeout(() => onPreview(patchLook(retouch, boxes, person, patch)), HOVER_DELAY);
  };
  const pickLook = (patch: Partial<FaceLook>) => {
    leave();
    if (ready.eyes || !lookNeedsPoints(patch)) {
      setWant(null);
      apply(patch);
    } else {
      setWant({ model: 'eyes', look: patch });
    }
  };
  const pickBody = (v: number) => {
    if (ready.body || v === 0) {
      setWant(null);
      applyBody(v);
    } else {
      setWant({ model: 'body', body: v });
    }
  };
  const selectPerson = (id: Id | null) => {
    leave();
    setWant(null);
    setPersonId(id);
  };

  const install = (testId: string, model: Want['model']) =>
    want?.model === model && (
      <FillModelsInstall
        subject={subject}
        kind={model === 'eyes' ? 'eyes' : 'fill'}
        onCancel={() => setWant(null)}
        title={`${model === 'eyes' ? 'แต่งหน้า' : 'ตัวผอม'}ต้องดาวน์โหลดก่อน (ครั้งเดียว)`}
        after="เสร็จแล้วแอปใช้ค่าที่เลือกไว้ให้เอง"
        testId={testId}
      />
    );

  const editor = () => {
    const item = TOOLS.find((t) => t.key === tool)!;
    const { label, needs, ways } = item;
    const levels = levelsOf(item);
    const isBody = tool === 'body';
    const model: Want['model'] | null = isBody ? 'body' : needs ? 'eyes' : null;
    const unsupported = isBody
      ? status?.state === 'unsupported'
        ? status.reason
        : status?.fill.state === 'unsupported' && status.fill.reason
      : needs && status?.eyes.state === 'unsupported' && status.eyes.reason;
    const waiting = want && (want.model === 'body' ? isBody && want.body : !isBody && Object.keys(want.look).length === 1 && want.look[tool as RetouchKey]);
    const value = waiting || (isBody ? bodyAmount(current) : valueOf(look, tool as RetouchKey));
    const usable = !model || ready[model];
    return (
      <div className="space-y-2 rounded-xl bg-sunken/60 p-3" data-testid={`retouch-${tool}`}>
        {unsupported ? (
          <p className="text-[12.5px] text-muted" data-testid={isBody ? 'body-unsupported' : 'beauty-unsupported'}>
            {unsupported}
          </p>
        ) : needs === 'points' && seen === 0 ? (
          <p className="text-[12.5px] text-muted" data-testid="beauty-no-points">
            {HIDDEN_FEATURES}
          </p>
        ) : (
          <>
            {usable && (
              <SliderRow
                key={tool}
                id={sliderId(tool)}
                label={label}
                value={value}
                min={ways ? -100 : 0}
                max={100}
                step={1}
                defaultValue={0}
                ends={ways}
                format={(v) => shown(v, item)}
                onChange={(v) => (isBody ? applyBody(v, false) : apply({ [tool]: v }, false))}
              />
            )}
            <div className={cn('grid gap-1', ways ? 'grid-cols-3' : 'grid-cols-4')} role="group" aria-label={`ระดับ${label}`}>
              {levels.map((level) => (
                <button
                  key={level.label}
                  type="button"
                  onClick={() => (isBody ? pickBody(level.value) : pickLook({ [tool]: level.value }))}
                  disabled={!!model && !status}
                  aria-pressed={value === level.value}
                  className={cn(
                    'h-7 rounded-lg border text-[12.5px] font-semibold transition-colors disabled:cursor-not-allowed disabled:opacity-50',
                    value !== level.value
                      ? 'border-line-strong bg-surface text-ink enabled:hover:border-action enabled:hover:text-action'
                      : level.value === 0
                        ? 'border-line-strong bg-line-strong/50 text-ink'
                        : 'border-action bg-action text-on-action',
                  )}
                  data-testid={`retouch-${tool}-level`}
                >
                  {level.label}
                </button>
              ))}
            </div>
            {needs === 'points' && seen < scope.length && (
              <p className="text-[12px] text-muted" data-testid="beauty-some-points">
                แต่งได้ {formatCount(seen)} จาก {formatCount(scope.length)} คน ที่เหลือ{HIDDEN_FEATURES}
              </p>
            )}
            {waiting && install(isBody ? 'body' : 'beauty', model!)}
          </>
        )}
      </div>
    );
  };

  const tile = (t: Tool) => {
    const Icon = ICONS[t.key];
    const v = t.key === 'body' ? bodyAmount(current) : valueOf(look, t.key);
    const everyone = t.key === 'body' && person !== null;
    return (
      <ToolTile
        key={t.key}
        icon={<Icon />}
        label={t.label}
        tip={everyone ? 'ตัวผอมใช้กับทุกคนในรูป เลือก “ทุกคน” ก่อน' : t.description}
        selected={tool === t.key}
        value={v !== 0 ? shown(v, t) : null}
        disabled={everyone || (t.needs === 'points' && seen === 0)}
        onClick={() => {
          setTool(t.key);
          choose(sliderId(t.key));
        }}
        testId={`retouch-tool-${t.key}`}
      />
    );
  };

  const wantsLook = want?.model === 'eyes' && Object.keys(want.look).length > 1;
  return (
    <div className="space-y-2.5" data-testid="beauty-panel">
      {noFaces ? (
        <p className="rounded-xl bg-sunken/60 p-3 text-[12.5px] text-muted" data-testid="retouch-no-faces">
          ยังไม่มีใบหน้าในรูปนี้ — เพิ่มกรอบใบหน้าได้ในตัวดูภาพ
        </p>
      ) : (
        <>
          {faces.length > 1 && <PersonRow faces={faces} current={current} selected={person} onSelect={selectPerson} onShare={(i) => onChange(shareLook(current, boxes, i), true)} />}
          <div className="grid grid-cols-3 gap-1.5" role="group" aria-label="แต่งหน้าให้อัตโนมัติ">
            {AUTO_LOOKS.map((auto) => {
              const on = sameLook(look, auto.look);
              const next: FaceLook = on ? { ...zeroed(), ...NO_LOOK } : { ...zeroed(), ...auto.look };
              return (
                <button
                  key={auto.key}
                  type="button"
                  aria-pressed={on}
                  disabled={!status || status.eyes.state === 'unsupported'}
                  onClick={() => pickLook(next)}
                  onPointerEnter={() => !on && point(next)}
                  onPointerLeave={leave}
                  className={cn(
                    'flex h-9 items-center justify-center gap-1 rounded-lg border text-[13px] font-semibold transition-colors disabled:cursor-not-allowed disabled:opacity-50',
                    on ? 'border-action bg-action text-on-action' : 'border-line-strong bg-surface text-ink enabled:hover:border-action enabled:hover:text-action',
                  )}
                  data-testid={`beauty-auto-${auto.key}`}
                >
                  {auto.label}
                </button>
              );
            })}
          </div>
          {wantsLook && install('beauty', 'eyes')}
        </>
      )}
      {GROUPS.filter((g) => !noFaces || g.id === 'shape').map((g) => {
        const shape = g.id === 'shape';
        const items: Tool[] = [...(noFaces ? [] : g.items), ...(shape ? [BODY] : [])];
        const body = shape ? bodyAmount(current) : 0;
        const summary = [noFaces ? null : describeLook(look, g.items), body > 0 && `ตัวผอม ${formatCount(body)}`].filter(Boolean).join(' · ') || null;
        return (
          <Collapsible
            key={g.id}
            title={g.title}
            icon={<g.icon className="size-4 shrink-0 text-muted" aria-hidden />}
            active={summary !== null}
            summary={summary}
            onReset={() => {
              setWant(null);
              const cleared = patchLook(retouch, boxes, person, Object.fromEntries(g.items.map(({ key }) => [key, 0])));
              onChange(shape && person === null ? setBody(cleared, boxes, 0) : cleared, true);
            }}
            startOpen
            testId={`beauty-${g.id}`}
          >
            <ToolGrid label={g.title} columns={3}>
              {items.map(tile)}
            </ToolGrid>
            {items.some((t) => t.key === tool) && editor()}
          </Collapsible>
        );
      })}
    </div>
  );
}

/** ทุกแถบเป็น 0 — แทนค่าเดิมทั้งหมดเมื่อใช้แบบอัตโนมัติ */
const zeroed = () => Object.fromEntries(RETOUCH_ITEMS.map(({ key }) => [key, 0])) as Partial<FaceLook>;

/** แต่งให้ใคร: ทุกคน หรือทีละคน (หน้าใหญ่ก่อน) · จุดสีส้ม = ตั้งแยกไว้ */
function PersonRow({ faces, current, selected, onSelect, onShare }: { faces: FaceBox[]; current: Retouch; selected: number | null; onSelect: (id: Id | null) => void; onShare: (i: number) => void }) {
  const order = faces.map((_, i) => i).sort((a, b) => area(faces[b]!) - area(faces[a]!));
  const name = (f: FaceBox) => f.person?.displayName ?? 'ยังไม่ระบุชื่อ';
  const own = selected !== null && !!current.own?.[selected];
  const ring = (on: boolean) => cn('rounded-full p-0.5 ring-2 transition-shadow', on ? 'ring-ink' : 'ring-transparent hover:ring-line-strong');
  return (
    <div className="space-y-1.5" data-testid="beauty-people">
      <div className="scroll-thin flex max-h-[104px] flex-wrap gap-1 overflow-y-auto p-0.5" role="group" aria-label="แต่งให้ใคร">
        <button type="button" aria-pressed={selected === null} onClick={() => onSelect(null)} className={ring(selected === null)} aria-label="ทุกคน" data-testid="beauty-person-all">
          <span className="grid size-10 place-items-center rounded-full bg-sunken text-ink">
            <Users className="size-5" aria-hidden />
          </span>
        </button>
        {order.map((i) => {
          const f = faces[i]!;
          return (
            <Tooltip key={f.id} label={name(f)} delay={TIP_DELAY}>
              <button type="button" aria-pressed={selected === i} onClick={() => onSelect(f.id)} className={cn('relative', ring(selected === i))} aria-label={name(f)} data-testid="beauty-person">
                <img src={assetUrl('face', f.id)} alt="" loading="lazy" decoding="async" className="size-10 rounded-full bg-sunken object-cover" />
                {current.own?.[i] && <span className="absolute right-0 bottom-0 size-3 rounded-full border-2 border-surface bg-action" data-testid="beauty-person-own" />}
              </button>
            </Tooltip>
          );
        })}
      </div>
      <p className="flex min-h-6 items-center gap-2 text-[12.5px] text-muted">
        <span className="min-w-0 truncate">
          แต่งให้ <span className="font-semibold text-ink" data-testid="beauty-person-name">{selected === null ? `ทุกคน (${formatCount(faces.length)})` : name(faces[selected]!)}</span>
        </span>
        {own && (
          <button type="button" onClick={() => onShare(selected)} className="ml-auto shrink-0 rounded-md px-1.5 py-0.5 font-semibold text-action hover:bg-sunken" data-testid="beauty-person-share">
            ใช้ค่าของทุกคน
          </button>
        )}
      </p>
    </div>
  );
}
const area = (f: FaceBox) => f.sourceBbox.w * f.sourceBbox.h;
