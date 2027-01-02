import { useCallback, useEffect, useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useLocation, useNavigate, useParams } from 'react-router';
import { toast } from 'sonner';
import { ArrowLeft, Ban, ChevronLeft, ChevronRight, ClipboardPaste, Copy, EllipsisVertical, ExternalLink, Flag, FolderOpen, Image as ImageIcon, Minus, PanelRight, Plus, ScanFace, Palette, SlidersHorizontal, Sparkles, Undo2, Upload, X } from 'lucide-react';
import { useHistoryGuard, useViewer, viewerPhotoIdNow, type ViewerLocationState } from '@/app/navigation';
import { Button, IconButton } from '@/components/ui/Button';
import { ConfirmDialog } from '@/components/ui/Dialog';
import { ErrorState, LoadingBlock } from '@/components/ui/Feedback';
import { WithoutHelpLinks } from '@/components/ui/HelpLink';
import { Menu, MenuContent, MenuItem, MenuTrigger } from '@/components/ui/Overlay';
import { ExportDialog } from '@/features/export/ExportDialog';
import { cn } from '@/lib/cn';
import { errorMessage, formatCount } from '@/lib/format';
import { assetUrl, call } from '@/lib/ipc/client';
import type { Id, PhotoDetails, PhotoFlag } from '@/lib/ipc/types';
import { qk } from '@/lib/queries';
import { useEditClipboard } from '@/stores/editClipboard';
import { useRemembered } from '@/lib/useRemembered';
import { PasteEditDialog } from './PasteEditDialog';
import { editStart } from './editSummary';
import { aiFlagReason, FLAG_LABEL, flagForKey, useSetPhotoFlags } from './PhotoFlags';
import { AssistantButton } from '@/features/assistant/AssistantButton';
import { GenerateDialog } from '@/features/assistant/GenerateDialog';
import { useAssistant } from '@/stores/assistant';
import { useSettings } from '@/stores/settings';
import { useUi } from '@/stores/ui';
import { Filmstrip, type FilmMemory } from './Filmstrip';
import { PhotoEditor, type EditorHistory, type EditorPanel } from './PhotoEditor';
import { ViewToggle } from './ViewToggle';
import { plusMinus } from './keySliders';
import { isTypingTarget, overlayOpen, tooSoon } from './viewerKeys';
import { ViewerInspector } from './ViewerInspector';
import { ViewerStage, type ViewerStageHandle } from './ViewerStage';
import { FILE_MANAGER } from '@/lib/platform';

// หน้าแต่งภาพจำไว้จนปิดแอป: แท็บ/ส่วนที่เปิดไว้ และขั้นที่เลิกทำได้ของแต่ละรูป (ออกไปที่ตารางแล้วกลับมาก็ยังอยู่)
let editorPanel: EditorPanel = { tab: 'light', crop: false };
const editorHistory = new Map<Id, EditorHistory>();
const MAX_HISTORIES = 200;
function keepHistory(id: Id, history: EditorHistory) {
  editorHistory.delete(id);
  editorHistory.set(id, history);
  if (editorHistory.size > MAX_HISTORIES) editorHistory.delete(editorHistory.keys().next().value as Id);
}

/**
 * S15 — ตัวดูภาพ วางทับพื้นที่เนื้อหาโดยหน้าที่มายังอยู่ข้างหลัง
 * ปิดแล้วจึงกลับไปที่ตำแหน่งเลื่อน ตัวกรอง และรูปที่เลือกไว้เดิม
 */
