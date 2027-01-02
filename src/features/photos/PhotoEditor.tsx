import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { useMutation } from '@tanstack/react-query';
import { toast } from 'sonner';
import { Aperture, ArrowLeft, Ban, Check, ChevronDown, ChevronLeft, ChevronRight, ChevronsLeftRight, Eye, Flag, Minus, Palette, Pipette, Plus, Redo2, RotateCcw, RotateCw, Ruler, ScanFace, Sparkle, Sparkles, Sun, Thermometer, TriangleAlert, Undo2, Wand2 } from 'lucide-react';
import { useHistoryGuard } from '@/app/navigation';
import { Button, IconButton } from '@/components/ui/Button';
import { InlineNotice, Spinner } from '@/components/ui/Feedback';
import { Tabs } from '@/components/ui/Form';
import { TIP_DELAY, Tooltip } from '@/components/ui/Overlay';
import { cn } from '@/lib/cn';
import { useRemembered } from '@/lib/useRemembered';
import { errorMessage, formatCount, newRequestId } from '@/lib/format';
import { MOD_KEY, isMac } from '@/lib/platform';
import { assetUrl, call, renderPreview } from '@/lib/ipc/client';
import type { BrushStroke, CropSuggestion, EditMask, EditSettings, PhotoDetails, PhotoFlag, PreviewRequest, PreviewSource, RawPairInfo, UnitRect } from '@/lib/ipc/types';
import { NEUTRAL, histogram, isNeutral, type Adjust, type Histogram } from './adjust';
import { ColorGradingPanel, DenoisePanel, HistogramView, HslPanel, LevelsPanel, SharpenPanel, SliderRow, ToneCurvePanel, VignettePanel } from './AdjustControls';
import { BarButton } from './BarButton';
import { BrushOverlay } from './BrushOverlay';
import { BRUSH_DEFAULTS, BRUSH_SIZE, canAddStroke, resizeBrush, type BrushSettings, type Brushing } from './brushes';
import { CompareSlider } from './CompareSlider';
import { hiddenRight, seenPart } from './compareLine';
import { EditPresets } from './EditPresets';
import { FilterPanel } from './FilterPanel';
import { filterIsActive } from './filters';
import { GradientOverlay, type GradientTool } from './GradientOverlay';
import { isGradient, mapper, type GradientArea } from './gradients';
import { EXPOSURE_ID, KeySliderContext, nudged, plusMinus, useKeySliders, type KeySlider } from './keySliders';
import { Loupe } from './Loupe';
import { FacePointsNotice, MaskPanel, SubjectProgress } from './MaskPanel';
import { isPeopleMask, isSkyMask, isSubjectMask } from './masks';
import { applyPreset, removePreset, type PresetUse } from './presetUse';
import { RemovePanel, type RemoveTool } from './RemovePanel';
import { MIN_DRAG_PX, REMOVE_BRUSH, brushToSource, sourceToView, viewToSource } from './removals';
import { flagForKey } from './PhotoFlags';
import { BeautyPanel } from './BeautyPanel';
import { bodyAmount, faceBoxes, needsPoints, retouchIsActive, retouchMoves, tidy } from './retouch';
import { COLOR, LIGHT, PRESENCE, SliderGroup, WHITE_BALANCE } from './SliderGroup';
import { usePreviewImages } from './usePreviewImages';
import { useEditHistory, type EditHistoryState } from './useEditHistory';
import { useEditorZoom } from './useEditorZoom';
import { useFullView } from './useFullView';
import { usePixelRatio } from './usePixelRatio';
import { ViewToggle } from './ViewToggle';
import { missingParts, missingTip } from './unsupported';
import { tooSoon } from './viewerKeys';
import { useRemovals } from './useRemovals';
import { useFacePoints, useSubjectMap } from './useSubjectMap';
import {
  FULL,
  IDENTITY,
  MAX_STRAIGHTEN,
  boxToFrame,
  cutOut,
  dragCrop,
  facesFocus,
  fitAspect,
  isIdentity,
  levelDelta,
  outputSize,
  rotateCrop,
  rotatedSize,
  turn,
  type Handle,
} from './editGeometry';

type Aspect = 'free' | 'original' | '1:1' | '4:5' | '4:3' | '3:2' | '16:9';
type Tab = 'light' | 'beauty' | 'filters' | 'masks' | 'presets';
/** แท็บที่เปิด และส่วน "ตัดและหมุน" ในแท็บแสงและสี (พับอยู่เป็นค่าเริ่มต้น) กางอยู่ไหม — ไปรูปอื่นแล้วยังเหมือนเดิม */
export interface EditorPanel {
  tab: Tab;
  crop: boolean;
}
type LightValues = Pick<Adjust, 'exposure' | 'shadows' | 'whites' | 'blacks'>;
/** ตัวเลือกที่ย้อนไปพร้อมกับค่าที่แต่ง แต่ไม่ได้บันทึก */
interface Frame {
  aspect: Aspect;
  portrait: boolean;
  /** สัดส่วนนี้มาจากแบบที่ AI เสนอ ผู้ใช้ไม่ได้ล็อกเอง: เสนอครั้งต่อไปยังมีทุกสัดส่วนให้เลือก */
  suggested?: boolean;
  /** ปรับอัตโนมัติครั้งล่าสุด: เริ่มจากค่าไหน ได้ค่าไหน */
  auto?: { start: LightValues; result: LightValues };
  /** preset ที่ใช้ล่าสุด และค่าก่อนใช้ */
  preset?: PresetUse;
}
export type EditorHistory = EditHistoryState<Frame>;
/** crop = กำลังตัดและหมุน: เห็นทั้งภาพพร้อมกรอบตัด · อื่น ๆ = เห็นเฉพาะส่วนที่ตัดแล้ว */
type Mode = 'crop' | Tab;

const ASPECTS: { value: Aspect; label: string; ratio: number | null }[] = [
  { value: 'free', label: 'อิสระ', ratio: null },
  { value: 'original', label: 'ต้นฉบับ', ratio: null },
  { value: '1:1', label: '1:1', ratio: 1 },
  { value: '4:5', label: '4:5', ratio: 5 / 4 },
  { value: '4:3', label: '4:3', ratio: 4 / 3 },
  { value: '3:2', label: '3:2', ratio: 3 / 2 },
  { value: '16:9', label: '16:9', ratio: 16 / 9 },
];

const validBrush = (b: BrushSettings) => b.size >= BRUSH_SIZE.min && b.size <= BRUSH_SIZE.max && b.feather >= 0 && b.feather <= 100 && b.flow > 0 && b.flow <= 100;

/** ตำแหน่งที่เลื่อนไว้ของแผงเครื่องมือแต่ละแท็บ: หน้าแต่งภาพสร้างใหม่ทุกรูป ไปรูปถัดไปแล้วแถบที่ใช้อยู่ต้องไม่เลื่อนหาย */
const toolScroll: Partial<Record<Tab, number>> = {};

const NO_REMOVALS: NonNullable<EditSettings['removals']> = [];
const NO_BOXES: [number, number, number, number][] = [];

const HANDLES: Handle[] = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'];

// ไม่มี Mask กับรายการ Mask ว่าง (ค่าจาก Rust ไม่ส่งช่องที่ว่าง) ถือว่าเหมือนกัน
const comparable = (s: EditSettings) =>
  JSON.stringify({
    ...s,
    masks: s.masks?.length ? s.masks : undefined,
    retouch: retouchIsActive(s.retouch) ? tidy(s.retouch) : undefined,
    removals: s.removals?.length ? s.removals : undefined,
    filter: filterIsActive(s.filter) ? s.filter : undefined,
  });
const sameSettings = (a: EditSettings, b: EditSettings) => comparable(a) === comparable(b);
const geometryOf = (s: EditSettings) => JSON.stringify([s.crop, s.rotate, s.straighten]);
const sameLight = (a: LightValues, b: LightValues) => a.exposure === b.exposure && a.shadows === b.shadows && a.whites === b.whites && a.blacks === b.blacks;
const degrees = (v: number) => `${v.toFixed(1)}°`;

/** ระยะขอบรอบภาพ (px): ที่จับของกรอบตัดครึ่งหนึ่งอยู่นอกภาพ และมีที่ให้ข้อความบนภาพ */
const PAD = { x: 40, y: 32 };
/** ด้านยาวของภาพต้นทางของตัวอย่างสด (`SOURCE_EDGE` ของ `crates/core/src/preview.rs`) */
const SOURCE_EDGE = 2400;
const ZOOM_STEP = 1.4;
/** รูปทรงเดียวกัน ต่างกันแค่ขนาด (เผื่อการปัดเป็นพิกเซล) */
const sameShape = (a: { width: number; height: number }, b: { width: number; height: number }) =>
  Math.abs(a.width * b.height - a.height * b.width) <= 1.5 * Math.max(a.width, a.height, b.width, b.height);

/** กล่องหรือเมนูที่เปิดซ้อนบนหน้าแต่งภาพ (ตั้งชื่อ preset ฯลฯ) ใช้แป้นของมันเอง — ไม่นับหน้าแต่งภาพเอง และตัวดูภาพที่หน้าแต่งภาพอยู่ข้างใน
 * (โฟกัสค้างที่ปุ่มในหน้าแต่งภาพแล้ว Esc เคยไม่ทำอะไร) */
function inNestedDialog(event: KeyboardEvent): boolean {
  const holder = (event.target as Element | null)?.closest?.('[role="dialog"], [role="menu"]');
  const editor = document.querySelector('[data-testid="photo-editor"]');
  return !!holder && holder !== editor && !(editor && holder.contains(editor));
}
const isTyping = (event: KeyboardEvent) =>
  !!(event.target as Element | null)?.closest?.('input[type="text"], input[type="number"], textarea, [contenteditable="true"]');
/** event.code = ตำแหน่งปุ่ม กดได้แม้แป้นเป็นภาษาไทย (เหมือนคีย์ลัดคัดรูป) */
const isKey = (event: KeyboardEvent, letter: 'y' | 'z') => event.code === `Key${letter.toUpperCase()}` || event.key.toLowerCase() === letter;

/** รูปที่มีไฟล์ RAW คู่ (DECISIONS ข้อ 26): แต่งจาก RAW หรือบอกเหตุที่ใช้ RAW ไม่ได้ */
function RawPairNotice({ pair, fromRaw }: { pair: RawPairInfo; fromRaw: boolean }) {
  if (fromRaw && !pair.problem) {
    const missing = missingTip(pair.unsupported);
    const tip = [pair.filename, pair.lightroom && 'เริ่มจากค่าใน Lightroom', missing].filter(Boolean).join('\n');
    return (
      <Tooltip label={tip} delay={TIP_DELAY} side="left">
        <p className="flex items-center gap-1.5 text-[13px] text-muted" data-testid="editor-raw-pair">
          <Aperture className="size-4 shrink-0" aria-hidden />
          แต่งจากไฟล์ RAW คู่
          {missing && <span>· ต่างจาก Lightroom {formatCount(missingParts(pair.unsupported).length)} จุด</span>}
        </p>
      </Tooltip>
    );
  }
  if (!pair.problem) return null;
  return (
    <InlineNotice tone="warn" icon={<TriangleAlert aria-hidden />}>
      <span data-testid="editor-raw-pair">{fromRaw ? pair.problem : `แต่งจาก JPEG — ${pair.problem}`}</span>
    </InlineNotice>
  );
}

interface PhotoEditorProps {
  details: PhotoDetails;
  /** ข้อความปุ่มกลับไปหน้าที่มา เช่น "กลับไปกิจกรรม" */
  originLabel: string;
  /** ตำแหน่งของรูปนี้ในชุดที่เปิดมา · null = เปิดมารูปเดียว */
  position: { index: number; total: number } | null;
  hasPrevious: boolean;
  hasNext: boolean;
  /** ไปรูปก่อนหน้า/ถัดไป โดยหน้าแต่งภาพยังเปิดอยู่ (เรียกหลังบันทึกรูปนี้แล้ว) */
  onStep: (by: 1 | -1) => void;
  /** ไปรูปแรก/รูปสุดท้ายของชุด */
  onEdge: (end: 'first' | 'last') => void;
  /** คัดรูปนี้ · advance = แล้วไปรูปถัดไป */
  onFlag: (flag: PhotoFlag | null, advance: boolean) => void;
  onSaved: (details: PhotoDetails) => void;
  /** ออกจากโหมดแต่งภาพ (ยังอยู่ในตัวดูภาพ) */
  onDone: () => void;
  /** กลับไปหน้าที่มา */
  onExit: () => void;
  /** แถวภาพย่อของทั้งชุด · ทุกอย่างที่กดในนั้นทำหลังบันทึกรูปนี้แล้ว */
  filmstrip: (go: (act: () => void) => void) => ReactNode;
  /** เปิดมาจากรายการรูป: มีปุ่มสลับกลับไปดูเป็นตาราง */
  fromList: boolean;
  initialPanel: EditorPanel;
  onPanelChange: (panel: EditorPanel) => void;
  /** ขั้นที่เลิกทำได้ของรูปนี้ ที่เก็บไว้ตอนไปรูปอื่น */
  history?: EditorHistory;
  onKeepHistory: (history: EditorHistory) => void;
}

/**
 * แต่งภาพ — แสงและสี ตัด หมุน ปรับเอียง เฉพาะส่วน (DECISIONS ข้อ 17–18)
 * เก็บเป็นค่าในคลัง ไฟล์ต้นฉบับไม่ถูกแตะ ใบหน้าและชื่ออยู่ครบเสมอ กลับเป็นต้นฉบับได้ทุกเมื่อ
 *
 * เปิดค้างไว้แล้วไปทีละรูปด้วย ← → ได้ (ข้อ 81): บันทึกรูปนี้ให้เองก่อนไปรูปอื่นหรือออก ไม่มีขั้นถาม — ย้อนได้ด้วย "เลิกทำ" แม้ไปแล้วกลับมา
 */