export function PhotoViewer() {
  const { photoId = '' } = useParams();
  const navigate = useNavigate();
  const location = useLocation();
  const viewer = useViewer();
  const qc = useQueryClient();
  const state = location.state as ViewerLocationState | null;
  const stage = useRef<ViewerStageHandle>(null);

  // เปิด/ปิดกรอบใบหน้าจำไว้ใช้กับทุกรูปและทุกครั้งที่เปิด · กำลังดูใบหน้าที่เลือกหรือวาดกรอบใหม่ = เห็นกรอบชั่วคราว ไม่เปลี่ยนที่ตั้งไว้
  const facesOn = useSettings((s) => s.showFaces);
  const setFacesOn = useSettings((s) => s.setShowFaces);
  const [drawMode, setDrawMode] = useState(false);
  const [inspectorOpen, setInspectorOpen] = useRemembered('viewer.inspector', true);
  const [selectedFaceId, setSelectedFaceId] = useState<Id | null>(null);
  const showFaces = facesOn || drawMode || selectedFaceId !== null;
  const [showUnclear, setShowUnclear] = useRemembered('viewer.unclearFaces', false);
  const [zoom, setZoom] = useState(1);
  // zoom ที่เป็น 100% ของรูปนี้ (null = ยังไม่รู้ขนาด) — ตัวเลขบนปุ่มเป็นร้อยละของพิกเซลจริง แบบ Lightroom
  const [actual, setActual] = useState<number | null>(null);
  const onZoomChange = useCallback((next: number, one: number | null) => {
    setZoom(next);
    setActual(one);
  }, []);
  const atActual = actual !== null && Math.abs(zoom - actual) <= actual * 0.005;
  const [exporting, setExporting] = useState(false);
  const [editing, setEditingHere] = useState(false);
  const setEditing = useCallback((on: boolean) => {
    setEditingHere(on);
    useUi.getState().setPhotoEditing(on);
  }, []);
  const [confirmRevert, setConfirmRevert] = useState(false);
  const [pasting, setPasting] = useState(false);
  const [generating, setGenerating] = useState(false);
  const clipboard = useEditClipboard();

  const details = useQuery({ queryKey: qk.photo(photoId), queryFn: () => call('get_photo_details', { photoId }) });
  const data = details.data?.id === photoId ? details.data : undefined;

  const session = viewer.session.current;
  const ids = session.ids;
  const index = ids.indexOf(photoId);
  const total = Math.max(session.total ?? ids.length, ids.length);
  // รูปหลุดจากชุดระหว่างดูอยู่ (เช่นดูเฉพาะ "ยังไม่แต่ง" แล้วแต่งรูปนี้) ก็ยังไปต่อได้: รูปที่มาอยู่ตำแหน่งเดิมคือรูปถัดไป
  const lastIndex = useRef(0);
  if (index >= 0) lastIndex.current = index;
  const beside = (id: Id, step: 1 | -1): Id | undefined => {
    const now = viewer.session.current.ids;
    const at = now.indexOf(id);
    return at >= 0 ? now[at + step] : now[step === 1 ? lastIndex.current : lastIndex.current - 1];
  };
  const previousId = beside(photoId, -1);
  const nextId = beside(photoId, 1);

  // โหมดแต่งภาพ (DECISIONS ข้อ 81) ค้างไว้จนกด "เสร็จ": ไปรูปอื่นแล้วแผงเครื่องมือยังอยู่ · เปิดมาที่โหมดนี้เลยได้ (แต่งทีละรูป — ข้อ 32)
  const sessionRef = viewer.session;
  useEffect(() => {
    setDrawMode(false);
    setSelectedFaceId(null);
    const opened = sessionRef.current;
    if (!opened.edit) return;
    sessionRef.current = { ...opened, edit: false };
    setEditing(true);
  }, [photoId, sessionRef, setEditing]);

  // บันทึกการแต่งแล้ว: ใช้ข้อมูลใหม่ทันที และให้ภาพย่อในหน้าที่มาเปลี่ยนตาม
  const applyEdited = useCallback(
    (result: PhotoDetails) => {
      qc.setQueryData(qk.photo(result.id), result);
      void qc.invalidateQueries({ queryKey: ['photos'] });
    },
    [qc],
  );
  const revert = useMutation({
    mutationFn: () => call('reset_photo_edit', { photoId }),
    onSuccess: (result) => {
      applyEdited(result);
      setConfirmRevert(false);
      toast.success('กลับเป็นภาพต้นฉบับแล้ว');
    },
    onError: (error) => toast.error(errorMessage(error)),
  });

  // ใกล้ท้ายของรูปที่โหลดแล้ว → ขอให้หน้าที่มาโหลดหน้าถัดไป เพื่อกดถัดไปต่อได้จนครบชุดผล
  const loadedCount = ids.length;
  useEffect(() => {
    if (index >= 0 && index >= loadedCount - 4) viewer.session.current.requestMore?.();
  }, [index, loadedCount, viewer.session, viewer.version]);

  const goTo = useCallback(
    (id: Id | undefined) => {
      // เปลี่ยนรูปแทนที่ history เดิม: ปิดครั้งเดียวกลับถึงหน้าที่มา
      if (id) navigate(`/photos/${id}`, { replace: true, state: location.state });
    },
    [navigate, location.state],
  );

  // กดลูกศรถี่กว่าที่ React วาดทัน: นับจากรูปที่อยู่ใน URL ตอนนั้น ไม่ใช่รูปที่ยังวาดค้างอยู่
  const besideNow = useRef(beside);
  besideNow.current = beside;
  const step = useCallback((by: 1 | -1) => goTo(besideNow.current(viewerPhotoIdNow() ?? '', by)), [goTo]);
  const edge = useCallback((end: 'first' | 'last') => goTo(sessionRef.current.ids.at(end === 'first' ? 0 : -1)), [goTo, sessionRef]);

  // โหมดแต่งภาพ: โหลดข้อมูลของรูปข้างเคียงไว้ก่อน ไปต่อแล้วแผงเครื่องมือจึงไม่หายไปชั่วครู่
  useQuery({ queryKey: qk.photo(nextId ?? ''), queryFn: () => call('get_photo_details', { photoId: nextId as Id }), enabled: editing && Boolean(nextId) });
  useQuery({ queryKey: qk.photo(previousId ?? ''), queryFn: () => call('get_photo_details', { photoId: previousId as Id }), enabled: editing && Boolean(previousId) });
  // ข้อมูลของรูปใหม่ยังมาไม่ถึง: คงหน้าแต่งภาพของรูปก่อนหน้าไว้ ไม่ให้กะพริบ
  const shownData = useRef<PhotoDetails | undefined>(undefined);
  if (data || !editing) shownData.current = data;
  const editorData = editing ? shownData.current : undefined;
  const editable = editorData && editorData.width > 0 && editorData.originalAvailable;

  // คัดก่อนแต่ง (DECISIONS ข้อ 33): P เลือก · X ไม่เอา แล้วไปรูปถัดไปเอง · U ล้าง — เห็นผลทันที บันทึกตามหลัง
  const setFlags = useSetPhotoFlags();
  // คัดรูปที่อยู่ใน URL ตอนกดจริง: กด P แล้ว X ติดกันเร็ว ๆ — URL เปลี่ยนเป็นรูปถัดไปแล้วแต่ React อาจยังวาดรูปเดิม
  // ถ้าใช้ state ของรอบที่วาดอยู่ X จะไปทับรูปก่อนหน้า (e2e จับได้) · คัดได้แม้รายละเอียดของรูปยังโหลดไม่เสร็จ
  const mutateFlags = useRef(setFlags.mutate);
  mutateFlags.current = setFlags.mutate;
  const sessionNow = viewer.session;
  // การคัดบนแถวภาพย่อ: ที่เพิ่งกดในนี้ขึ้นทันที จนกว่ารายการของหน้าที่มาจะโหลดใหม่ (ซึ่งรวมการคัดนี้แล้ว)
  const justFlagged = useRef(new Map<Id, PhotoFlag | null>());
  const listFlags = viewer.session.current.flags;
  useEffect(() => justFlagged.current.clear(), [listFlags]);
  const flagOf = (id: Id): PhotoFlag | null => {
    const now = justFlagged.current.get(id);
    return now !== undefined ? now : listFlags ? (listFlags.get(id) ?? null) : (qc.getQueryData<PhotoDetails>(qk.photo(id))?.flag ?? null);
  };
  const applyFlag = useCallback(
    (flag: PhotoFlag | null, advance: boolean) => {
      const id = viewerPhotoIdNow();
      if (!id) return;
      const current = qc.getQueryData<PhotoDetails>(qk.photo(id));
      if (current) qc.setQueryData(qk.photo(id), { ...current, flag });
      justFlagged.current.set(id, flag);
      mutateFlags.current({ selection: { kind: 'explicit', photoIds: [id] }, flag });
      const name = current?.filename ?? 'รูปนี้';
      toast.success(flag ? `${FLAG_LABEL[flag]} ${name}` : `ล้างการคัด ${name}`, { id: 'photo-flags' });
      const ids = sessionNow.current.ids;
      const at = ids.indexOf(id);
      const next = at >= 0 ? ids[at + 1] : undefined;
      if (advance && next) goTo(next);
    },
    [qc, goTo, sessionNow],
  );

  const close = useCallback(() => {
    if (state?.pushed) navigate(-1);
    else navigate({ pathname: state?.backgroundLocation.pathname ?? '/home', search: state?.backgroundLocation.search ?? '' }, { replace: true });
  }, [state, navigate]);
  // คืน focus หลังตัวดูภาพหายไปแล้วจริง ๆ: ระหว่างที่ยังอยู่ หน้าข้างหลังรับ focus ไม่ได้ (inert)
  const { restoreFocus } = viewer;
  useEffect(
    () => () => {
      window.setTimeout(() => {
        if (!viewerPhotoIdNow()) restoreFocus();
      }, 0);
    },
    [restoreFocus],
  );
  // ย้อนกลับด้วยปุ่มข้างของเมาส์ / ⌘[ = ปิดตัวดูภาพทางเดียวกับปุ่ม "กลับ" (คืน focus ให้จุดที่เปิด)
  useHistoryGuard((direction) => {
    if (direction !== 'back') return false;
    close();
    return true;
  });

  // Esc ที่ปิดกล่องหรือเมนูซึ่งซ้อนอยู่บนตัวดูภาพ ต้องไม่ปิดตัวดูภาพไปด้วย: Radix ปิดของมันในช่วง capture ของ document แล้ว React
  // วาดใหม่ก่อนที่ listener ข้างล่าง (ช่วง bubble) จะทำงาน กล่องจึงหายจากหน้าไปแล้วตอนถาม overlayOpen() —
  // จดไว้ตั้งแต่ช่วง capture ของ window ซึ่งมาก่อน (ref เพราะ effect อาจผูก listener ใหม่ระหว่างสองช่วงนั้น)
  const overlayAtKeydown = useRef(false);
  useEffect(() => {
    const onKeyCapture = () => {
      overlayAtKeydown.current = overlayOpen();
    };
    window.addEventListener('keydown', onKeyCapture, true);
    return () => window.removeEventListener('keydown', onKeyCapture, true);
  }, []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (isTypingTarget(event.target) || overlayAtKeydown.current || overlayOpen()) return;
      if (event.altKey) return;
      // ขยายภาพ: + − 0 และ ⌘ + − 0 (ในหน้าแต่งภาพ + − เปล่า ๆ เป็นของแถบเลื่อน จึงใช้ ⌘ ได้ทั้งสองหน้า)
      const direction = plusMinus(event);
      if (direction || event.key === '0' || event.code === 'Digit0') {
        event.preventDefault();
        if (direction) stage.current?.zoomBy(direction > 0 ? 1.4 : 1 / 1.4);
        else stage.current?.fit();
        return;
      }
      if (event.metaKey || event.ctrlKey) return;
      const flag = flagForKey(event);
      if (flag !== undefined) {
        event.preventDefault();
        applyFlag(flag, flag !== null);
        return;
      }
      switch (event.key) {
        case 'ArrowLeft':
        case 'ArrowRight':
          event.preventDefault();
          if (!tooSoon(event)) step(event.key === 'ArrowLeft' ? -1 : 1);
          break;
        case 'Home':
        case 'End':
          event.preventDefault();
          edge(event.key === 'Home' ? 'first' : 'last');
          break;
        case 'Escape':
          event.preventDefault();
          if (drawMode) setDrawMode(false);
          else close();
          break;
        default:
          // Z = 100% ↔ พอดีหน้าต่าง แบบ Lightroom (ดูตำแหน่งปุ่ม จึงใช้ได้ขณะแป้นเป็นภาษาไทย)
          if (event.code === 'KeyZ' && !event.shiftKey) {
            event.preventDefault();
            stage.current?.toggleActual();
          }
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [step, edge, close, drawMode, applyFlag]);

  const reveal = useMutation({
    mutationFn: () => call('reveal_photo', { photoId }),
    onError: (error) => toast.error(errorMessage(error)),
  });
  const openOriginal = useMutation({
    mutationFn: () => call('open_photo', { photoId }),
    onError: (error) => toast.error(errorMessage(error)),
  });
  const setCover = useMutation({
    mutationFn: () => call('set_event_cover', { eventId: data?.eventId as Id, photoId }),
    onSuccess: (event) => {
      void qc.invalidateQueries({ queryKey: ['events'] });
      toast.success(`ใช้รูปนี้เป็นภาพปกของ ${event.title} แล้ว (ไม่เขียนข้อมูลลงไฟล์ต้นฉบับ)`);
    },
    onError: (error) => toast.error(errorMessage(error)),
  });

  const filmMemory = useRef<FilmMemory>({ loaded: new Map(), left: null });
  const picked = session.picked;
  // การแต่งล่าสุดที่บันทึกแล้วของรูปนี้ (หน้าแต่งภาพบันทึกก่อนเรียก) → รูปอื่นที่เลือก
  const matchEdit = () => {
    const now = qc.getQueryData<PhotoDetails>(qk.photo(photoId));
    if (now?.edit) picked?.matchEdit(photoId, { settings: now.edit.settings, filename: now.filename, start: editStart(now) });
    else toast.info('รูปนี้ยังไม่ได้แต่ง แต่งรูปนี้ก่อน แล้วกดอีกครั้ง', { id: 'match-edit' });
  };
  // `go` = ทำหลังเก็บงานของหน้าที่แสดงแถวนี้แล้ว (หน้าแต่งภาพบันทึกรูปนี้ก่อน)
  const filmstrip = (go: (act: () => void) => void) =>
    ids.length > 1 &&
    index >= 0 && (
      <Filmstrip
        ids={ids}
        photoId={photoId}
        // รูปที่เพิ่งแต่ง: ภาพย่อของการแต่งล่าสุด ไม่ใช่ภาพเดิมที่จำไว้ · เพิ่งแต่งหลายรูปพร้อมกัน (ข้อมูลรายรูปที่จำไว้เก่าแล้ว): รุ่นจากรายการของหน้าที่มา
        srcOf={(id) => {
          const key = qk.photo(id);
          const known = id === photoId ? data : qc.getQueryState(key)?.isInvalidated ? undefined : qc.getQueryData<PhotoDetails>(key);
          return assetUrl('thumb', id, known ? (known.editId ?? known.revisionId) : session.versions?.get(id));
        }}
        flagOf={flagOf}
        onPick={(id) => go(() => goTo(id))}
        picked={picked}
        onMatchEdit={() => go(matchEdit)}
        onExport={() => go(() => picked?.exportAll())}
        onNearEnd={() => viewer.session.current.requestMore?.()}
        memory={filmMemory.current}
      />
    );

  return (
    <div role="dialog" aria-modal="false" aria-label="ตัวดูภาพ" data-testid="photo-viewer" className="anim-fade absolute inset-0 z-30 flex flex-col bg-canvas">
      <div className="@container/bar shrink-0">
        <div data-tauri-drag-region="deep" className="flex min-h-[60px] flex-wrap items-center gap-x-2 gap-y-2 border-b border-line bg-surface px-4 py-2">
          <Button size="sm" icon={<ArrowLeft className="size-4" aria-hidden />} onClick={close} data-testid="viewer-close">
            {viewer.session.current.originLabel}
          </Button>
          {viewer.session.current.owner && <ViewToggle view="large" onChange={close} />}
          {/* ชื่อไฟล์: แสดงเมื่อจอกว้างพอให้ปุ่มทั้งหมดอยู่แถวเดียว (แผงรายละเอียดเปิดอยู่ก็มีชื่อที่หัวแผงแล้ว) ·
              หดตามที่ว่าง (basis-0) ไม่ดันปุ่มอื่นให้ตกแถว */}
          <p
            className={cn(
              'hidden max-w-[240px] min-w-16 shrink grow-[3] basis-0 truncate text-sm font-semibold text-ink',
              inspectorOpen ? 'min-[1700px]:block' : 'min-[1500px]:block',
            )}
            title={data?.filename}
          >
            {data?.filename ?? ' '}
          </p>
          {index >= 0 && ids.length > 1 && (
            <div className="flex items-center gap-1">
              <IconButton label="รูปก่อนหน้า (ลูกศรซ้าย)" size="sm" disabled={!previousId} onClick={() => goTo(previousId)} data-testid="viewer-prev" className="border border-line-strong">
                <ChevronLeft className="size-4" aria-hidden />
              </IconButton>
              <span className="min-w-[76px] text-center text-[13.5px] text-muted tabular-nums" aria-live="polite">
                {formatCount(index + 1)} / {formatCount(total)}
              </span>
              <IconButton label="รูปถัดไป (ลูกศรขวา)" size="sm" disabled={!nextId} onClick={() => goTo(nextId)} data-testid="viewer-next" className="border border-line-strong">
                <ChevronRight className="size-4" aria-hidden />
              </IconButton>
            </div>
          )}

          <div className="flex items-center gap-1" role="group" aria-label="คัดรูป">
            <IconButton
              label={data?.flag === 'pick' ? 'เลือกไว้แล้ว — กดอีกครั้งเพื่อล้าง (U)' : 'เลือกรูปนี้ (P)'}
              size="sm"
              disabled={!data}
              aria-pressed={data?.flag === 'pick'}
              onClick={() => applyFlag(data?.flag === 'pick' ? null : 'pick', false)}
              data-testid="viewer-flag-pick"
              className={cn('border', data?.flag === 'pick' ? 'border-ok bg-ok text-white hover:bg-ok hover:text-white' : 'border-line-strong')}
            >
              <Flag className="size-4" fill={data?.flag === 'pick' ? 'currentColor' : 'none'} aria-hidden />
            </IconButton>
            <IconButton
              label={data?.flag === 'reject' ? 'ไม่เอาแล้ว — กดอีกครั้งเพื่อล้าง (U)' : 'ไม่เอารูปนี้ (X) — ไฟล์ไม่ถูกลบ'}
              size="sm"
              disabled={!data}
              aria-pressed={data?.flag === 'reject'}
              onClick={() => applyFlag(data?.flag === 'reject' ? null : 'reject', false)}
              data-testid="viewer-flag-reject"
              className={cn('border', data?.flag === 'reject' ? 'border-ink bg-ink text-surface hover:bg-ink hover:text-surface' : 'border-line-strong')}
            >
              <Ban className="size-4" aria-hidden />
            </IconButton>
          </div>

          <div className="min-w-2 flex-1" />

          <button
            type="button"
            role="switch"
            aria-checked={showFaces}
            onClick={() => {
              setFacesOn(!showFaces);
              setDrawMode(false);
              setSelectedFaceId(null);
            }}
            title="แสดงใบหน้า"
            data-testid="viewer-toggle-faces"
            className={cn(
              'inline-flex h-8 items-center gap-2 rounded-lg border px-2.5 text-[13px] font-semibold',
              showFaces ? 'border-brand-line bg-brand-soft text-action' : 'border-line-strong bg-surface text-muted',
            )}
          >
            <ScanFace className="size-4" aria-hidden />
            {/* จอแคบ: เหลือไอคอนกับสวิตช์ ให้ปุ่มทั้งหมดอยู่แถวเดียว */}
            <span className="sr-only @[1270px]/bar:not-sr-only">แสดงใบหน้า</span>
            <span className={cn('relative h-4 w-7 rounded-full transition-colors', showFaces ? 'bg-brand' : 'bg-line-strong')} aria-hidden>
              <span className={cn('absolute top-0.5 size-3 rounded-full bg-white transition-all', showFaces ? 'left-3.5' : 'left-0.5')} />
            </span>
          </button>

          <div className="flex items-center rounded-lg border border-line-strong">
            <IconButton label="ย่อ (−)" size="sm" onClick={() => stage.current?.zoomBy(1 / 1.4)} disabled={zoom <= 1.001}>
              <Minus className="size-4" aria-hidden />
            </IconButton>
            <button
              type="button"
              onClick={() => stage.current?.fit()}
              title="พอดีหน้าต่าง (0)"
              className="h-8 min-w-[96px] border-x border-line-strong px-2 text-[13px] font-semibold text-ink hover:bg-sunken"
              data-testid="viewer-fit"
            >
              {zoom <= 1.001 ? 'พอดีหน้าต่าง' : `${Math.round((actual ? zoom / actual : zoom) * 100)}%`}
            </button>
            <IconButton label="ขยาย (+)" size="sm" onClick={() => stage.current?.zoomBy(1.4)}>
              <Plus className="size-4" aria-hidden />
            </IconButton>
            <button
              type="button"
              onClick={() => stage.current?.toggleActual()}
              disabled={actual === null || actual <= 1.001}
              aria-pressed={atActual}
              title={
                actual !== null && actual <= 1.001
                  ? 'รูปนี้เล็กกว่าพื้นที่ แสดงเกิน 100% อยู่แล้ว'
                  : atActual
                    ? 'กลับไปพอดีหน้าต่าง (Z)'
                    : 'ดูขนาดจริง 100% — 1 พิกเซลของภาพเท่ากับ 1 พิกเซลของจอ ใช้ดูความคมและนอยส์ (Z หรือดับเบิลคลิกบนภาพ)'
              }
              className={cn(
                'h-8 border-l border-line-strong px-2.5 text-[13px] font-semibold disabled:cursor-not-allowed disabled:opacity-45',
                atActual ? 'bg-brand-soft text-action' : 'text-ink hover:bg-sunken',
              )}
              data-testid="viewer-actual"
            >
              100%
            </button>
          </div>

          <Button
            size="sm"
            icon={<SlidersHorizontal className="size-4" aria-hidden />}
            onClick={() => setEditing(true)}
            disabled={!data || data.width <= 0 || !data.originalAvailable}
            title={data && !data.originalAvailable ? 'แต่งภาพได้เมื่อไฟล์ต้นฉบับพร้อม' : undefined}
            data-testid="viewer-edit"
          >
            แต่งภาพ
          </Button>

          <Button size="sm" icon={<Upload className="size-4" aria-hidden />} onClick={() => setExporting(true)} disabled={!data} data-testid="viewer-export">
            ส่งออกสำเนา
          </Button>

          <Menu>
            <MenuTrigger asChild>
              <IconButton label="คำสั่งเพิ่มเติมของรูปนี้" size="sm" disabled={!data} className="border border-line-strong">
                <EllipsisVertical className="size-4" aria-hidden />
              </IconButton>
            </MenuTrigger>
            <MenuContent>
              <MenuItem icon={<FolderOpen />} disabled={!data?.originalAvailable} onSelect={() => reveal.mutate()}>
                เปิดใน {FILE_MANAGER}
              </MenuItem>
              <MenuItem icon={<ExternalLink />} disabled={!data?.originalAvailable} onSelect={() => openOriginal.mutate()}>
                เปิดต้นฉบับด้วยแอปของระบบ
              </MenuItem>
              <MenuItem icon={<ImageIcon />} onSelect={() => setCover.mutate()}>
                ใช้เป็นภาพปกกิจกรรม
              </MenuItem>
              <MenuItem
                icon={<ScanFace />}
                onSelect={() => setDrawMode(true)}
              >
                เพิ่มกรอบใบหน้า
              </MenuItem>
              <MenuItem
                icon={<Copy />}
                disabled={!data?.edit}
                onSelect={() => {
                  if (!data?.edit) return;
                  clipboard.copy({ settings: data.edit.settings, filename: data.filename, start: editStart(data) });
                  toast.success('คัดลอกการแต่งแล้ว เลือกรูปอื่นแล้วกด “วางการแต่ง”');
                }}
              >
                คัดลอกการแต่ง
              </MenuItem>
              <MenuItem icon={<ClipboardPaste />} disabled={!clipboard.copied} onSelect={() => setPasting(true)}>
                วางการแต่ง
              </MenuItem>
              <MenuItem icon={<Sparkles />} onSelect={() => setGenerating(true)}>
                สร้างภาพด้วย AI…
              </MenuItem>
              <MenuItem
                icon={<Palette />}
                disabled={!data}
                onSelect={() => {
                  if (!data) return;
                  useAssistant.getState().setReference({ reference: { kind: 'photo', photoId }, label: data.filename });
                  useUi.getState().setAssistantOpen(true);
                  toast.success('ตั้งเป็นภาพตัวอย่างในผู้ช่วย AI แล้ว — บอก AI ได้เลยว่าจะให้แต่งรูปไหนตามภาพนี้');
                }}
              >
                ใช้เป็นภาพตัวอย่างในผู้ช่วย AI
              </MenuItem>
              {data?.edit && (
                <MenuItem icon={<Undo2 />} onSelect={() => setConfirmRevert(true)} data-testid="viewer-revert">
                  กลับเป็นภาพต้นฉบับ
                </MenuItem>
              )}
            </MenuContent>
          </Menu>

          <IconButton
            label={inspectorOpen ? 'ซ่อนรายละเอียดภาพ' : 'แสดงรายละเอียดภาพ'}
            size="sm"
            aria-pressed={inspectorOpen}
            onClick={() => setInspectorOpen(!inspectorOpen)}
            className={cn('border', inspectorOpen ? 'border-brand-line bg-brand-soft text-action' : 'border-line-strong')}
          >
            <PanelRight className="size-4" aria-hidden />
          </IconButton>
          <AssistantButton size="sm" />
          <IconButton label="ปิดตัวดูภาพ (Esc)" size="sm" onClick={close} data-testid="viewer-close-x">
            <X className="size-5" aria-hidden />
          </IconButton>
        </div>
      </div>

      <div className="flex min-h-0 flex-1 gap-3 p-3">
        <div className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-2xl bg-viewer">
          <div className="relative flex min-h-0 flex-1">
            <ViewerStage
              ref={stage}
              photoId={photoId}
              details={data}
              showFaces={showFaces}
              showUnclear={showUnclear}
              drawMode={drawMode}
              onDrawModeChange={setDrawMode}
              selectedFaceId={selectedFaceId}
              onSelectFace={setSelectedFaceId}
              onZoomChange={onZoomChange}
            />
            {data?.flag && (
              // สถานะการคัดของรูปนี้ เห็นได้ทันทีระหว่างไล่คัด (DECISIONS ข้อ 33)
              <span
                data-testid="viewer-flag-state"
                className={cn(
                  'pointer-events-none absolute top-3 left-3 inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-[13px] font-semibold text-white shadow-card',
                  data.flag === 'pick' ? 'bg-ok' : 'bg-black/70',
                )}
              >
                {data.flag === 'pick' ? <Flag className="size-3.5" fill="currentColor" aria-hidden /> : <Ban className="size-3.5" aria-hidden />}
                {data.flagAi ? 'AI ' : ''}
                {data.flag === 'pick' ? 'เลือกไว้' : 'ไม่เอา'}
                {data.flagAi && <span className="font-normal opacity-90">· {aiFlagReason(data.flagAi)}</span>}
              </span>
            )}
            {previousId && (
              <button
                type="button"
                aria-label="รูปก่อนหน้า"
                onClick={() => goTo(previousId)}
                className="absolute top-1/2 left-3 flex size-11 -translate-y-1/2 items-center justify-center rounded-full bg-black/45 text-white opacity-70 hover:bg-black/65 hover:opacity-100"
              >
                <ChevronLeft className="size-6" aria-hidden />
              </button>
            )}
            {nextId && (
              <button
                type="button"
                aria-label="รูปถัดไป"
                onClick={() => goTo(nextId)}
                className="absolute top-1/2 right-3 flex size-11 -translate-y-1/2 items-center justify-center rounded-full bg-black/45 text-white opacity-70 hover:bg-black/65 hover:opacity-100"
              >
                <ChevronRight className="size-6" aria-hidden />
              </button>
            )}
          </div>
          {filmstrip((act) => act())}
        </div>

        {inspectorOpen && (
          <aside aria-label="รายละเอียดภาพ" className="w-[340px] max-w-[42%] shrink-0 overflow-hidden rounded-2xl border border-line bg-surface shadow-card">
            {details.isPending ? (
              <LoadingBlock label="กำลังโหลดรายละเอียดภาพ…" />
            ) : details.isError || !data ? (
              <ErrorState error={details.error} title="โหลดรายละเอียดภาพไม่สำเร็จ" onRetry={() => void details.refetch()} compact />
            ) : (
              <ViewerInspector
                details={data}
                selectedFaceId={selectedFaceId}
                onSelectFace={setSelectedFaceId}
                showUnclear={showUnclear}
                onShowUnclearChange={setShowUnclear}
                drawMode={drawMode}
                onDrawModeChange={setDrawMode}
                onReveal={() => reveal.mutate()}
                onOpenOriginal={() => openOriginal.mutate()}
                onSetCover={() => setCover.mutate()}
                settingCover={setCover.isPending}
                onGenerate={() => setGenerating(true)}
              />
            )}
          </aside>
        )}
      </div>

      {data && <ExportDialog open={exporting} onOpenChange={setExporting} selection={{ kind: 'explicit', photoIds: [photoId] }} count={1} previewPhotoId={photoId} />}
      {editorData && !editable && (
        // โหมดแต่งภาพมาถึงรูปที่แต่งไม่ได้ตอนนี้: บอกเหตุ แล้วให้ไปต่อได้ ไม่ค้างเงียบ ๆ
        <div role="status" data-testid="viewer-edit-skip" className="absolute bottom-24 left-1/2 z-40 flex -translate-x-1/2 items-center gap-3 rounded-xl border border-line bg-surface px-4 py-2.5 text-sm text-ink shadow-card">
          {editorData.originalAvailable ? 'รูปนี้ยังเตรียมข้อมูลไม่เสร็จ จึงยังแต่งไม่ได้' : 'ไฟล์ต้นฉบับของรูปนี้ไม่พร้อม จึงแต่งไม่ได้ตอนนี้'}
          {nextId ? (
            <Button size="sm" variant="primary" icon={<ChevronRight className="size-4" aria-hidden />} onClick={() => step(1)}>
              แต่งรูปถัดไป
            </Button>
          ) : (
            <Button size="sm" onClick={() => setEditing(false)}>
              ตกลง
            </Button>
          )}
        </div>
      )}
      {editable && (
        <WithoutHelpLinks>
          {/* จางเข้าครั้งเดียวตอนเปิดโหมด: หน้าแต่งภาพสร้างใหม่ทุกรูป (key) ถ้าจางที่ตัวมันเองจะเห็นหน้าดูภาพแวบขึ้นมาทุกครั้งที่กดถัดไป */}
          <div className="anim-fade absolute inset-0 z-40">
            <PhotoEditor
              key={editorData.id}
              details={editorData}
              originLabel={viewer.session.current.originLabel}
              position={index >= 0 && total > 1 ? { index, total } : null}
              hasPrevious={Boolean(previousId)}
              hasNext={Boolean(nextId)}
              onStep={step}
              onEdge={edge}
              onFlag={applyFlag}
              onSaved={applyEdited}
              onDone={() => setEditing(false)}
              onExit={close}
              filmstrip={filmstrip}
              fromList={Boolean(viewer.session.current.owner)}
              initialPanel={editorPanel}
              onPanelChange={(panel) => (editorPanel = panel)}
              history={editorHistory.get(editorData.id)}
              onKeepHistory={(h) => keepHistory(editorData.id, h)}
            />
          </div>
        </WithoutHelpLinks>
      )}
      <PasteEditDialog open={pasting} onOpenChange={setPasting} selection={{ kind: 'explicit', photoIds: [photoId] }} count={1} />
      <GenerateDialog open={generating} onOpenChange={setGenerating} selection={{ kind: 'explicit', photoIds: [photoId] }} count={1} />
      <ConfirmDialog
        open={confirmRevert}
        onOpenChange={setConfirmRevert}
        title="กลับเป็นภาพต้นฉบับ?"
        description="การตัด หมุน และปรับเอียงของรูปนี้จะถูกลบ ไฟล์ต้นฉบับไม่เคยถูกแตะ ใบหน้าและชื่อยังอยู่ครบ"
        confirmLabel="กลับเป็นต้นฉบับ"
        busy={revert.isPending}
        onConfirm={() => revert.mutate()}
      />
    </div>
  );
}