export function PhotoEditor({
  details,
  originLabel,
  position,
  hasPrevious,
  hasNext,
  onStep,
  onEdge,
  onFlag,
  onSaved,
  onDone,
  onExit,
  filmstrip,
  fromList,
  initialPanel,
  onPanelChange,
  history: kept,
  onKeepHistory,
}: PhotoEditorProps) {
  // รูปที่มีไฟล์ RAW คู่: แต่งจาก RAW — ค่าที่นับว่าไม่ได้แต่งคือค่าเริ่มต้นจาก Lightroom (DECISIONS ข้อ 26)
  const pair = details.rawPairInfo;
  const fromRaw = pair?.editFromRaw ?? false;
  // ไฟล์ RAW ที่ไม่มีคู่: ค่าที่นับว่าไม่ได้แต่งคือค่าตั้งต้นของ RAW — ความคมและลดนอยส์สีแบบ Lightroom (ข้อ 50)
  const unedited = (fromRaw ? pair?.start : details.rawStart) ?? IDENTITY;
  // จุดตั้งต้นไม่ใช่ "ไม่ปรับอะไรเลย": เทียบกับค่าตั้งต้น และกลับค่าเดิม = กลับไปค่าตั้งต้น
  const hasStart = fromRaw || details.rawStart != null;
  const saved = details.edit?.settings ?? unedited;
  const history = useEditHistory<Frame>(saved, { aspect: 'free', portrait: false }, sameSettings, kept);
  const { settings, setSettings, reset, ask, setFrame, undo, redo } = history;
  /** ค่าล่าสุดที่หน้านี้ส่งไปบันทึกเอง */
  const stored = useRef(saved);
  const { aspect, portrait, suggested } = history.frame;
  const [panel, setPanel] = useState<EditorPanel>(initialPanel);
  const { tab } = panel;
  const mode: Mode = tab === 'light' && panel.crop ? 'crop' : tab;
  const showPanel = (next: EditorPanel) => {
    setPanel(next);
    onPanelChange(next);
  };
  const tools = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (tools.current) tools.current.scrollTop = toolScroll[tab] ?? 0;
  }, [tab]);
  const setCropOpen = (crop: boolean) => {
    if (crop) {
      setPicking(false);
      setLoupePicking(false);
    } else {
      setLeveling(false);
    }
    showPanel({ ...panel, crop });
  };
  // ไล่ผ่านหลายรูปเร็ว ๆ: รูปที่ผ่านไปเฉย ๆ ไม่สั่งงานหนัก (ถอด RAW หาตัวคน) ให้ค้างคิว — เห็นภาพที่เตรียมไว้แล้วแทน
  const [settled, setSettled] = useState(false);
  useEffect(() => {
    const t = window.setTimeout(() => setSettled(true), 120);
    return () => window.clearTimeout(t);
  }, []);
  const [straightening, setStraightening] = useState(false);
  // AI ช่วยจัดองค์ประกอบ (DECISIONS ข้อ 38): กรอบที่เสนอ และโหมดลากเส้นให้ตรง
  const [suggestions, setSuggestions] = useState<CropSuggestion[] | null>(null);
  const [leveling, setLeveling] = useState(false);
  // กรอบที่เสนอคิดบนภาพที่หมุน/เอียงตามค่าขณะนั้น — หมุนหรือเอียงใหม่แล้วใช้ไม่ได้
  const frameKey = `${settings.rotate}|${settings.straighten}`;
  const [suggestedFor, setSuggestedFor] = useState(frameKey);
  if (suggestions && suggestedFor !== frameKey) {
    setSuggestions(null);
    setSuggestedFor(frameKey);
  }
  const [before, setBefore] = useState(false);
  // เส้นเทียบก่อน–หลัง (DECISIONS ข้อ 94): เปิดค้างไว้ข้ามรูป และจำตำแหน่งเส้น
  const [comparing, setComparing] = useRemembered('editor.compare', false);
  const [hist, setHist] = useState<Histogram | null>(null);
  // หลอดดูดสี: คลิกจุดที่ควรเป็นสีขาว/เทา เพื่อตั้งอุณหภูมิสีและโทนสี
  const [picking, setPicking] = useState(false);
  // ช่องขยาย 100% (DECISIONS ข้อ 49): จุดที่ดู (สัดส่วนของภาพที่ตัดแล้ว) และโหมดคลิกเลือกจุดบนภาพ
  const [loupePoint, setLoupePoint] = useState({ x: 0.5, y: 0.5 });
  const [loupePicking, setLoupePicking] = useState(false);
  // ชี้ที่ preset ฟิลเตอร์ หรือแบบแต่งหน้า: ดูตัวอย่างบนภาพก่อนใช้
  const [trying, setTrying] = useState<Partial<Pick<EditSettings, 'adjust' | 'filter' | 'retouch'>> | null>(null);
  // ปรับเฉพาะส่วน: บริเวณที่เลือก และบริเวณที่แสดงเป็นสีแดงทับ (กดค้าง / เพิ่งเพิ่ม)
  const [activeMask, setActiveMask] = useState<string | null>(null);
  const [showArea, setShowArea] = useState<string | null>(null);
  // วาด Mask ไล่ระดับ/วงกลมอันใหม่บนภาพ (DECISIONS ข้อ 45)
  const [gradientTool, setGradientTool] = useState<GradientTool | null>(null);
  // ระบายด้วยแปรงบน Mask ที่เลือก (DECISIONS ข้อ 46): แปรง และแสดงบริเวณเป็นสีแดงระหว่างระบาย
  const [brushing, setBrushing] = useState<Brushing | null>(null);
  const [brush, setBrush] = useRemembered<BrushSettings>('editor.brush', BRUSH_DEFAULTS, validBrush);
  const [brushOverlay, setBrushOverlay] = useState(true);
  // Mask ตัวคน (DECISIONS ข้อ 40): Rust หาตัวคนของรูปนี้ครั้งแรกที่ต้องใช้ แล้วตัวอย่างสดวาดใหม่
  // ตัวผอม (ข้อ 41) ใช้ภาพน้ำหนักเดียวกัน + ฉากหลังที่เติมจากภาพต้นทางของตัวอย่างสด
  // ลบคน/สิ่งของ (ข้อ 42): ลากกรอบบนภาพ · ชี้ที่รายการแล้วแสดงกรอบนั้น
  const [drawing, setDrawing] = useState<RemoveTool | null>(null);
  // ขนาดแปรงบนจอ (เส้นผ่านศูนย์กลาง พิกเซล)
  const [brushSize, setBrushSize] = useRemembered('editor.removeBrush', 36, (v) => v >= REMOVE_BRUSH.min && v <= REMOVE_BRUSH.max);
  const [hoverRemoval, setHoverRemoval] = useState<string | null>(null);
  const removals = useMemo(() => settings.removals ?? [], [settings.removals]);
  const removing = useRemovals(details.id, settled ? removals : NO_REMOVALS, fromRaw);
  const subject = useSubjectMap(details.id, {
    mask: settled && (settings.masks ?? []).some(isSubjectMask),
    body: settled && bodyAmount(settings.retouch) > 0,
    fromRaw,
    parts: settled && (settings.masks ?? []).some(isPeopleMask),
    sky: settled && (settings.masks ?? []).some(isSkyMask),
  });
  // จุดบนใบหน้า (แต่งหน้า — DECISIONS ข้อ 98): ของกรอบในรูปตอนนี้ (แท็บแต่งหน้า) และของกรอบที่บันทึกไว้กับการแต่ง (ปกติเป็นชุดเดียวกัน)
  const boxes = useMemo(() => faceBoxes(details.faces), [details.faces]);
  const points = useFacePoints(details.id, boxes, settled && tab === 'beauty');
  const used = useFacePoints(details.id, settings.retouch?.faces ?? NO_BOXES, settled && needsPoints(settings.retouch));
  const drawn = subject.token + removing.token + points.token + used.token;
  // ค่าที่วาดบนภาพ: ระหว่างชี้ที่ preset หรือฟิลเตอร์ใช้ค่าของสิ่งที่ชี้ (memo ไว้ ไม่ให้วาดซ้ำทุกครั้งที่ฮิสโตแกรมอัปเดต)
  const shown = useMemo(() => (trying ? { ...settings, ...trying } : settings), [settings, trying]);
  // ภาพต้นทางของตัวอย่างสด (Rust ถอดเองแล้ววาดทุกเฟรม — DECISIONS ข้อ 30) · RAW: Rust คิดแสงสีด้วยสูตรของ RAW เอง
  const sourceKind: PreviewSource = fromRaw ? 'rawframe' : 'original';
  // ภาพแรกขึ้นแล้ว (ปุ่มที่ต้องใช้ภาพต้นทางกดได้)
  const [ready, setReady] = useState(false);
  const dirty = !sameSettings(settings, saved);
  const atStart = hasStart ? sameSettings(settings, unedited) : isIdentity(settings);
  const cropAtStart = geometryOf(settings) === geometryOf(unedited);
  const lightAtStart = hasStart ? JSON.stringify(settings.adjust) === JSON.stringify(unedited.adjust) : isNeutral(settings.adjust);

  const W = details.width;
  const H = details.height;
  const r = rotatedSize(W, H, settings.rotate);
  const frameAspect = r.w / r.h;
  const out = outputSize(W, H, settings);

  // รูปนี้ถูกแต่งจากที่อื่นระหว่างเปิดอยู่ (ผู้ช่วย AI ในแผงข้าง ๆ): ใช้ค่าใหม่เป็นอีกหนึ่งขั้น เลิกทำได้ — ไม่งั้นตอนออกจากรูปนี้ค่าเก่าจะไปทับ
  const known = useRef(saved);
  useEffect(() => {
    if (sameSettings(saved, known.current)) return;
    known.current = saved;
    if (!sameSettings(saved, stored.current)) setSettings(saved, { step: true });
  }, [saved, setSettings]);

  const ratioOf = (a: Aspect, upright = portrait): number | null => {
    if (a === 'original') return frameAspect;
    const base = ASPECTS.find((x) => x.value === a)?.ratio ?? null;
    return base && upright ? 1 / base : base;
  };
  const ratio = ratioOf(aspect);

  // ออกจากรูปนี้ทุกทาง (รูปอื่น · เสร็จ · กลับไปหน้าที่มา) = บันทึกก่อนแล้วจึงไป · บันทึกไม่ได้ = อยู่ที่รูปเดิมพร้อมเหตุ ค่าที่แต่งไม่หาย
  const save = useMutation({
    mutationFn: () => call('save_photo_edit', { photoId: details.id, settings }),
    onError: (e) => toast.error(errorMessage(e)),
  });
  const leaving = useRef(false);
  const gone = useRef(false);
  const leave = async (go: () => void, { tell = false } = {}) => {
    if (leaving.current) return;
    onKeepHistory(history.state);
    if (!dirty) return go();
    leaving.current = true;
    stored.current = settings;
    try {
      const result = await save.mutateAsync();
      onSaved(result);
      // ผู้ใช้ไปหน้าอื่นแล้วระหว่างรอ: ไม่พากลับมา
      if (gone.current) return;
      if (tell) toast.success(result.edit ? 'บันทึกการแต่งแล้ว' : 'กลับเป็นภาพต้นฉบับแล้ว');
      go();
    } catch {
      stored.current = saved; // แจ้งเหตุแล้วใน onError
    } finally {
      leaving.current = false;
    }
  };
  const done = () => void leave(onDone, { tell: true });
  // ไปหน้าอื่นโดยไม่ผ่านปุ่มในนี้ (เมนูซ้าย ⌘K ลิงก์ในผู้ช่วย AI): หน้าแต่งภาพถูกถอดไปเลย — บันทึกให้เหมือนกัน การแต่งไม่หาย
  const onGone = useRef(() => {});
  onGone.current = () => {
    onKeepHistory(history.state);
    if (!dirty || sameSettings(settings, stored.current)) return;
    stored.current = settings;
    call('save_photo_edit', { photoId: details.id, settings }).then(onSaved, (e: unknown) => toast.error(`บันทึกการแต่งของ ${details.filename} ไม่สำเร็จ: ${errorMessage(e)}`));
  };
  useEffect(() => {
    gone.current = false;
    return () => {
      gone.current = true;
      onGone.current();
    };
  }, []);

  // Esc ระหว่างใช้หลอดดูดสี/ลากเส้นให้ตรง = เลิกโหมดนั้น ไม่ใช่ออกจากหน้าแต่งภาพ
  const dismiss = () => {
    if (picking) setPicking(false);
    else if (loupePicking) setLoupePicking(false);
    else if (leveling) setLeveling(false);
    else if (drawing) setDrawing(null);
    else if (gradientTool) setGradientTool(null);
    else if (brushing) setBrushing(null);
    else done();
  };

  // แป้นของหน้าแต่งภาพ: Esc · ← → ไปรูปอื่น · P X U คัด
  // ← → ไปรูปอื่นแม้เพิ่งลากแถบเลื่อนหรือคลิกแท็บไว้ (แบบ Lightroom — ปรับแถบทีละน้อยใช้ ↑ ↓) จึงต้องรับก่อนถึงตัวแถบ ·
  // ของที่ใช้ ← → เอง (จุดบนเส้นโค้ง วงล้อสี ช่องขยาย หรือแท็บที่เลือกด้วยแป้น) ได้แป้นไปก่อน
  // + − ปรับแถบที่เลือก (DECISIONS ข้อ 86) และขึ้นค่าที่ได้บนภาพชั่วครู่ — แถบอาจเลื่อนพ้นจออยู่
  const keys = useKeySliders(tab);
  const keySlider = (): KeySlider => {
    const exposure = LIGHT[0]!;
    const value = settings.adjust.exposure;
    return keys.current() ?? { ...exposure, value, text: exposure.format!(value), onChange: (v) => setAdjust({ exposure: v }) };
  };
  const [pressed, setPressed] = useState(0);
  const [keyed, setKeyed] = useState<Pick<KeySlider, 'label' | 'text'> | null>(null);
  const keyedNow = useRef(keySlider);
  keyedNow.current = keySlider;
  useLayoutEffect(() => {
    if (!pressed) return;
    const { label, text } = keyedNow.current();
    setKeyed({ label, text });
    const t = window.setTimeout(() => setKeyed(null), 1200);
    return () => window.clearTimeout(t);
  }, [pressed]);
  const nudge = (direction: 1 | -1, at: number) => {
    setTrying(null);
    const slider = keySlider();
    history.typed(keys.current() ? keys.target : EXPOSURE_ID, at, () => slider.onChange(nudged(slider, direction)));
    setPressed((n) => n + 1);
  };

  const byPointer = useRef(false);
  const onKeyNow = useRef<(event: KeyboardEvent, first: boolean) => void>(() => {});
  onKeyNow.current = (event, first) => {
    if (inNestedDialog(event)) return;
    if (event.key === 'Escape') {
      if (!first) return;
      event.preventDefault();
      event.stopPropagation();
      dismiss();
      return;
    }
    if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey || isTyping(event)) return;
    const el = event.target as Element | null;
    const early = !!el?.closest?.('input[type="range"]') || (byPointer.current && !!el?.closest?.('[role="tab"]'));
    if (first !== early) return;
    const flag = flagForKey(event);
    const direction = plusMinus(event);
    if (direction) nudge(direction, event.timeStamp);
    else if (flag !== undefined) void leave(() => onFlag(flag, flag !== null));
    else if (event.key === 'ArrowLeft') void (hasPrevious && !tooSoon(event) && leave(() => onStep(-1)));
    else if (event.key === 'ArrowRight') void (hasNext && !tooSoon(event) && leave(() => onStep(1)));
    else if (!early && (event.key === 'Home' || event.key === 'End')) void leave(() => onEdge(event.key === 'Home' ? 'first' : 'last'));
    else return;
    event.preventDefault();
    event.stopPropagation();
  };
  useEffect(() => {
    const capture = (event: KeyboardEvent) => {
      if (event.key === 'Tab') byPointer.current = false;
      onKeyNow.current(event, true);
    };
    const bubble = (event: KeyboardEvent) => onKeyNow.current(event, false);
    const pointer = () => {
      byPointer.current = true;
    };
    window.addEventListener('keydown', capture, true);
    window.addEventListener('keydown', bubble);
    window.addEventListener('pointerdown', pointer, true);
    return () => {
      window.removeEventListener('keydown', capture, true);
      window.removeEventListener('keydown', bubble);
      window.removeEventListener('pointerdown', pointer, true);
    };
  }, []);
  // ย้อนกลับ (ปุ่มข้างของเมาส์ / ⌘[) ระหว่างแต่งภาพ = Esc: บันทึกแล้วกลับไปที่ตัวดูภาพ
  // ไปข้างหน้า (⌘]) ไม่ทำอะไรระหว่างแต่งภาพ — ไม่ให้เปลี่ยนหน้าไปโดยไม่ได้บันทึก
  useHistoryGuard((direction) => {
    if (direction === 'back') dismiss();
    return true;
  });

  // Mask ที่กำลังระบายถูกลบ (หรือถูกแทนด้วย preset/คืนค่า) = เลิกระบาย — ไม่งั้น Esc ครั้งถัดไปจะดูเหมือนไม่ทำอะไร
  useEffect(() => {
    if (brushing && !(settings.masks ?? []).some((m) => m.id === brushing.maskId)) setBrushing(null);
  }, [brushing, settings.masks]);

  // ระหว่างระบาย: [ ] ย่อ/ขยายแปรง (แบบ Lightroom)
  useEffect(() => {
    if (!brushing) return;
    const onKey = (event: KeyboardEvent) => {
      if (isTyping(event)) return;
      // event.code = ตำแหน่งปุ่ม กดได้แม้แป้นเป็นภาษาไทย (เหมือนคีย์ลัดคัดรูป)
      const bigger = event.code === 'BracketRight' || event.key === ']';
      if ((bigger || event.code === 'BracketLeft' || event.key === '[') && !event.metaKey && !event.ctrlKey && !event.altKey) {
        event.preventDefault();
        setBrush({ ...brush, size: resizeBrush(brush.size, bigger) });
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [brushing, brush, setBrush]);

  // เลิกทำ ⌘Z · ทำซ้ำ ⇧⌘Z หรือ Ctrl+Y (DECISIONS ข้อ 75) — ช่องพิมพ์และกล่องที่เปิดซ้อนอยู่ใช้ ⌘Z ของตัวเอง
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!(event.metaKey || event.ctrlKey) || event.altKey || inNestedDialog(event) || isTyping(event)) return;
      const again = (isKey(event, 'z') && event.shiftKey) || (isKey(event, 'y') && event.ctrlKey);
      if (!again && !isKey(event, 'z')) return;
      event.preventDefault();
      if (again) redo();
      else undo();
      // ระบายโดยปิดสีแดงไว้: ให้เห็นว่าบริเวณเหลือเท่าไรชั่วครู่
      if (brushing && !brushOverlay) flashArea(brushing.maskId);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [undo, redo, brushing, brushOverlay]);

  const chooseAspect = (a: Aspect, upright = portrait) => {
    const next = ratioOf(a, upright);
    const frame = { aspect: a, portrait: upright, suggested: false };
    if (next) setSettings((s) => ({ ...s, crop: fitAspect(s.crop, next, frameAspect) }), { frame });
    else setFrame(frame);
  };

  const rotate = (direction: 1 | -1) => {
    const flips = aspect !== 'free' && aspect !== 'original';
    setSettings((s) => ({ ...s, rotate: turn(s.rotate, direction), crop: rotateCrop(s.crop, direction) }), { frame: { portrait: flips ? !portrait : portrait } });
  };

  /** จำนวนครั้งที่แทนแสงและสีทั้งชุด (รีเซ็ตแสงและสี · ใช้ preset): ผลที่ขอไว้ก่อนหน้านั้นใช้ไม่ได้แล้ว แม้ค่าของแถบจะบังเอิญเท่าเดิม */
  const relit = useRef(0);
  const setAdjust = (patch: Partial<Adjust>, step?: { step: boolean }) => setSettings((s) => ({ ...s, adjust: { ...s.adjust, ...patch } }), step);

  // ปรับอัตโนมัติจากภาพที่ตัดแล้ว (DECISIONS ข้อ 74): ค่าแสงคิดใหม่จากค่าตั้งต้นของรูป · เงา จุดขาว จุดดำ ปรับต่อจากค่าที่ตั้งไว้ (ของ preset หรือที่ลากไว้)
  // ไม่ล้างเป็น 0 · กดซ้ำเริ่มจากจุดเดิม จึงได้ค่าเดิม
  const auto = async () => {
    const usable = ask(({ adjust: a }) => [relit.current, a.exposure, a.shadows, a.whites, a.blacks]);
    try {
      const now = settings.adjust;
      const base = unedited.adjust.exposure;
      const last = history.frame.auto;
      const start: LightValues = last && sameLight(last.result, now) ? last.start : { exposure: base, shadows: now.shadows, whites: now.whites, blacks: now.blacks };
      const s = await call('preview_auto_light', { photoId: details.id, source: sourceKind, settings: { ...settings, adjust: { ...now, ...start } } });
      if (!usable()) return;
      // ต่างกันไม่ถึง 0.1 EV มองไม่ออก: คงค่าที่ตั้งไว้
      if (sameLight({ ...s, exposure: now.exposure }, now) && Math.abs(s.exposure - now.exposure) <= 0.1) {
        toast.info('แสงของรูปนี้พอดีแล้ว จึงไม่ได้ปรับเพิ่ม');
        return;
      }
      setSettings((v) => ({ ...v, adjust: { ...v.adjust, ...s } }), { step: true, frame: { auto: { start, result: s } } });
      if (s.exposure === base && now.exposure !== base) toast.info('แสงตั้งต้นของรูปนี้พอดีอยู่แล้ว จึงคืนค่าแสง');
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };

  // AI ช่วยจัดองค์ประกอบ: ความเอียงจากเส้นตรงในภาพ · กรอบตัดที่เสนอ (Rust คิดจากภาพต้นทางและใบหน้าของรูป)
  const composition = useMutation({
    mutationFn: (_: { what: 'tilt' | 'crop'; frame: string; usable: () => boolean }) => call('suggest_composition', { photoId: details.id, source: sourceKind, settings, ratio: suggested ? null : ratio }),
    onSuccess: (r, { what, frame, usable }) => {
      if (what === 'crop') {
        // หมุนหรือเอียงใหม่ระหว่างรอ: กรอบนี้คิดจากภาพก่อนหน้า
        if (frame !== frameKey) return;
        setSuggestions(r.crops);
        setSuggestedFor(frameKey);
        if (r.crops.length === 0) toast.info('ยังหากรอบที่เหมาะกับรูปนี้ไม่ได้ ลองเลือกสัดส่วน “อิสระ” แล้วลองใหม่');
        return;
      }
      if (!usable()) return;
      if (r.straighten === null) {
        toast.info('ไม่พบเส้นที่ยืนยันความเอียงได้ชัด', { description: 'ลอง “ลากเส้นให้ตรง” ตามขอบฟ้า ขอบอาคาร หรือเสาแทน' });
      } else if (Math.abs(r.straighten - settings.straighten) < 0.2) {
        toast.info('ภาพตรงอยู่แล้วตามเส้นในภาพ');
      } else {
        const value = Math.round(r.straighten * 10) / 10;
        setSettings((s) => ({ ...s, straighten: value }), { step: true });
        setSuggestions(null);
        toast.success(`ปรับเอียง ${value.toFixed(1)}° ตามเส้นตรงในภาพแล้ว`, { description: 'ไม่ตรงใจปรับต่อได้ที่แถบปรับเอียง หรือลากเส้นให้ตรงเอง' });
      }
    },
    onError: (e) => toast.error(errorMessage(e)),
  });
  /** จำนวนครั้งที่รีเซ็ตการตัดและหมุน: องศาที่ขอไว้ก่อนหน้านั้นใช้ไม่ได้แล้ว */
  const reframed = useRef(0);
  const compose = (what: 'tilt' | 'crop') => composition.mutate({ what, frame: frameKey, usable: ask((s) => [reframed.current, s.rotate, s.straighten]) });
  const resetCrop = () => {
    reframed.current += 1;
    setLeveling(false);
    const { crop, rotate: turned, straighten } = unedited;
    setSettings((s) => ({ ...s, crop, rotate: turned, straighten }), { frame: { aspect: 'free', portrait: false, suggested: false } });
  };
  const applySuggestion = (c: CropSuggestion) => {
    const map: Record<string, [Aspect, boolean] | undefined> = {
      original: ['original', portrait],
      '1:1': ['1:1', false],
      '3:2': ['3:2', false],
      '2:3': ['3:2', true],
      '4:3': ['4:3', false],
      '16:9': ['16:9', false],
      '4:5': ['4:5', true],
    };
    const next = map[c.ratio];
    setSettings((s) => ({ ...s, crop: c.crop }), next && { frame: { aspect: next[0], portrait: next[1], suggested: true } });
  };
  const level = (delta: number) => {
    const value = Math.max(-MAX_STRAIGHTEN, Math.min(MAX_STRAIGHTEN, Math.round((settings.straighten + delta) * 10) / 10));
    setLeveling(false);
    setSuggestions(null);
    setSettings((s) => ({ ...s, straighten: value }));
    toast.success(`ปรับเอียงเป็น ${value.toFixed(1)}° ตามเส้นที่ลากแล้ว`);
  };

  const faces = details.faces.map((face) => {
    const box = boxToFrame(W, H, settings, face.sourceBbox);
    return { face, box, cut: cutOut(box, settings.crop) };
  });
  const cutCount = faces.filter((f) => f.cut).length;
  // ส่วนที่เห็นเมื่อไม่ได้กำลังตัดและหมุน = กรอบตัด (กรอบที่ลากบนภาพเป็นสัดส่วนของส่วนนี้)
  const shownView = mode === 'crop' ? FULL : (settings.crop ?? FULL);
  const removalBoxes = removals.map((r, i) => ({
    id: r.id,
    n: i + 1,
    box: sourceToView(W, H, settings, shownView, r.rect),
    busy: removing.phase === 'preparing',
    highlight: hoverRemoval === r.id,
  }));
  // หัวข้อ "ตัดและหมุน" ที่พับอยู่บอกว่ารูปนี้ตัดหรือเอียงไว้แล้ว
  const framed = [
    ...(settings.crop ? ['ตัด'] : []),
    ...(settings.rotate ? [`หมุน ${settings.rotate}°`] : []),
    ...(settings.straighten ? [`เอียง ${degrees(settings.straighten)}`] : []),
  ].join(' · ');
  const addBrush = (points: { x: number; y: number }[], radius: number) => {
    const part = brushToSource(W, H, settings, shownView, points, radius);
    if (part) setSettings((s) => ({ ...s, removals: [...(s.removals ?? []), { id: newRequestId(), ...part }] }));
  };
  // Mask ไล่ระดับ/วงกลมที่เลือกอยู่: แสดงเส้นและจุดจับบนภาพ ลากแล้วแก้ Mask นั้น
  const selectedMask = (settings.masks ?? []).find((m) => m.id === activeMask);
  const gradientArea = tab === 'masks' && !before && !brushing && selectedMask && isGradient(selectedMask.area) ? selectedMask.area : null;
  const changeGradient = (area: GradientArea) =>
    setSettings((s) => ({ ...s, masks: (s.masks ?? []).map((m) => (m.id === activeMask ? { ...m, area } : m)) }));
  const createGradient = (area: GradientArea) => {
    const id = newRequestId();
    setSettings((s) => ({ ...s, masks: [...(s.masks ?? []), { id, area, adjust: NEUTRAL, amount: 100, invert: false }] }));
    setActiveMask(id);
    setGradientTool(null);
    // ให้เห็นบริเวณที่ได้ชั่วครู่
    setShowArea(id);
    window.setTimeout(() => setShowArea((cur) => (cur === id ? null : cur)), 1400);
  };
  const chooseRemoveTool = (t: RemoveTool | null) => {
    setDrawing(t);
    if (t) {
      setGradientTool(null);
      setBrushing(null);
    }
  };
  const chooseGradientTool = (t: GradientTool | null) => {
    setGradientTool(t);
    if (t) {
      setDrawing(null);
      setBrushing(null);
    }
  };
  // แปรง (DECISIONS ข้อ 46): ระบายบน Mask ที่เลือก · เลือก Mask อื่น/เปลี่ยนแท็บ = เลิกระบาย
  // สีแดงเป็นตัวช่วยตอนระบาย ไม่ใช่ของที่ค้างทับภาพ (DECISIONS ข้อ 70): ค้างไว้เฉพาะ Mask ที่ยังไม่ได้ปรับค่า (ไม่งั้นมองไม่เห็นว่าระบายตรงไหน) ·
  // ปรับค่าเมื่อไรปิดเอง · ปิดอยู่แล้วระบาย = ขึ้นชั่วครู่ให้เห็นบริเวณ แล้วกลับเป็นผลของการปรับ
  const areaFlash = useRef(0);
  useEffect(() => () => window.clearTimeout(areaFlash.current), []);
  const flashArea = (id: string) => {
    setShowArea(id);
    window.clearTimeout(areaFlash.current);
    areaFlash.current = window.setTimeout(() => setShowArea((cur) => (cur === id ? null : cur)), 1400);
  };
  const chooseBrushing = (b: Brushing | null) => {
    setBrushing(b);
    if (b) {
      setDrawing(null);
      setGradientTool(null);
      setActiveMask(b.maskId);
      if (!brushing || brushing.maskId !== b.maskId) {
        const mask = (settings.masks ?? []).find((m) => m.id === b.maskId);
        const adjusted = !!mask && !isNeutral(mask.adjust);
        setBrushOverlay(!adjusted);
        if (adjusted) flashArea(b.maskId);
      }
    }
  };
  // ปรับค่าของ Mask ที่กำลังระบาย (ลุคสำเร็จรูป แถบเลื่อน ความแรง) = อยากเห็นผล: ปิดสีแดง
  const changeMasks = (masks: EditMask[]) => {
    const now = brushing && masks.find((m) => m.id === brushing.maskId);
    const was = brushing && (settings.masks ?? []).find((m) => m.id === brushing.maskId);
    if (now && was && (now.adjust !== was.adjust || now.amount !== was.amount)) setBrushOverlay(false);
    setSettings((s) => ({ ...s, masks }));
  };
  const selectMask = (id: string | null) => {
    setActiveMask(id);
    if (brushing && brushing.maskId !== id) setBrushing(null);
  };
  const withStrokes = (m: EditMask, strokes: BrushStroke[]): EditMask => {
    const { strokes: _old, ...rest } = m;
    return strokes.length ? { ...rest, strokes } : rest;
  };
  // เส้นที่ระบายเข้าคิวทีละเส้น (เส้นที่ต้องถาม Rust ก่อนไม่ถูกเส้นถัดไปแซง)
  const strokeQueue = useRef<Promise<void>>(Promise.resolve());
  const addStroke = (stroke: BrushStroke) => {
    const target = brushing && (settings.masks ?? []).find((m) => m.id === brushing.maskId);
    if (!target) return;
    if (!canAddStroke(target, stroke)) {
      toast.info('ระบายใน Mask นี้ครบจำนวนที่เก็บได้แล้ว', { description: 'ย้อนเส้นที่ไม่ต้องการออก หรือเพิ่ม Mask แปรงอีกอัน' });
      return;
    }
    const add = (made: BrushStroke) => {
      setSettings((s) => ({ ...s, masks: (s.masks ?? []).map((m) => (m.id === target.id ? withStrokes(m, [...(m.strokes ?? []), made]) : m)) }), { step: true });
      if (!brushOverlay) flashArea(target.id);
    };
    // รีทัชที่ขยับเนื้อภาพ (หน้าเรียว หน้าผอม ตัวผอม): เส้นเก็บเป็นจุดบนภาพเดิมของเนื้อภาพที่ระบาย — อยู่ใต้แปรงพอดีและตามตัวคนไป (DECISIONS ข้อ 69)
    const moved = retouchMoves(settings.retouch);
    strokeQueue.current = strokeQueue.current.then(async () => {
      if (!moved) return add(stroke);
      try {
        const { points } = await call('brush_points', { photoId: details.id, source: sourceKind, settings, points: stroke.points });
        add({ ...stroke, points });
      } catch {
        // ถามไม่ได้ = เก็บเส้นตามที่ระบาย (ดีกว่าเส้นหาย)
        add(stroke);
      }
    });
  };
  const undoStroke = (maskId: string) => {
    setSettings((s) => ({ ...s, masks: (s.masks ?? []).map((m) => (m.id === maskId && m.strokes?.length ? withStrokes(m, m.strokes.slice(0, -1)) : m)) }));
    if (!brushOverlay) flashArea(maskId);
  };
  // ระบายได้เฉพาะในแท็บเฉพาะส่วน บน Mask ที่ยังอยู่
  const activeBrushing = tab === 'masks' && brushing && (settings.masks ?? []).some((m) => m.id === brushing.maskId) ? brushing : null;
  // ล้อเมาส์ระหว่างใช้แปรง = ขนาดแปรง · ล้อส่งมาทีละน้อยและถี่กว่าที่หน้าจอวาดใหม่ จึงคูณต่อจากค่าล่าสุดโดยไม่ปัดเป็นจำนวนเต็ม
  const wheelSize = useRef(0);
  const [brushNow, brushRange, sizeBrush] =
    drawing === 'brush' ? ([brushSize, REMOVE_BRUSH, setBrushSize] as const) : ([brush.size, BRUSH_SIZE, (size: number) => setBrush({ ...brush, size })] as const);
  wheelSize.current = brushNow;
  const wheelBrush = (factor: number) => {
    wheelSize.current = Math.min(brushRange.max, Math.max(brushRange.min, wheelSize.current * factor));
    sizeBrush(wheelSize.current);
  };
  const addRemoval = (box: UnitRect) => {
    setDrawing(null);
    const rect = viewToSource(W, H, settings, shownView, box);
    if (rect[2] < 0.005 || rect[3] < 0.005) return;
    setSettings((s) => ({ ...s, removals: [...(s.removals ?? []), { id: newRequestId(), rect }] }));
  };

  return (
    <div role="dialog" aria-modal="true" aria-label="แต่งภาพ" data-state="open" data-testid="photo-editor" className="absolute inset-0 flex flex-col bg-canvas">
      <div data-tauri-drag-region="deep" className="flex min-h-[60px] shrink-0 flex-wrap items-center gap-x-3 gap-y-2 border-b border-line bg-surface px-4 py-2">
        <h2 className="sr-only">แต่งภาพ</h2>
        {/* ชื่อไฟล์ยาวถูกตัดท้ายก่อน ไม่ดันปุ่มตกไปบรรทัดที่สอง */}
        <div className="flex min-w-0 flex-1 basis-80 items-center gap-x-3">
          <Button size="sm" icon={<ArrowLeft className="size-4" aria-hidden />} disabled={save.isPending} onClick={() => void leave(onExit)} title="บันทึกรูปนี้แล้วกลับไปหน้าที่มา" data-testid="editor-exit">
            {originLabel}
          </Button>
          {fromList && <ViewToggle view="large" onChange={() => void leave(onExit)} />}
          <p className="min-w-0 truncate text-sm font-semibold text-ink" title={details.filename} data-testid="editor-filename">
            {details.filename}
          </p>
          {position && (
            <div className="flex shrink-0 items-center gap-1">
              <IconButton label="รูปก่อนหน้า (←) — บันทึกรูปนี้ให้เอง" size="sm" disabled={!hasPrevious} onClick={() => void leave(() => onStep(-1))} className="border border-line-strong" data-testid="editor-prev">
                <ChevronLeft className="size-4" aria-hidden />
              </IconButton>
              <span className="min-w-[64px] text-center text-[13.5px] text-muted tabular-nums" aria-live="polite" data-testid="editor-position">
                {formatCount(position.index + 1)} / {formatCount(position.total)}
              </span>
              <IconButton label="รูปถัดไป (→) — บันทึกรูปนี้ให้เอง" size="sm" disabled={!hasNext} onClick={() => void leave(() => onStep(1))} className="border border-line-strong" data-testid="editor-next">
                <ChevronRight className="size-4" aria-hidden />
              </IconButton>
            </div>
          )}
          <div className="flex shrink-0 items-center gap-1" role="group" aria-label="คัดรูป">
            <IconButton
              label={details.flag === 'pick' ? 'เลือกไว้แล้ว — กดอีกครั้งเพื่อล้าง (U)' : 'เลือกรูปนี้ (P)'}
              size="sm"
              aria-pressed={details.flag === 'pick'}
              onClick={() => onFlag(details.flag === 'pick' ? null : 'pick', false)}
              className={cn('border', details.flag === 'pick' ? 'border-ok bg-ok text-white hover:bg-ok hover:text-white' : 'border-line-strong')}
              data-testid="editor-flag-pick"
            >
              <Flag className="size-4" fill={details.flag === 'pick' ? 'currentColor' : 'none'} aria-hidden />
            </IconButton>
            <IconButton
              label={details.flag === 'reject' ? 'ไม่เอาแล้ว — กดอีกครั้งเพื่อล้าง (U)' : 'ไม่เอารูปนี้ (X) — ไฟล์ไม่ถูกลบ'}
              size="sm"
              aria-pressed={details.flag === 'reject'}
              onClick={() => onFlag(details.flag === 'reject' ? null : 'reject', false)}
              className={cn('border', details.flag === 'reject' ? 'border-ink bg-ink text-surface hover:bg-ink hover:text-surface' : 'border-line-strong')}
              data-testid="editor-flag-reject"
            >
              <Ban className="size-4" aria-hidden />
            </IconButton>
          </div>
        </div>
        <div className="flex shrink-0" role="group" aria-label="เลิกทำและทำซ้ำ">
          <Button
            size="sm"
            variant="ghost"
            icon={<Undo2 className="size-4" aria-hidden />}
            disabled={!history.canUndo}
            onClick={undo}
            title={`เลิกทำการแต่งขั้นล่าสุด (${MOD_KEY} Z)`}
            data-testid="editor-undo"
          >
            เลิกทำ
          </Button>
          <Button
            size="sm"
            variant="ghost"
            icon={<Redo2 className="size-4" aria-hidden />}
            disabled={!history.canRedo}
            onClick={redo}
            title={`ทำขั้นที่เพิ่งเลิกอีกครั้ง (${isMac ? '⇧ ⌘ Z' : 'Ctrl Y'})`}
            data-testid="editor-redo"
          >
            ทำซ้ำ
          </Button>
        </div>
        <Button size="sm" variant="ghost" disabled={atStart} onClick={() => reset(unedited)} title="คืนทุกอย่างของรูปนี้: แสง สี ตัด หมุน ฟิลเตอร์ และเฉพาะส่วน (เลิกทำได้)" data-testid="editor-reset">
          รีเซ็ตทั้งหมด
        </Button>
        <Button
          size="sm"
          variant="primary"
          icon={<Check className="size-4" aria-hidden />}
          busy={save.isPending}
          onClick={done}
          title="บันทึกรูปนี้แล้วออกจากโหมดแต่งภาพ (Esc)"
          data-testid="editor-save"
        >
          เสร็จ
        </Button>
      </div>

      <div className="flex min-h-0 flex-1 gap-3 p-3">
        <EditCanvas
          photoId={details.id}
          still={details.editId ?? details.revisionId}
          settled={settled}
          filmstrip={filmstrip((act) => void leave(act))}
          sourceKind={sourceKind}
          onReady={setReady}
          failMessage={fromRaw ? (pair?.problem ?? 'เปิดไฟล์ RAW คู่ไม่ได้ ตรวจว่าไดรฟ์ต่ออยู่แล้วลองใหม่') : undefined}
          settings={shown}
          frameAspect={frameAspect}
          ratio={ratio}
          mode={mode}
          straightening={straightening}
          leveling={leveling}
          onLevel={level}
          before={before}
          onBefore={lightAtStart && !retouchIsActive(settings.retouch) && !settings.masks?.length && !removals.length && !filterIsActive(settings.filter) ? null : setBefore}
          comparing={comparing}
          onComparing={setComparing}
          fullSize={out}
          faces={faces}
          onCrop={(next) => setSettings((s) => ({ ...s, crop: next }))}
          onHistogram={setHist}
          overlay={tab === 'masks' ? (showArea ?? (activeBrushing && brushOverlay ? activeBrushing.maskId : null)) : null}
          subjectToken={drawn}
          tool={tab === 'masks' ? drawing : null}
          brushSize={brushSize}
          onBrushWheel={tab === 'masks' && (drawing === 'brush' || activeBrushing) ? wheelBrush : null}
          keyed={keyed}
          onDrawBox={addRemoval}
          onBrush={addBrush}
          removalBoxes={tab === 'masks' && !before ? removalBoxes : []}
          sourceSize={{ w: W, h: H }}
          gradientTool={tab === 'masks' ? gradientTool : null}
          gradient={gradientArea}
          onGradient={changeGradient}
          onCreateGradient={createGradient}
          brushing={activeBrushing && !before ? activeBrushing : null}
          brush={brush}
          onStroke={addStroke}
          picking={picking || loupePicking}
          pickFor={picking ? 'wb' : 'loupe'}
          onPick={async (fx, fy) => {
            if (!picking) {
              setLoupePicking(false);
              setLoupePoint({ x: fx, y: fy });
              return;
            }
            setPicking(false);
            const usable = ask(({ adjust: a }) => [relit.current, a.temperature, a.tint]);
            // สีของจุดนั้นก่อนปรับแสงสี (Rust เฉลี่ยรอบจุดบนส่วนที่ตัดแล้ว)
            try {
              const wb = await call('preview_white_balance', { photoId: details.id, source: sourceKind, settings, x: fx, y: fy });
              if (!usable()) return;
              setAdjust(wb, { step: true });
              toast.success('ตั้งสมดุลแสงขาวจากจุดที่เลือกแล้ว');
            } catch (e) {
              toast.error(errorMessage(e));
            }
          }}
        />

        <aside aria-label="เครื่องมือแต่งภาพ" className="flex w-[312px] shrink-0 flex-col overflow-hidden rounded-2xl border border-line bg-surface shadow-card">
          <div className="border-b border-line px-3 pt-2">
            <Tabs<Tab>
              value={tab}
              onChange={(next) => {
                setTrying(null);
                setPicking(false);
                setLoupePicking(false);
                setLeveling(false);
                setBrushing(null);
                showPanel({ ...panel, tab: next });
              }}
              items={[
                { value: 'light', label: 'แสงและสี' },
                { value: 'beauty', label: 'แต่งหน้า' },
                { value: 'filters', label: 'ฟิลเตอร์' },
                { value: 'masks', label: 'เฉพาะส่วน' },
                { value: 'presets', label: 'Preset' },
              ]}
              label="เครื่องมือแต่งภาพ"
              testId="editor-tab"
              fill
            />
          </div>
          <KeySliderContext.Provider value={keys.context}>
            <div ref={tools} onScroll={(e) => (toolScroll[tab] = e.currentTarget.scrollTop)} className="scroll-thin min-h-0 flex-1 space-y-5 overflow-y-auto p-4" data-testid="editor-tools">
              {pair && <RawPairNotice pair={pair} fromRaw={fromRaw} />}
              <SubjectProgress subject={subject} />
              {needsPoints(settings.retouch) && <FacePointsNotice subject={subject} />}
              {tab === 'light' ? (
                <>
                  <HistogramView data={hist} />
                  <section className="rounded-xl border border-line">
                    <div className="flex items-center gap-1 pr-2">
                      <button
                        type="button"
                        aria-expanded={panel.crop}
                        onClick={() => setCropOpen(!panel.crop)}
                        className="flex min-h-10 min-w-0 flex-1 items-center gap-1.5 rounded-xl px-3 text-left text-sm font-semibold text-ink"
                        data-testid="editor-crop-toggle"
                      >
                        <ChevronDown className={cn('size-4 shrink-0 text-muted transition-transform', !panel.crop && '-rotate-90')} aria-hidden />
                        <span className="shrink-0">ตัดและหมุน</span>
                        {!panel.crop && framed && (
                          <span className="ml-auto truncate text-[12.5px] font-normal text-muted tabular-nums" title={framed} data-testid="editor-crop-summary">
                            {framed}
                          </span>
                        )}
                      </button>
                      {!cropAtStart && (
                        <button type="button" onClick={resetCrop} className="shrink-0 rounded-md px-1.5 py-1 text-[12.5px] font-semibold text-action hover:bg-sunken" data-testid="editor-crop-reset">
                          รีเซ็ต
                        </button>
                      )}
                    </div>
                    {panel.crop && (
                      <div className="space-y-5 border-t border-line p-3">
                        <section aria-labelledby="editor-ai-compose" className="rounded-xl border border-brand-line bg-brand-soft/60 p-3">
                          <h3 id="editor-ai-compose" className="mb-2 flex items-center gap-1.5 text-sm font-semibold text-ink">
                            <Sparkles className="size-4 text-action" aria-hidden /> AI ช่วยจัดภาพ
                          </h3>
                          <div className="grid grid-cols-2 gap-1.5">
                            <Button
                              size="sm"
                              disabled={!ready}
                              busy={composition.isPending && composition.variables.what === 'tilt'}
                              onClick={() => compose('tilt')}
                              title="หาขอบฟ้า เสา หรือขอบอาคารในภาพ แล้วหมุนให้ตรง"
                              data-testid="editor-auto-straighten"
                            >
                              ปรับเอียงอัตโนมัติ
                            </Button>
                            <Button
                              size="sm"
                              disabled={!ready}
                              busy={composition.isPending && composition.variables.what === 'crop'}
                              onClick={() => compose('crop')}
                              title="เสนอกรอบตัดหลายสัดส่วนจากคนและจุดเด่นในภาพ"
                              data-testid="editor-suggest-crop"
                            >
                              เสนอการครอป
                            </Button>
                          </div>
                          <Button
                            size="sm"
                            variant={leveling ? 'primary' : 'ghost'}
                            className="mt-1.5 w-full"
                            icon={<Ruler className="size-4" aria-hidden />}
                            disabled={!ready}
                            aria-pressed={leveling}
                            onClick={() => setLeveling((v) => !v)}
                            title="ลากตามเส้นที่ควรตรง เช่น ขอบฟ้าหรือเสา แล้วภาพหมุนตาม"
                            data-testid="editor-level-line"
                          >
                            {leveling ? 'ลากบนภาพ… (Esc ยกเลิก)' : 'ลากเส้นให้ตรงเอง'}
                          </Button>
                          {suggestions && suggestions.length > 0 && (
                            <div className="mt-2.5 flex flex-wrap gap-1.5" role="group" aria-label="กรอบตัดที่ AI เสนอ">
                              {[
                                { id: 'none', label: 'ไม่ตัด', on: settings.crop === null, pick: () => setSettings((s) => ({ ...s, crop: null }), { frame: { aspect: 'free', suggested: false } }) },
                                ...suggestions.map((c, i) => ({
                                  id: String(i),
                                  label: c.ratio === 'original' ? 'สัดส่วนเดิม' : c.ratio === 'locked' ? (ASPECTS.find((a) => a.value === aspect)?.label ?? 'สัดส่วนที่เลือก') : c.ratio,
                                  on: settings.crop !== null && sameRect(settings.crop, c.crop),
                                  pick: () => applySuggestion(c),
                                })),
                              ].map(({ id, label, on, pick }) => (
                                <button
                                  key={id}
                                  type="button"
                                  aria-pressed={on}
                                  onClick={pick}
                                  data-testid={`editor-crop-suggestion-${id}`}
                                  className={cn(
                                    'rounded-lg border px-2.5 py-1.5 text-[12.5px] font-semibold transition-colors',
                                    on ? 'border-action bg-action text-on-action' : 'border-line-strong bg-surface text-ink hover:bg-sunken',
                                  )}
                                >
                                  {label}
                                </button>
                              ))}
                            </div>
                          )}
                        </section>

                        <section>
                          <h3 className="mb-2 text-sm font-semibold text-ink">สัดส่วน</h3>
                          <div className="grid grid-cols-4 gap-1.5" role="radiogroup" aria-label="สัดส่วนกรอบตัด">
                            {ASPECTS.map((a) => (
                              <button
                                key={a.value}
                                type="button"
                                role="radio"
                                aria-checked={aspect === a.value}
                                onClick={() => chooseAspect(a.value)}
                                className={cn(
                                  'h-8 rounded-lg border text-[13px] font-semibold transition-colors',
                                  aspect === a.value ? 'border-action bg-action text-on-action' : 'border-line-strong bg-surface text-ink hover:bg-sunken',
                                )}
                                data-testid={`editor-aspect-${a.value}`}
                              >
                                {a.label}
                              </button>
                            ))}
                          </div>
                          {aspect !== 'free' && aspect !== 'original' && aspect !== '1:1' && (
                            <div className="mt-2 grid grid-cols-2 gap-1.5" role="radiogroup" aria-label="แนวของกรอบตัด">
                              {[false, true].map((upright) => (
                                <button
                                  key={String(upright)}
                                  type="button"
                                  role="radio"
                                  aria-checked={portrait === upright}
                                  onClick={() => {
                                    chooseAspect(aspect, upright);
                                  }}
                                  className={cn(
                                    'h-8 rounded-lg border text-[13px] font-semibold',
                                    portrait === upright ? 'border-brand-line bg-brand-soft text-action' : 'border-line-strong text-ink hover:bg-sunken',
                                  )}
                                >
                                  {upright ? 'แนวตั้ง' : 'แนวนอน'}
                                </button>
                              ))}
                            </div>
                          )}
                        </section>

                        <div className="grid grid-cols-2 gap-1.5">
                          <Button size="sm" icon={<RotateCcw className="size-4" aria-hidden />} onClick={() => rotate(-1)} data-testid="editor-rotate-left">
                            หมุนซ้าย
                          </Button>
                          <Button size="sm" icon={<RotateCw className="size-4" aria-hidden />} onClick={() => rotate(1)} data-testid="editor-rotate-right">
                            หมุนขวา
                          </Button>
                        </div>

                        {/* เส้นตารางบนภาพขึ้นระหว่างลากแถบ */}
                        <div
                          onPointerDown={(e) => setStraightening((e.target as Element).tagName === 'INPUT')}
                          onPointerUp={() => setStraightening(false)}
                          onBlur={() => setStraightening(false)}
                        >
                          <SliderRow
                            id="editor-straighten"
                            label="ปรับเอียง"
                            value={settings.straighten}
                            min={-MAX_STRAIGHTEN}
                            max={MAX_STRAIGHTEN}
                            step={0.1}
                            ends={['เอียงซ้าย', 'เอียงขวา']}
                            format={degrees}
                            onChange={(straighten) => setSettings((s) => ({ ...s, straighten }))}
                          />
                        </div>

                        {cutCount > 0 && (
                          <InlineNotice tone="warn" icon={<TriangleAlert aria-hidden />}>
                            ใบหน้า {formatCount(cutCount)} ใบอยู่นอกกรอบที่ตัด
                          </InlineNotice>
                        )}
                      </div>
                    )}
                  </section>
                  <div className="flex gap-1.5">
                    <Button size="sm" icon={<Wand2 className="size-4" aria-hidden />} onClick={() => void auto()} disabled={!ready} className="flex-1" title="ปรับค่าแสง เงา จุดขาว และจุดดำ ให้พอดีกับใบหน้าและแสงของรูปนี้ · แถบอื่นไม่เปลี่ยน" data-testid="editor-auto">
                      ปรับอัตโนมัติ
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={lightAtStart}
                      onClick={() => {
                        relit.current += 1;
                        setAdjust(hasStart ? unedited.adjust : NEUTRAL);
                      }}
                      title="คืนแสงและสีทุกแถบเป็นค่าตั้งต้น"
                      data-testid="editor-reset-light"
                    >
                      รีเซ็ต
                    </Button>
                  </div>
                  <SliderGroup
                    title="สมดุลแสงขาว"
                    icon={<Thermometer className="size-4 text-muted" aria-hidden />}
                    specs={WHITE_BALANCE}
                    adjust={settings.adjust}
                    onChange={setAdjust}
                    action={
                      <Button
                        size="sm"
                        variant={picking ? 'primary' : 'ghost'}
                        icon={<Pipette className="size-4" aria-hidden />}
                        disabled={!ready}
                        onClick={() => {
                          setCropOpen(false);
                          setLoupePicking(false);
                          setPicking(!picking);
                        }}
                        aria-pressed={picking}
                        title="คลิกจุดที่ควรเป็นสีขาวหรือเทา แล้วแอปแก้สีที่เพี้ยนให้"
                        data-testid="editor-wb-picker"
                      >
                        {picking ? 'คลิกจุดสีเทาบนภาพ' : 'หลอดดูดสี'}
                      </Button>
                    }
                  />
                  <SliderGroup title="แสง" icon={<Sun className="size-4 text-muted" aria-hidden />} specs={LIGHT} adjust={settings.adjust} onChange={setAdjust} />
                  <SliderGroup title="รายละเอียด" icon={<Sparkle className="size-4 text-muted" aria-hidden />} specs={PRESENCE} adjust={settings.adjust} onChange={setAdjust} />
                  <SliderGroup title="สี" icon={<Palette className="size-4 text-muted" aria-hidden />} specs={COLOR} adjust={settings.adjust} onChange={setAdjust} />
                  <LevelsPanel adjust={settings.adjust} onChange={setAdjust} />
                  <ToneCurvePanel adjust={settings.adjust} onChange={setAdjust} />
                  <HslPanel adjust={settings.adjust} onChange={setAdjust} />
                  <ColorGradingPanel adjust={settings.adjust} onChange={setAdjust} />
                  <VignettePanel adjust={settings.adjust} onChange={setAdjust} />
                  <Loupe
                    photoId={details.id}
                    sourceKind={sourceKind}
                    settings={shown}
                    before={before}
                    ready={ready}
                    point={loupePoint}
                    onPoint={setLoupePoint}
                    picking={loupePicking}
                    onPicking={(on) => {
                      if (on) setCropOpen(false);
                      setPicking(false);
                      setLoupePicking(on);
                    }}
                    token={drawn}
                  />
                  <SharpenPanel adjust={settings.adjust} onChange={setAdjust} />
                  <DenoisePanel adjust={settings.adjust} onChange={setAdjust} />
                </>
              ) : tab === 'beauty' ? (
                <BeautyPanel
                  retouch={settings.retouch ?? null}
                  faces={details.faces}
                  points={points}
                  onChange={(retouch, step) => setSettings((s) => ({ ...s, retouch }), { step })}
                  onPreview={(retouch) => setTrying(retouch === undefined ? null : { retouch })}
                  subject={subject}
                />
              ) : tab === 'filters' ? (
                <FilterPanel
                  photoId={details.id}
                  source={sourceKind}
                  settings={settings}
                  settled={settled}
                  size={out}
                  token={drawn}
                  focus={facesFocus(faces.map((f) => f.box), settings.crop, out.w / out.h)}
                  onChange={(filter, step) => setSettings((s) => ({ ...s, filter }), { step })}
                  onPreview={(filter) => setTrying(filter === undefined ? null : { filter })}
                />
              ) : tab === 'masks' ? (
                <div className="space-y-2.5">
                  <RemovePanel
                    removals={removals}
                    onChange={(next) => setSettings((s) => ({ ...s, removals: next }))}
                    faces={details.faces}
                    subject={subject}
                    state={removing}
                    tool={drawing}
                    onTool={chooseRemoveTool}
                    brushSize={brushSize}
                    onBrushSize={setBrushSize}
                    onHover={setHoverRemoval}
                  />
                  <MaskPanel
                    masks={settings.masks ?? []}
                    faces={details.faces}
                    selected={activeMask}
                    onSelect={selectMask}
                    onChange={changeMasks}
                    onShowArea={setShowArea}
                    gradientTool={gradientTool}
                    onGradientTool={chooseGradientTool}
                    brushing={activeBrushing}
                    onBrushing={chooseBrushing}
                    brush={brush}
                    onBrush={(patch) => setBrush({ ...brush, ...patch })}
                    brushOverlay={brushOverlay}
                    onBrushOverlay={setBrushOverlay}
                    onUndoStroke={undoStroke}
                    subject={subject}
                  />
                </div>
              ) : (
                <>
                  <EditPresets
                    adjust={settings.adjust}
                    masks={settings.masks ?? []}
                    onApply={(preset) => {
                      relit.current += 1;
                      const { adjust, masks, use } = applyPreset({ adjust: settings.adjust, masks: settings.masks ?? [] }, preset, history.frame.preset);
                      setSettings((s) => ({ ...s, adjust, masks }), { frame: { preset: use } });
                    }}
                    onRemove={(preset) => {
                      relit.current += 1;
                      const { adjust, masks } = removePreset({ adjust: settings.adjust, masks: settings.masks ?? [] }, preset, history.frame.preset, unedited.adjust);
                      setSettings((s) => ({ ...s, adjust, masks }));
                    }}
                    onPreview={(adjust) => setTrying(adjust && { adjust })}
                  />
                </>
              )}

              <p className="text-[12.5px] text-muted tabular-nums" data-testid="editor-output-size">
                {formatCount(out.w)} × {formatCount(out.h)} พิกเซล
              </p>
            </div>
          </KeySliderContext.Provider>
        </aside>
      </div>
    </div>
  );
}

interface EditCanvasProps {
  photoId: string;
  /** รุ่นของภาพที่เตรียมไว้แล้วของรูปนี้ แสดงระหว่างรอตัวอย่างสด */
  still: string;
  /** false = เพิ่งมาถึงรูปนี้ ยังไม่ขอตัวอย่างสด */
  settled: boolean;
  filmstrip: ReactNode;
  sourceKind: PreviewSource;
  /** ภาพแรกขึ้นแล้ว / ยังไม่ขึ้น */
  onReady: (ready: boolean) => void;
  /** ข้อความเมื่อเปิดภาพต้นทางไม่ได้ (ค่าเริ่มต้น: ไฟล์ต้นฉบับ) */
  failMessage?: string;
  settings: EditSettings;
  frameAspect: number;
  ratio: number | null;
  mode: Mode;
  straightening: boolean;
  /** ลากเส้นให้ตรง: ลากตามเส้นที่ควรเป็นแนวนอน/แนวตั้งแล้วปล่อย → องศาที่ต้องปรับเพิ่ม */
  leveling: boolean;
  onLevel: (delta: number) => void;
  before: boolean;
  /** กดค้างดูก่อนปรับ (ปุ่มใต้ภาพ หรือ \ ค้าง) · null = ยังไม่ได้ปรับอะไร */
  onBefore: ((holding: boolean) => void) | null;
  /** เปิดเส้นเทียบก่อน–หลังไว้ (ไม่มีเส้นเมื่อยังไม่ได้ปรับอะไร ตอนตัดและหมุน และตอนใช้เครื่องมือบนภาพ) */
  comparing: boolean;
  onComparing: (on: boolean) => void;
  /** ขนาดเต็มของภาพที่จะบันทึก (พิกเซล) */
  fullSize: { w: number; h: number };
  faces: { face: PhotoDetails['faces'][number]; box: UnitRect; cut: boolean }[];
  onCrop: (crop: UnitRect) => void;
  /** ฮิสโตแกรมของภาพที่แสดงหลังวาดแต่ละครั้ง */
  onHistogram: (h: Histogram | null) => void;
  /** โหมดหลอดดูดสี: คลิกบนภาพแล้วส่งตำแหน่ง (สัดส่วนของภาพที่แสดง) */
  picking: boolean;
  /** คลิกเพื่ออะไร: หลอดดูดสี หรือเลือกจุดของช่องขยาย 100% */
  pickFor: 'wb' | 'loupe';
  onPick: (fx: number, fy: number) => void;
  /** แสดงบริเวณของ Mask นี้เป็นสีแดงทับ */
  overlay: string | null;
  /** เปลี่ยนเมื่อภาพน้ำหนักตัวคน/ภาพที่ลบพร้อม (วาดใหม่ให้เห็นผล) */
  subjectToken: number;
  /** ลบคน/สิ่งของ: ลากกรอบ (กรอบเป็นสัดส่วนของภาพที่แสดง) หรือระบาย (จุดเป็นสัดส่วน · รัศมีเป็นสัดส่วนของความกว้างที่แสดง) */
  tool: RemoveTool | null;
  brushSize: number;
  /** ล้อเมาส์ระหว่างใช้แปรง: ขยาย/ย่อแปรง · null = ไม่ได้ใช้แปรง */
  onBrushWheel: ((factor: number) => void) | null;
  /** แถบที่เพิ่งปรับด้วย + − และค่าที่ได้ */
  keyed: Pick<KeySlider, 'label' | 'text'> | null;
  onDrawBox: (box: UnitRect) => void;
  onBrush: (points: { x: number; y: number }[], radius: number) => void;
  /** กรอบของส่วนที่ลบบนภาพที่แสดง — วาดเมื่อกำลังลบ (busy) หรือชี้ที่รายการ (highlight) */
  removalBoxes: { id: string; n: number; box: UnitRect; busy: boolean; highlight: boolean }[];
  /** ขนาดภาพเดิม (พิกเซล) — แปลงจุดของ Mask ไล่ระดับ/วงกลม */
  sourceSize: { w: number; h: number };
  /** วาด Mask ไล่ระดับ/วงกลมอันใหม่ */
  gradientTool: GradientTool | null;
  /** Mask ไล่ระดับ/วงกลมที่เลือกอยู่ */
  gradient: GradientArea | null;
  onGradient: (area: GradientArea) => void;
  onCreateGradient: (area: GradientArea) => void;
  /** ระบายด้วยแปรงบน Mask (DECISIONS ข้อ 46) */
  brushing: Brushing | null;
  brush: BrushSettings;
  onStroke: (stroke: BrushStroke) => void;
}

/** ตัวอย่างภาพที่แต่ง: กำลังตัดและหมุนแสดงทั้งกรอบพร้อมกรอบตัดที่ลากได้ · นอกนั้นแสดงเฉพาะส่วนที่ตัดพร้อมแสงสี */
function EditCanvas({
  photoId,
  still,
  settled,
  filmstrip,
  sourceKind,
  onReady,
  failMessage,
  settings,
  frameAspect,
  ratio,
  mode,
  straightening,
  leveling,
  onLevel,
  before,
  onBefore,
  comparing,
  onComparing,
  fullSize,
  faces,
  onCrop,
  onHistogram,
  picking,
  pickFor,
  onPick,
  overlay,
  subjectToken,
  tool,
  brushSize,
  onBrushWheel,
  keyed,
  onDrawBox,
  onBrush,
  removalBoxes,
  sourceSize,
  gradientTool,
  gradient,
  onGradient,
  onCreateGradient,
  brushing,
  brush,
  onStroke,
}: EditCanvasProps) {
  const drawing = tool !== null;
  // เส้นที่กำลังระบาย (พิกเซลในกรอบภาพ) และตัวชี้บนพื้นที่แต่งภาพ — วงแปรงยึดกับตัวชี้ ขยายภาพแล้ววงต้องอยู่ที่เดิม
  const [stroke, setStroke] = useState<{ x: number; y: number }[] | null>(null);
  const [hover, setHover] = useState<{ x: number; y: number } | null>(null);
  const area = useRef<HTMLDivElement>(null);
  // กรอบที่กำลังลาก (พิกเซลในกรอบภาพ) — ลบคน/สิ่งของ
  const [draft, setDraft] = useState<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  // เส้นที่กำลังลาก (พิกเซลในกรอบภาพ)
  const [line, setLine] = useState<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const drag = useRef<{ handle: Handle; x: number; y: number; start: UnitRect } | null>(null);
  const crop = settings.crop ?? FULL;
  const view = mode === 'crop' ? FULL : crop;

  useLayoutEffect(() => {
    const el = area.current;
    if (!el) return;
    const measure = () => setSize({ w: el.clientWidth, h: el.clientHeight });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const viewAspect = (frameAspect * view.w) / view.h;
  const dpr = usePixelRatio();
  const container = { w: Math.max(0, size.w - PAD.x * 2), h: Math.max(0, size.h - PAD.y * 2) };
  const toolActive = picking || drawing || gradientTool !== null || brushing !== null;
  const zoom = useEditorZoom({ area, container, pad: PAD, aspect: viewAspect, pixels: fullSize, dpr, enabled: mode !== 'crop', toolActive, onBrushWheel });
  const boxW = zoom.rect.w;
  const boxH = zoom.rect.h;
  // ตรงขอบพิกเซลของจอ: ที่ 100% ภาพจึงคม ไม่ถูกเกลี่ยครึ่งพิกเซล
  const boxX = Math.round(zoom.rect.x * dpr) / dpr;
  const boxY = Math.round(zoom.rect.y * dpr) / dpr;

  // พิกเซลของภาพตัวอย่างต่อ 1 px ของกล่อง: ตามจอ แต่ไม่เกินที่ภาพต้นทางมี (ขยายมากกว่านั้นไม่ได้รายละเอียดเพิ่ม ช้าเปล่า ๆ) · พอดีหน้าต่าง = ตามจอเสมอ
  const sourceW = fullSize.w * Math.min(1, SOURCE_EDGE / Math.max(sourceSize.w, sourceSize.h));
  const fitW = boxW / zoom.zoom;
  const scale = Math.min(Math.min(dpr, 2), Math.max(sourceW, fitW * Math.min(dpr, 2)) / (boxW || 1));

  // ขอภาพจาก Rust ทุกครั้งที่ค่าเปลี่ยน — ค้างได้ครั้งละหนึ่งคำขอ ค่าล่าสุดแทนค่าที่ยังไม่ได้ส่ง (ลากแถบเร็ว ๆ ภาพไม่ตามหลังเป็นคิว)
  const [state, setState] = useState<'loading' | 'ready' | 'failed'>('loading');
  const [problem, setProblem] = useState<string | null>(null);
  // ภาพที่เห็นยังไม่ใช่ของค่าล่าสุด: คำขอล่าสุดล้มเหลว (ภาพก่อนหน้าค้างอยู่) หรือวาดนานผิดปกติ — บอกผู้ใช้ ไม่ปล่อยให้ดูเหมือนแอปไม่ทำตาม
  const [behind, setBehind] = useState<'failed' | 'slow' | null>(null);
  const busy = useRef(false);
  const pending = useRef<PreviewRequest | null>(null);
  const wanted = useRef({ width: 1, height: 1 });
  const alive = useRef(true);
  useEffect(() => {
    // StrictMode ติดตั้ง/ถอด/ติดตั้งซ้ำ: ตั้งกลับทุกครั้งที่ติดตั้ง
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  const send = useCallback(
    async (req: PreviewRequest) => {
      busy.current = true;
      const slow = window.setTimeout(() => alive.current && setBehind((b) => b ?? 'slow'), 2500);
      try {
        const pixels = new Uint8ClampedArray(await renderPreview(req));
        if (alive.current) setBehind(null);
        const el = canvas.current;
        // รูปทรงเปลี่ยนระหว่างรอ (ตัด/หมุน) = ภาพนี้ไม่ใช่ของกรอบนี้แล้ว · แค่ขยาย/ย่อ ใช้ได้ กล่องยืดให้พอดี
        if (alive.current && el && sameShape(req, wanted.current)) {
          if (el.width !== req.width) el.width = req.width;
          if (el.height !== req.height) el.height = req.height;
          el.getContext('2d')?.putImageData(new ImageData(pixels, req.width, req.height), 0, 0);
          onHistogram(histogram(pixels));
          setState('ready');
          onReady(true);
        }
      } catch (e) {
        // ภาพแรกเปิดไม่ได้ = แจ้ง · หลังจากนั้นคงภาพเดิมไว้ (คำขอถัดไปมักใช้ได้)
        if (alive.current) {
          setProblem(errorMessage(e));
          setState((s) => (s === 'ready' ? s : 'failed'));
          setBehind('failed');
        }
      } finally {
        window.clearTimeout(slow);
        busy.current = false;
        const next = pending.current;
        pending.current = null;
        if (next && alive.current) void send(next);
      }
    },
    [onHistogram, onReady],
  );
  useEffect(() => {
    const el = canvas.current;
    if (!el || boxW === 0 || !settled) return;
    const w = Math.max(1, Math.round(boxW * scale));
    const h = Math.max(1, Math.round(boxH * scale));
    wanted.current = { width: w, height: h };
    // กรอบเปลี่ยนรูปทรง: ล้างภาพเดิมซึ่งจะยืดผิดสัดส่วน · แค่ขยาย/ย่อ: คงภาพเดิมไว้จนภาพใหม่มา ไม่ให้กะพริบ
    if (!sameShape(el, wanted.current)) {
      el.width = w;
      el.height = h;
    }
    const req: PreviewRequest = { photoId, source: sourceKind, settings, width: w, height: h, view, whole: mode !== 'crop', adjust: !before, show: overlay };
    if (busy.current) pending.current = req;
    else void send(req);
    // subjectToken: ภาพน้ำหนักตัวคนเพิ่งพร้อม — คำขอเดิมแต่ภาพที่ได้ต่างจากเดิม
  }, [photoId, sourceKind, settings, view, before, boxW, boxH, scale, mode, overlay, send, subjectToken, settled]);

  // ขยายเกินความละเอียดของภาพตัวอย่าง: วางภาพเต็มขนาดของส่วนที่เห็นทับ · แสดงบริเวณเป็นสีแดงอยู่ใช้ภาพตัวอย่าง (ภาพเต็มขนาดไม่มีสีแดง)
  const coarse = zoom.zoomed && boxW * scale < Math.min(boxW * dpr, fullSize.w) * 0.98;
  const seen = {
    x: Math.max(0, -boxX) / (boxW || 1),
    y: Math.max(0, -boxY) / (boxH || 1),
    right: Math.min(boxW, size.w - boxX) / (boxW || 1),
    bottom: Math.min(boxH, size.h - boxY) / (boxH || 1),
  };
  const sharp = useFullView({
    photoId,
    sourceKind,
    settings,
    before,
    token: subjectToken,
    part: coarse && state === 'ready' && overlay === null ? { x: seen.x, y: seen.y, w: seen.right - seen.x, h: seen.bottom - seen.y } : null,
    full: fullSize,
  });
  const sharpCanvas = useRef<HTMLCanvasElement>(null);
  useLayoutEffect(() => {
    const el = sharpCanvas.current;
    if (!el || !sharp.image) return;
    el.width = sharp.image.width;
    el.height = sharp.image.height;
    el.getContext('2d')?.putImageData(new ImageData(sharp.image.pixels, sharp.image.width, sharp.image.height), 0, 0);
  }, [sharp.image]);

  // เส้นเทียบก่อน–หลัง: ภาพก่อนปรับซ้อนบนภาพที่แต่ง เห็นเฉพาะทางซ้ายของเส้น · ภาพก่อนปรับขึ้นกับการตัด/หมุนเท่านั้น
  const [compareAt, setCompareAt] = useRemembered('editor.compareAt', 0.5, (v) => v >= 0 && v <= 1);
  // ใช้เครื่องมือบนภาพอยู่ (แปรง ลบ วาดไล่ระดับ หลอดดูดสี) ไม่มีเส้น: เส้นจะขวางการลาก และสิ่งที่ระบายทางซ้ายจะมองไม่เห็น
  const canCompare = onBefore !== null && mode !== 'crop' && !toolActive && overlay === null;
  const split = comparing && canCompare && !before && state === 'ready' && boxW > 0;
  const plain = useMemo<EditSettings>(
    () => ({ ...IDENTITY, rotate: settings.rotate, straighten: settings.straighten, crop: settings.crop, fromRaw: settings.fromRaw }),
    [settings.rotate, settings.straighten, settings.crop, settings.fromRaw],
  );
  const beforeW = Math.max(1, Math.round(boxW * scale));
  const beforeH = Math.max(1, Math.round(boxH * scale));
  const plainRequest = useMemo<PreviewRequest | null>(
    () => (split ? { photoId, source: sourceKind, settings: plain, width: beforeW, height: beforeH, view: plain.crop ?? FULL, whole: true, adjust: false, show: null } : null),
    [split, photoId, sourceKind, plain, beforeW, beforeH],
  );
  const plainDrawn = usePreviewImages(plainRequest);
  // ภาพของการตัด/หมุนเดิมไม่ใช้ · แค่ขยาย/ย่อใช้ไปก่อนได้ (กล่องยืดให้พอดี)
  const plainImage = split && plainDrawn && plainDrawn.req.settings === plain && plainDrawn.req.source === sourceKind ? plainDrawn.images[0]! : null;
  const plainSharp = useFullView({
    photoId,
    sourceKind,
    settings: plain,
    before: true,
    token: 0,
    part: split && coarse ? { x: seen.x, y: seen.y, w: seen.right - seen.x, h: seen.bottom - seen.y } : null,
    full: fullSize,
  });
  const plainCanvas = useRef<HTMLCanvasElement>(null);
  const plainSharpCanvas = useRef<HTMLCanvasElement>(null);
  useLayoutEffect(() => paint(plainCanvas.current, plainImage), [plainImage]);
  useLayoutEffect(() => {
    const image = plainImage && plainSharp.image;
    paint(plainSharpCanvas.current, image ? new ImageData(image.pixels, image.width, image.height) : null);
  }, [plainImage, plainSharp.image]);
  const box = { x: boxX, y: boxY, w: boxW, h: boxH };
  const visible = seenPart(box, size);

  const keys = useRef({ zoom, onBefore, compare: () => {} });
  keys.current = { zoom, onBefore, compare: () => canCompare && onComparing(!comparing) };
  useEffect(() => {
    const release = () => keys.current.onBefore?.(false);
    const onKey = (event: KeyboardEvent) => {
      if (event.altKey || inNestedDialog(event) || isTyping(event)) return;
      const { zoom: z, onBefore: hold } = keys.current;
      // + − เปล่า ๆ เป็นของแถบเลื่อน (ข้อ 86) ขยายภาพใช้ ⌘ · event.code ด้วย: แป้นภาษาไทยส่ง key เป็นตัวอักษรไทย
      const command = event.metaKey || event.ctrlKey;
      const direction = command ? plusMinus(event) : 0;
      if (direction) z.zoomBy(direction > 0 ? ZOOM_STEP : 1 / ZOOM_STEP);
      else if (event.key === '0' || event.code === 'Digit0') z.fit();
      else if (command) return;
      else if (event.code === 'Backslash') hold?.(true);
      else if (isKey(event, 'z') && !event.shiftKey) z.toggleActual();
      else if (isKey(event, 'y') && !event.repeat) keys.current.compare();
      else if (event.key !== ' ' || !z.holdSpace(true)) return;
      event.preventDefault();
    };
    const onKeyUp = (event: KeyboardEvent) => {
      if (event.code === 'Backslash') release();
      if (event.key === ' ') keys.current.zoom.holdSpace(false);
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('keyup', onKeyUp);
    window.addEventListener('blur', release);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('keyup', onKeyUp);
      window.removeEventListener('blur', release);
    };
  }, []);

  const pct = (v: number) => `${v * 100}%`;
  const begin = (handle: Handle) => (event: React.PointerEvent) => {
    event.preventDefault();
    event.stopPropagation();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    drag.current = { handle, x: event.clientX, y: event.clientY, start: crop };
  };
  const move = (event: React.PointerEvent) => {
    const d = drag.current;
    if (!d || boxW === 0) return;
    onCrop(dragCrop(d.start, d.handle, (event.clientX - d.x) / boxW, (event.clientY - d.y) / boxH, ratio, frameAspect));
  };
  const end = () => {
    drag.current = null;
  };

  return (
    <div className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-2xl bg-viewer" data-testid="editor-canvas">
      <div
        ref={area}
        {...zoom.handlers}
        className={cn('relative min-h-0 flex-1 overflow-hidden select-none', zoom.zoomed && !toolActive && (zoom.panning ? 'cursor-grabbing' : 'cursor-grab'))}
        data-testid="editor-stage"
      >
        {state === 'loading' && mode !== 'crop' && boxW > 0 && (
          // ระหว่างรอตัวอย่างสด: ภาพของการแต่งที่บันทึกไว้ (ภาพเดียวกับในตัวดูภาพ) — ไปทีละรูปแล้วไม่เห็นจอดำ
          <div aria-hidden className="absolute" style={{ left: boxX, top: boxY, width: boxW, height: boxH }} data-testid="editor-still">
            <img src={assetUrl('thumb', photoId, still)} alt="" draggable={false} className="absolute inset-0 size-full" onError={(e) => (e.currentTarget.style.visibility = 'hidden')} />
            <img src={assetUrl('photo', photoId, still)} alt="" draggable={false} className="absolute inset-0 size-full" onError={(e) => (e.currentTarget.style.visibility = 'hidden')} />
          </div>
        )}
        {(state === 'failed' || (state === 'loading' && mode === 'crop')) && (
          <div className="absolute inset-0 z-10 flex flex-col items-center justify-center gap-2 px-6 text-center text-white/80">
            {state === 'failed' ? (
              <p className="text-sm" data-testid="editor-preview-failed">
                {failMessage ?? 'เปิดไฟล์ต้นฉบับไม่ได้ ตรวจว่าไดรฟ์ต่ออยู่แล้วลองใหม่'}
                {problem && failMessage === undefined && <span className="mt-1 block text-[12.5px] text-white/60">{problem}</span>}
              </p>
            ) : (
              <Spinner className="size-6" />
            )}
          </div>
        )}
        {state === 'ready' && behind && (
          <div
            className="pointer-events-none absolute bottom-3 left-1/2 z-30 flex max-w-[90%] -translate-x-1/2 items-center gap-2 rounded-full bg-black/75 px-3.5 py-1.5 text-[12.5px] text-white shadow-lg"
            role="status"
            data-testid="editor-preview-behind"
            data-kind={behind}
          >
            {behind === 'slow' ? (
              <>
                <Spinner className="size-3.5" />
                กำลังวาดภาพ…
              </>
            ) : (
              <span className="truncate">วาดภาพล่าสุดไม่ได้ ภาพที่เห็นเป็นของก่อนหน้า{problem ? ` — ${problem}` : ''}</span>
            )}
          </div>
        )}
        {boxW > 0 && (
          <div
            className={cn('absolute', state !== 'ready' && 'invisible')}
            style={{ left: boxX, top: boxY, width: boxW, height: boxH }}
            onPointerMove={move}
            onPointerUp={end}
            onPointerCancel={end}
          >
            <canvas ref={canvas} className="absolute inset-0 size-full" aria-label="ตัวอย่างภาพที่แต่ง" data-testid="editor-preview" />
            {sharp.image && (
              <canvas
                ref={sharpCanvas}
                aria-hidden
                className="pointer-events-none absolute"
                style={{
                  left: pct(sharp.image.x / sharp.image.fullWidth),
                  top: pct(sharp.image.y / sharp.image.fullHeight),
                  width: pct(sharp.image.width / sharp.image.fullWidth),
                  height: pct(sharp.image.height / sharp.image.fullHeight),
                }}
                data-testid="editor-sharp"
              />
            )}
            {plainImage && (
              <div aria-hidden className="pointer-events-none absolute inset-0" style={{ clipPath: `inset(0 ${hiddenRight(box, visible, compareAt) * 100}% 0 0)` }} data-testid="editor-compare-before">
                <canvas ref={plainCanvas} className="absolute inset-0 size-full" />
                {plainSharp.image && (
                  <canvas
                    ref={plainSharpCanvas}
                    className="absolute"
                    style={{
                      left: pct(plainSharp.image.x / plainSharp.image.fullWidth),
                      top: pct(plainSharp.image.y / plainSharp.image.fullHeight),
                      width: pct(plainSharp.image.width / plainSharp.image.fullWidth),
                      height: pct(plainSharp.image.height / plainSharp.image.fullHeight),
                    }}
                  />
                )}
              </div>
            )}
            {picking && mode !== 'crop' && (
              <button
                type="button"
                aria-label={pickFor === 'loupe' ? 'คลิกจุดที่จะดูที่ 100%' : 'คลิกจุดที่ควรเป็นสีขาวหรือสีเทา'}
                className="absolute inset-0 cursor-crosshair"
                onClick={(e) => {
                  const r = e.currentTarget.getBoundingClientRect();
                  onPick((e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height);
                }}
                data-testid={pickFor === 'loupe' ? 'editor-loupe-target' : 'editor-wb-target'}
              />
            )}
            {mode !== 'crop' &&
              removalBoxes
                .filter((r) => r.busy || r.highlight)
                .map((r) => (
                  <div
                    key={r.id}
                    aria-hidden
                    className={cn('pointer-events-none absolute rounded-md border-2 border-dashed', r.highlight ? 'border-danger bg-danger/15' : 'border-white/85')}
                    style={{ left: pct(r.box.x), top: pct(r.box.y), width: pct(r.box.w), height: pct(r.box.h) }}
                    data-testid="remove-box"
                  >
                    <span className="absolute top-1 left-1 flex items-center gap-1 rounded-full bg-black/70 px-1.5 py-0.5 text-[11.5px] font-semibold whitespace-nowrap text-white">
                      {r.busy && <Spinner className="size-3" />}
                      {r.busy ? 'กำลังลบ…' : r.n}
                    </span>
                  </div>
                ))}
            {mode !== 'crop' && !picking && !drawing && (gradientTool || gradient) && (
              <GradientOverlay
                mapper={mapper(sourceSize.w, sourceSize.h, settings, view, boxW, boxH)}
                boxW={boxW}
                boxH={boxH}
                seen={size}
                area={gradient}
                onChange={onGradient}
                tool={gradientTool}
                onCreate={onCreateGradient}
              />
            )}
            {brushing && mode !== 'crop' && !picking && !drawing && (
              <BrushOverlay mapper={mapper(sourceSize.w, sourceSize.h, settings, view, boxW, boxH)} origin={{ x: boxX, y: boxY }} hidden={zoom.space} brush={brush} erase={brushing.erase} onStroke={onStroke} />
            )}
            {tool === 'brush' && mode !== 'crop' && (
              <div
                className="absolute inset-0 z-20 cursor-none touch-none"
                data-testid="remove-brush-surface"
                onPointerDown={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
                  const r = e.currentTarget.getBoundingClientRect();
                  setStroke([{ x: e.clientX - r.left, y: e.clientY - r.top }]);
                }}
                onPointerMove={(e) => {
                  const r = e.currentTarget.getBoundingClientRect();
                  const p = { x: e.clientX - r.left, y: e.clientY - r.top };
                  setHover({ x: p.x + boxX, y: p.y + boxY });
                  const last = stroke?.[stroke.length - 1];
                  // เก็บจุดเมื่อขยับเกินราวหนึ่งในหกของแปรง (เส้นเรียบ จุดไม่มากเกิน)
                  if (stroke && last && Math.hypot(p.x - last.x, p.y - last.y) >= Math.max(1.5, brushSize / 6)) setStroke([...stroke, p]);
                }}
                onPointerLeave={() => setHover(null)}
                onPointerUp={(e) => {
                  const r = e.currentTarget.getBoundingClientRect();
                  if (stroke?.length) onBrush(stroke.map((p) => ({ x: p.x / r.width, y: p.y / r.height })), brushSize / 2 / r.width);
                  setStroke(null);
                }}
                onPointerCancel={() => setStroke(null)}
              >
                <svg aria-hidden className="pointer-events-none absolute inset-0 size-full overflow-visible">
                  {stroke && (
                    <polyline
                      points={(stroke.length === 1 ? [stroke[0], stroke[0]] : stroke).map((p) => `${p?.x},${p?.y}`).join(' ')}
                      fill="none"
                      stroke="rgb(239 68 68 / 0.5)"
                      strokeWidth={brushSize}
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    />
                  )}
                  {hover && !zoom.space && (
                    <g transform={`translate(${hover.x - boxX} ${hover.y - boxY})`} fill="none" data-testid="remove-brush-cursor">
                      <circle r={brushSize / 2} stroke="white" strokeWidth={1.5} strokeOpacity={0.9} />
                      <circle r={brushSize / 2 + 1.5} stroke="black" strokeWidth={1} strokeOpacity={0.5} />
                    </g>
                  )}
                </svg>
              </div>
            )}
            {tool === 'box' && mode !== 'crop' && (
              <div
                className="absolute inset-0 z-20 cursor-crosshair touch-none"
                data-testid="remove-surface"
                onPointerDown={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
                  const r = e.currentTarget.getBoundingClientRect();
                  const [x, y] = [e.clientX - r.left, e.clientY - r.top];
                  setDraft({ x0: x, y0: y, x1: x, y1: y });
                }}
                onPointerMove={(e) => {
                  if (!draft) return;
                  const r = e.currentTarget.getBoundingClientRect();
                  setDraft({ ...draft, x1: Math.min(Math.max(e.clientX - r.left, 0), r.width), y1: Math.min(Math.max(e.clientY - r.top, 0), r.height) });
                }}
                onPointerUp={(e) => {
                  const r = e.currentTarget.getBoundingClientRect();
                  if (draft && Math.abs(draft.x1 - draft.x0) >= MIN_DRAG_PX && Math.abs(draft.y1 - draft.y0) >= MIN_DRAG_PX) {
                    const [x0, x1] = [Math.min(draft.x0, draft.x1), Math.max(draft.x0, draft.x1)];
                    const [y0, y1] = [Math.min(draft.y0, draft.y1), Math.max(draft.y0, draft.y1)];
                    onDrawBox({ x: x0 / r.width, y: y0 / r.height, w: (x1 - x0) / r.width, h: (y1 - y0) / r.height });
                  }
                  setDraft(null);
                }}
                onPointerCancel={() => setDraft(null)}
              >
                {draft && (
                  <div
                    aria-hidden
                    className="pointer-events-none absolute rounded-sm border-2 border-dashed border-white bg-white/10 shadow-[0_0_0_1px_rgba(0,0,0,0.55)]"
                    style={{
                      left: Math.min(draft.x0, draft.x1),
                      top: Math.min(draft.y0, draft.y1),
                      width: Math.abs(draft.x1 - draft.x0),
                      height: Math.abs(draft.y1 - draft.y0),
                    }}
                  />
                )}
              </div>
            )}
            {mode === 'crop' && (
              <>
                {straightening && (
                  <div
                    aria-hidden
                    className="pointer-events-none absolute inset-0"
                    style={{
                      backgroundImage: 'linear-gradient(rgba(255,255,255,0.28) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.28) 1px, transparent 1px)',
                      backgroundSize: `${boxW / 12}px ${boxH / 8}px`,
                    }}
                  />
                )}
                <div aria-hidden className="pointer-events-none absolute inset-0 overflow-hidden">
                  {faces.map(({ face, box, cut }) => (
                    <div
                      key={face.id}
                      className={cn('absolute rounded-md border-2', cut ? 'border-danger' : 'border-dashed border-white/80')}
                      style={{ left: pct(box.x), top: pct(box.y), width: pct(box.w), height: pct(box.h) }}
                    />
                  ))}
                </div>
                <div
                  role="group"
                  aria-label="กรอบตัด ลากเพื่อย้าย ลากมุมหรือขอบเพื่อปรับขนาด"
                  className="absolute cursor-move border-[1.5px] border-white shadow-[0_0_0_9999px_rgba(0,0,0,0.58)]"
                  style={{ left: pct(crop.x), top: pct(crop.y), width: pct(crop.w), height: pct(crop.h) }}
                  onPointerDown={begin('move')}
                  data-testid="editor-crop"
                >
                  <div aria-hidden className="pointer-events-none absolute inset-0">
                    {[1, 2].map((i) => (
                      <div key={`v${i}`} className="absolute top-0 bottom-0 w-px bg-white/45" style={{ left: `${(i * 100) / 3}%` }} />
                    ))}
                    {[1, 2].map((i) => (
                      <div key={`h${i}`} className="absolute right-0 left-0 h-px bg-white/45" style={{ top: `${(i * 100) / 3}%` }} />
                    ))}
                  </div>
                  {HANDLES.map((h) => (
                    <span
                      key={h}
                      onPointerDown={begin(h)}
                      data-testid={`editor-handle-${h}`}
                      className={cn(
                        'absolute z-10 size-4 -translate-x-1/2 -translate-y-1/2 rounded-sm border-2 border-white bg-black/40',
                        h.length === 2 ? (h === 'nw' || h === 'se' ? 'cursor-nwse-resize' : 'cursor-nesw-resize') : h === 'n' || h === 's' ? 'cursor-ns-resize' : 'cursor-ew-resize',
                      )}
                      style={{ left: h.includes('w') ? '0%' : h.includes('e') ? '100%' : '50%', top: h.includes('n') ? '0%' : h.includes('s') ? '100%' : '50%' }}
                    />
                  ))}
                </div>
                {leveling && (
                  <div
                    className="absolute inset-0 z-20 cursor-crosshair touch-none"
                    data-testid="editor-level-surface"
                    onPointerDown={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
                      const r = e.currentTarget.getBoundingClientRect();
                      const [x, y] = [e.clientX - r.left, e.clientY - r.top];
                      setLine({ x0: x, y0: y, x1: x, y1: y });
                    }}
                    onPointerMove={(e) => {
                      if (!line) return;
                      const r = e.currentTarget.getBoundingClientRect();
                      setLine({ ...line, x1: e.clientX - r.left, y1: e.clientY - r.top });
                    }}
                    onPointerUp={() => {
                      if (line && Math.hypot(line.x1 - line.x0, line.y1 - line.y0) >= 24) onLevel(levelDelta(line.x1 - line.x0, line.y1 - line.y0));
                      setLine(null);
                    }}
                    onPointerCancel={() => setLine(null)}
                  >
                    {line && (
                      <svg aria-hidden className="pointer-events-none absolute inset-0 size-full">
                        <line x1={line.x0} y1={line.y0} x2={line.x1} y2={line.y1} stroke="black" strokeOpacity={0.55} strokeWidth={4} />
                        <line x1={line.x0} y1={line.y0} x2={line.x1} y2={line.y1} stroke="white" strokeWidth={2} strokeDasharray="7 5" />
                      </svg>
                    )}
                  </div>
                )}
              </>
            )}
          </div>
        )}
        {plainImage && <CompareSlider seen={visible} at={compareAt} onMove={setCompareAt} />}
        {mode === 'crop' && leveling && state === 'ready' && (
          <p className="pointer-events-none absolute top-3 left-1/2 z-30 -translate-x-1/2 rounded-full bg-black/75 px-3 py-1 text-[13px] font-semibold text-white">
            ลากตามเส้นที่ควรตรง (ขอบฟ้า ขอบอาคาร เสา) แล้วปล่อย · Esc ยกเลิก
          </p>
        )}
        {mode === 'crop' && faces.length > 0 && state === 'ready' && (
          <p className="pointer-events-none absolute bottom-3 left-3 flex items-center gap-1.5 rounded-md bg-black/65 px-2 py-1 text-[12.5px] text-white">
            <ScanFace className="size-3.5" aria-hidden /> กรอบประ = ใบหน้าในรูป · กรอบแดง = จะอยู่นอกกรอบตัด
          </p>
        )}
        {before && (
          <p className="pointer-events-none absolute top-3 left-1/2 -translate-x-1/2 rounded-full bg-black/70 px-3 py-1 text-[13px] font-semibold text-white">ภาพก่อนปรับ</p>
        )}
        {picking && mode !== 'crop' && (
          <p className="pointer-events-none absolute top-3 left-1/2 -translate-x-1/2 rounded-full bg-black/75 px-3 py-1 text-[13px] font-semibold text-white">
            {pickFor === 'loupe' ? 'คลิกจุดที่จะดูที่ 100%' : 'คลิกจุดที่ควรเป็นสีขาวหรือสีเทา'} · Esc เพื่อยกเลิก
          </p>
        )}
        {drawing && mode !== 'crop' && state === 'ready' && (
          <p className="pointer-events-none absolute top-3 left-1/2 z-30 -translate-x-1/2 rounded-full bg-black/75 px-3 py-1 text-[13px] font-semibold text-white">
            {tool === 'brush' ? 'ระบายทับสิ่งที่จะลบ · Esc เลิก' : 'ลากกรอบรอบสิ่งที่จะลบ · Esc เลิก'}
          </p>
        )}
        {keyed && (
          <p
            className="pointer-events-none absolute bottom-12 left-1/2 z-50 flex -translate-x-1/2 items-center gap-2.5 rounded-full bg-black/80 px-4 py-1.5 text-sm whitespace-nowrap text-white shadow-lg"
            role="status"
            data-testid="editor-keyed"
          >
            {keyed.label} <span className="font-semibold tabular-nums">{keyed.text}</span>
          </p>
        )}
        {/* กด Space ค้าง: ชั้นนี้รับการลากแทนเครื่องมือ (เหตุการณ์ขึ้นไปที่พื้นที่ภาพ) */}
        {zoom.space && <div aria-hidden className={cn('absolute inset-0 z-40', zoom.panning ? 'cursor-grabbing' : 'cursor-grab')} data-testid="editor-pan" />}
      </div>
      <CanvasBar zoom={mode === 'crop' ? null : zoom} ready={state === 'ready'} before={before} onBefore={onBefore} comparing={comparing && canCompare} onComparing={canCompare ? onComparing : null} drawing={sharp.drawing} problem={sharp.problem} />
      {filmstrip}
    </div>
  );
}

interface CanvasBarProps {
  /** null = กำลังตัดและหมุน แสดงทั้งภาพเสมอ */
  zoom: ReturnType<typeof useEditorZoom> | null;
  ready: boolean;
  before: boolean;
  onBefore: ((holding: boolean) => void) | null;
  comparing: boolean;
  /** null = เทียบไม่ได้ตอนนี้ (ยังไม่ได้ปรับอะไร กำลังตัดและหมุน หรือใช้เครื่องมือบนภาพ) */
  onComparing: ((on: boolean) => void) | null;
  drawing: boolean;
  problem: string | null;
}

/** แถบใต้ภาพ: เทียบก่อนปรับ และขยายภาพ — อยู่ที่เดิมทุกแท็บ ไม่ต้องเลื่อนแผงเครื่องมือหา (DECISIONS ข้อ 76) */
function CanvasBar({ zoom, ready, before, onBefore, comparing, onComparing, drawing, problem }: CanvasBarProps) {
  const hold = (holding: boolean) => () => onBefore?.(holding);
  return (
    <div className="flex h-[51px] shrink-0 items-center gap-3 border-t border-white/10 px-3" data-testid="editor-canvas-bar">
      <BarButton
        onPointerDown={hold(true)}
        onPointerUp={hold(false)}
        onPointerLeave={hold(false)}
        onPointerCancel={hold(false)}
        onKeyDown={(e) => e.key === ' ' && onBefore?.(true)}
        onKeyUp={hold(false)}
        onBlur={hold(false)}
        disabled={!ready || !onBefore}
        tip={onBefore ? 'เทียบกับภาพก่อนปรับแสง สี และรีทัช (หรือกด \\ ค้าง)' : 'ยังไม่ได้ปรับแสง สี หรือรีทัช'}
        className={cn('gap-1.5 rounded-lg border border-white/20 px-3', before && 'bg-white/20')}
        data-testid="editor-before"
      >
        <Eye className="size-4" aria-hidden /> กดค้างดูก่อนปรับ
      </BarButton>
      <BarButton
        aria-pressed={comparing}
        onClick={() => onComparing?.(!comparing)}
        disabled={!ready || !onComparing}
        tip={onComparing ? 'ลากเส้นบนภาพเทียบก่อนกับหลังแต่ง (Y)' : !zoom ? 'เทียบได้เมื่อปิด “ตัดและหมุน”' : onBefore ? 'เทียบได้เมื่อเลิกใช้เครื่องมือบนภาพ' : 'ยังไม่ได้ปรับแสง สี หรือรีทัช'}
        className={cn('gap-1.5 rounded-lg border border-white/20 px-3', comparing && 'bg-white/20')}
        data-testid="editor-compare"
      >
        <ChevronsLeftRight className="size-4" aria-hidden /> เทียบก่อน–หลัง
      </BarButton>
      <div className="min-w-0 flex-1 text-right text-[12.5px] text-white/70" role="status">
        {problem ? (
          <span className="block truncate" title={problem} data-testid="editor-sharp-failed">
            ภาพยังไม่คม เปิดไฟล์เต็มขนาดไม่ได้
          </span>
        ) : drawing ? (
          <span className="inline-flex items-center gap-1.5" data-testid="editor-sharp-drawing">
            <Spinner className="size-3.5" /> กำลังทำให้คม…
          </span>
        ) : null}
      </div>
      {zoom && (
        <div className="flex shrink-0 items-center overflow-hidden rounded-lg border border-white/20" role="group" aria-label="ขยายภาพ">
          <BarButton aria-label="ย่อ" tip={`ย่อ (${MOD_KEY} − หรือ ${MOD_KEY} + ล้อเมาส์)`} className="w-9" disabled={!ready || !zoom.zoomed} onClick={() => zoom.zoomBy(1 / ZOOM_STEP)} data-testid="editor-zoom-out">
            <Minus className="size-4" aria-hidden />
          </BarButton>
          <BarButton
            tip="พอดีหน้าต่าง (0)"
            className={cn('min-w-[104px] border-x border-white/20 px-2 tabular-nums')}
            disabled={!ready}
            onClick={zoom.fit}
            data-testid="editor-fit"
          >
            {zoom.zoomed ? `${Math.round((zoom.actual ? zoom.zoom / zoom.actual : zoom.zoom) * 100)}%` : 'พอดีหน้าต่าง'}
          </BarButton>
          <BarButton aria-label="ขยาย" tip={`ขยาย (${MOD_KEY} + หรือ ${MOD_KEY} + ล้อเมาส์)`} className="w-9" disabled={!ready || !zoom.canZoomIn} onClick={() => zoom.zoomBy(ZOOM_STEP)} data-testid="editor-zoom-in">
            <Plus className="size-4" aria-hidden />
          </BarButton>
          <BarButton
            aria-pressed={zoom.atActual}
            tip={
              !zoom.canActual
                ? 'รูปนี้เล็กกว่าพื้นที่ แสดงเกิน 100% อยู่แล้ว'
                : zoom.atActual
                  ? 'กลับไปพอดีหน้าต่าง (Z)'
                  : 'ดูขนาดจริง 100% ของไฟล์ (Z หรือดับเบิลคลิกบนภาพ)'
            }
            className={cn('border-l border-white/20 px-3', zoom.atActual && 'bg-white/20')}
            disabled={!ready || !zoom.canActual}
            onClick={() => zoom.toggleActual(null)}
            data-testid="editor-actual"
          >
            100%
          </BarButton>
        </div>
      )}
    </div>
  );
}

function paint(el: HTMLCanvasElement | null, image: ImageData | null) {
  if (!el || !image) return;
  el.width = image.width;
  el.height = image.height;
  el.getContext('2d')?.putImageData(image, 0, 0);
}

function sameRect(a: UnitRect, b: UnitRect): boolean {
  return Math.abs(a.x - b.x) < 1e-6 && Math.abs(a.y - b.y) < 1e-6 && Math.abs(a.w - b.w) < 1e-6 && Math.abs(a.h - b.h) < 1e-6;
}
