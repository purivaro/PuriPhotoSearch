import { forwardRef, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState } from 'react';
import { CircleCheck, CircleHelp, CloudOff, ScanFace, Sparkles, X } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { Popover, PopoverAnchor, PopoverContent } from '@/components/ui/Overlay';
import { LevelBadge } from '@/features/faces/LevelBadge';
import { suggestedName } from '@/features/review/reviewModel';
import { PersonPicker, type PersonChoice } from '@/features/people/PersonPicker';
import { cn } from '@/lib/cn';
import { formatCount, newRequestId } from '@/lib/format';
import { assetUrl } from '@/lib/ipc/client';
import type { FaceBox, Id, PhotoDetails } from '@/lib/ipc/types';
import {
  actualZoom,
  boxFromDrag,
  clampPan,
  clampZoom,
  imageRect,
  isUsableBox,
  maxZoom,
  panToCenter,
  percent,
  toNormalized,
  viewCenter,
  zoomAround,
  type NormalizedBox,
  type Point,
  type Size,
} from './geometry';
import { shownFaces } from './unclearFaces';
import { useFaceMutations } from './useFaceMutations';
import { usePixelRatio } from './usePixelRatio';

export interface ViewerStageHandle {
  zoomBy: (factor: number) => void;
  fit: () => void;
  /** ไปที่ 100% (อยู่ที่ 100% แล้ว = พอดีหน้าต่าง) — ขยายรอบตัวชี้ถ้าตัวชี้อยู่บนภาพ */
  toggleActual: () => void;
}

interface ViewerStageProps {
  photoId: Id;
  details: PhotoDetails | undefined;
  showFaces: boolean;
  /** แสดงใบหน้าที่เห็นไม่ชัดด้วย (ปกติไม่ขึ้นกรอบ — DECISIONS ข้อ 91) */
  showUnclear: boolean;
  drawMode: boolean;
  onDrawModeChange: (on: boolean) => void;
  selectedFaceId: Id | null;
  onSelectFace: (faceId: Id | null) => void;
  /** zoom เทียบกับพอดีหน้าต่าง และ zoom ที่เป็น 100% ของรูปนี้ (null = ยังไม่รู้ขนาดของรูป) */
  onZoomChange: (zoom: number, actual: number | null) => void;
}

/**
 * พื้นที่ภาพของตัวดูภาพ: พอดีหน้าต่าง / zoom / เลื่อน และกรอบใบหน้า
 * กรอบวางเป็นเปอร์เซ็นต์ภายในกล่องเดียวกับภาพ จึงตรงทุกระดับ zoom และทุกขนาดหน้าต่าง
 * (พิกัดเป็นสัดส่วนบนภาพที่หมุนตาม EXIF แล้ว ซึ่งตรงกับที่ WebView วาด)
 */
export const ViewerStage = forwardRef<ViewerStageHandle, ViewerStageProps>(function ViewerStage(
  { photoId, details, showFaces, showUnclear, drawMode, onDrawModeChange, selectedFaceId, onSelectFace, onZoomChange },
  ref,
) {
  const containerRef = useRef<HTMLDivElement>(null);
  const [container, setContainer] = useState<Size>({ w: 0, h: 0 });
  const [natural, setNatural] = useState<Size | null>(null);
  const [fullLoaded, setFullLoaded] = useState(false);
  const [fullFailed, setFullFailed] = useState(false);
  const [thumbFailed, setThumbFailed] = useState(false);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState<Point>({ x: 0, y: 0 });
  const [drag, setDrag] = useState<{ start: Point; current: Point } | null>(null);
  const [pending, setPending] = useState<NormalizedBox | null>(null);
  const [panning, setPanning] = useState(false);
  const panStart = useRef<{ pointer: Point; pan: Point } | null>(null);
  const requestId = useRef(newRequestId());
  const { createManual, assign, confirmSuggestion, rejectSuggestion } = useFaceMutations(photoId);
  // ใบหน้าที่ยังไม่มีชื่อซึ่งกำลังเปิดช่องตั้งชื่ออยู่ (คลิกกรอบแล้วตั้งชื่อได้ทันที ไม่ต้องลากกรอบเอง)
  const [namingFaceId, setNamingFaceId] = useState<Id | null>(null);
  // ภาพเต็มขนาด (ดูที่ 100% — DECISIONS ข้อ 53): ภาพ `photo` ของรูป RAW และรูปที่แต่งแล้วย่อไว้ ขยายเกินนั้นโหลดภาพเต็มขนาดมาทับ
  const [big, setBig] = useState<'idle' | 'loading' | 'ready' | 'failed'>('idle');
  // ตัวชี้อยู่ตรงไหนบนพื้นที่ภาพ (กด Z แล้วขยายรอบจุดนั้น)
  const hover = useRef<Point | null>(null);
  // อยู่ที่ 100% ที่ผู้ใช้สั่ง (ไม่ใช่ zoom ที่บังเอิญเท่ากัน) — ไปรูปถัดไปแล้วยังเป็น 100% ของรูปนั้น
  const actualMode = useRef(false);
  // มุมมองที่ขยายไว้ของรูปก่อน: ไปรูปถัดไปแล้วขยายเท่าเดิมที่จุดเดิม (ไล่ดูความคมของรูปที่ถ่ายรัวแบบ Lightroom)
  const carry = useRef<{ actual: boolean; zoom: number; center: Point } | null>(null);
  const lastPhoto = useRef(photoId);

  const shown = details?.edit ? { w: details.edit.width, h: details.edit.height } : details ? { w: details.width, h: details.height } : null;
  // ขนาดเต็มของรูป (พิกเซลของไฟล์ที่ส่งออก) — 100% เทียบกับขนาดนี้ ไม่ใช่ขนาดของภาพที่โหลดมาแสดง
  const pixels: Size | null = shown && shown.w > 0 && shown.h > 0 ? shown : null;
  const image: Size = natural ?? pixels ?? { w: 3, h: 2 };
  const dpr = usePixelRatio();
  const actual = pixels ? actualZoom(container, image, pixels, dpr) : null;
  const max = maxZoom(actual);
  const rect = imageRect(container, image, zoom, pan);
  const view = useRef({ container, image, zoom, pan, actual, max });
  view.current = { container, image, zoom, pan, actual, max };

  // เปลี่ยนรูป (หรือแต่งรูปนี้ใหม่) = เริ่มมุมมองใหม่ · เปลี่ยนรูปขณะขยายอยู่ = จำไว้ว่าขยายแค่ไหน ตรงไหน แล้วตั้งให้รูปใหม่
  const editId = details?.editId ?? null;
  useEffect(() => {
    if (lastPhoto.current !== photoId) {
      const v = view.current;
      carry.current = v.zoom > 1.001 ? { actual: actualMode.current, zoom: v.zoom, center: viewCenter(v.container, v.image, v.zoom, v.pan) } : null;
      lastPhoto.current = photoId;
    }
    actualMode.current = false;
    setBig('idle');
    setNatural(null);
    setFullLoaded(false);
    setFullFailed(false);
    setThumbFailed(false);
    setZoom(1);
    setPan({ x: 0, y: 0 });
    setDrag(null);
    setPending(null);
    setNamingFaceId(null);
  }, [photoId, editId]);

  // รูปใหม่รู้ขนาดแล้ว: ขยายเท่าเดิม (100% = 100% ของรูปนี้) ที่จุดเดิมบนภาพ — คิดจากขนาดของรูปใหม่ ไม่ใช่ภาพของรูปก่อนที่ยังค้างอยู่
  useEffect(() => {
    const c = carry.current;
    if (!c || details?.id !== photoId || !pixels || container.w <= 0 || container.h <= 0) return;
    carry.current = null;
    const one = actualZoom(container, pixels, pixels, dpr);
    const target = clampZoom(c.actual && one !== null ? Math.max(1, one) : c.zoom, maxZoom(one));
    actualMode.current = c.actual;
    setZoom(target);
    setPan(panToCenter(container, pixels, target, c.center));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [photoId, details?.id, pixels?.w, pixels?.h, container.w, container.h, dpr]);

  // พื้นที่เปลี่ยนขนาด (ย่อ/ขยายหน้าต่าง เปิด/ปิดแผงข้าง) ขณะอยู่ที่ 100% ที่สั่ง: คงที่ 100% ตรงจุดเดิม แบบ Lightroom
  // (ที่ 100% ภาพกว้างเท่าเดิมบนจอ pan เดิมจึงเป็นจุดเดิม) · 100% เล็กกว่าพื้นที่แล้ว = พอดีหน้าต่าง
  useEffect(() => {
    if (!actualMode.current || actual === null) return;
    if (actual <= 1.001) {
      actualMode.current = false;
      setZoom(1);
      setPan({ x: 0, y: 0 });
      return;
    }
    setZoom(actual);
    setPan((current) => clampPan(view.current.container, view.current.image, actual, current));
  }, [actual]);

  useEffect(() => onZoomChange(zoom, actual), [zoom, actual, onZoomChange]);

  useLayoutEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const measure = () => setContainer({ w: el.clientWidth, h: el.clientHeight });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  // ขนาดหน้าต่างเปลี่ยน: ดึงภาพกลับเข้าขอบ · อยู่ที่ 100% ที่สั่ง = zoom กำลังเปลี่ยนเป็น 100% ของพื้นที่ใหม่ (effect ข้างบน)
  // จำกัดตาม zoom นั้น ไม่ใช่ zoom ของพื้นที่เดิม (พื้นที่แคบลงแล้วภาพจะถูกดึงเข้ากลางเกินจริง)
  useEffect(() => {
    const v = view.current;
    const target = actualMode.current && v.actual !== null && v.actual > 1.001 ? v.actual : v.zoom;
    setPan((current) => clampPan(v.container, v.image, target, current));
  }, [container.w, container.h, image.w, image.h]);

  const applyZoom = useCallback((next: number, focus?: Point) => {
    const v = view.current;
    const point = focus ?? { x: v.container.w / 2, y: v.container.h / 2 };
    const result = zoomAround(v.container, v.image, v.zoom, v.pan, next, point, v.max);
    actualMode.current = false;
    setZoom(result.zoom);
    setPan(result.pan);
  }, []);

  const fit = useCallback(() => {
    actualMode.current = false;
    setZoom(1);
    setPan({ x: 0, y: 0 });
  }, []);

  // 100% แบบ Lightroom (Z · ดับเบิลคลิก · ปุ่ม 100%): ไปที่ 100% รอบจุดที่ชี้ · อยู่ที่ 100% แล้ว = กลับไปพอดีหน้าต่าง
  // · รูปที่เล็กกว่าพื้นที่ (100% เล็กกว่าพอดีหน้าต่าง) ไม่มี 100% ให้ไป
  const toggleActual = useCallback(
    (focus?: Point) => {
      const v = view.current;
      const at = v.actual !== null && Math.abs(v.zoom - v.actual) <= v.actual * 0.005;
      if (at || v.actual === null || v.actual <= 1.001) {
        if (v.zoom > 1.001) fit();
        return;
      }
      applyZoom(v.actual, focus ?? hover.current ?? undefined);
      actualMode.current = true;
    },
    [applyZoom, fit],
  );

  useImperativeHandle(
    ref,
    () => ({
      zoomBy: (factor) => applyZoom(clampZoom(view.current.zoom * factor, view.current.max)),
      fit,
      toggleActual: () => toggleActual(),
    }),
    [applyZoom, fit, toggleActual],
  );

  // wheel ต้องเป็น listener แบบ non-passive จึงจะกันหน้าเลื่อนได้
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const bounds = el.getBoundingClientRect();
      const factor = Math.exp(-event.deltaY * (event.ctrlKey ? 0.012 : 0.0022));
      applyZoom(view.current.zoom * factor, { x: event.clientX - bounds.left, y: event.clientY - bounds.top });
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, [applyZoom]);

  const localPoint = (event: { clientX: number; clientY: number }): Point => {
    const bounds = containerRef.current?.getBoundingClientRect();
    return { x: event.clientX - (bounds?.left ?? 0), y: event.clientY - (bounds?.top ?? 0) };
  };

  const onPointerDown = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 || pending) return;
    const point = localPoint(event);
    if (drawMode) {
      const start = toNormalized(rect, point);
      event.currentTarget.setPointerCapture(event.pointerId);
      setDrag({ start, current: start });
      return;
    }
    onSelectFace(null);
    if (zoom > 1) {
      event.currentTarget.setPointerCapture(event.pointerId);
      panStart.current = { pointer: point, pan };
      setPanning(true);
    }
  };

  const onPointerMove = (event: React.PointerEvent<HTMLDivElement>) => {
    const point = localPoint(event);
    hover.current = point;
    if (drag) {
      setDrag({ start: drag.start, current: toNormalized(rect, point) });
    } else if (panStart.current) {
      const origin = panStart.current;
      setPan(clampPan(container, image, zoom, { x: origin.pan.x + point.x - origin.pointer.x, y: origin.pan.y + point.y - origin.pointer.y }));
    }
  };

  const onPointerUp = () => {
    if (drag) {
      const box = boxFromDrag(drag.start, drag.current);
      setDrag(null);
      if (isUsableBox(box)) {
        requestId.current = newRequestId();
        setPending(box);
      }
    }
    panStart.current = null;
    setPanning(false);
  };

  const original = Boolean(details?.originalAvailable) && !fullFailed;
  const draft = drag ? boxFromDrag(drag.start, drag.current) : pending;
  // ใบหน้าที่อยู่นอกกรอบตัดไม่วาดบนภาพ (ยังอยู่ในรายการคนในรูป)
  const faces = shownFaces(details?.faces ?? [], showUnclear, selectedFaceId).filter((face) => !face.outsideCrop);
  const thumbVersion = details?.editId ?? details?.revisionId;
  // ภาพที่โหลดมาเล็กกว่าขนาดจริง (รูป RAW / รูปที่แต่ง) และขยายจนพิกเซลของจอมากกว่าพิกเซลของภาพนั้น → โหลดภาพเต็มขนาด
  // (โหลดแล้วใช้ต่อจนเปลี่ยนรูป แม้ย่อกลับ)
  const needBig = fullLoaded && natural !== null && pixels !== null && natural.w < pixels.w * 0.98 && rect.w * dpr > natural.w * 1.02;
  useEffect(() => {
    if (needBig) setBig((current) => (current === 'idle' ? 'loading' : current));
  }, [needBig]);

  return (
    <div
      ref={containerRef}
      data-testid="viewer-stage"
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
      onPointerLeave={() => {
        hover.current = null;
      }}
      onDoubleClick={(event) => {
        // ดับเบิลคลิกบนภาพ = 100% ↔ พอดีหน้าต่าง · ไม่นับที่กรอบใบหน้า และช่องตั้งชื่อที่เปิดอยู่ (อยู่นอกพื้นที่นี้ใน DOM)
        const target = event.target as Element;
        if (drawMode || pending || !event.currentTarget.contains(target) || target.closest('button')) return;
        toggleActual(localPoint(event));
      }}
      className={cn(
        'relative min-h-0 flex-1 touch-none overflow-hidden select-none',
        drawMode ? 'cursor-crosshair' : zoom > 1 ? (panning ? 'cursor-grabbing' : 'cursor-grab') : 'cursor-default',
      )}
    >
      <div data-testid="viewer-image-box" className="absolute" style={{ left: rect.x, top: rect.y, width: rect.w, height: rect.h }}>
        {/* ภาพย่อแสดงทันที แล้วภาพต้นฉบับค่อยขึ้นทับเมื่อโหลดเสร็จ */}
        {!thumbFailed && (
          <img
            key={`thumb-${photoId}-${thumbVersion}`}
            src={assetUrl('thumb', photoId, thumbVersion)}
            alt=""
            draggable={false}
            onLoad={(event) => {
              const el = event.currentTarget;
              setNatural((current) => current ?? { w: el.naturalWidth, h: el.naturalHeight });
            }}
            onError={() => setThumbFailed(true)}
            className="absolute inset-0 size-full"
          />
        )}
        {details?.originalAvailable && !fullFailed && (
          <img
            key={`full-${photoId}-${thumbVersion}`}
            src={assetUrl('photo', photoId, thumbVersion)}
            alt={details.filename}
            draggable={false}
            decoding="async"
            onLoad={(event) => {
              const el = event.currentTarget;
              // ขนาดจริงหลังหมุนตาม EXIF ตามที่ WebView วาด
              setNatural({ w: el.naturalWidth, h: el.naturalHeight });
              setFullLoaded(true);
            }}
            onError={() => setFullFailed(true)}
            className={cn('absolute inset-0 size-full transition-opacity duration-150', fullLoaded ? 'opacity-100' : 'opacity-0')}
          />
        )}
        {(big === 'loading' || big === 'ready') && (
          <img
            key={`big-${photoId}-${thumbVersion}`}
            src={assetUrl('full', photoId, thumbVersion)}
            alt=""
            draggable={false}
            decoding="async"
            data-testid="viewer-full-size"
            onLoad={() => setBig('ready')}
            onError={() => setBig('failed')}
            className={cn('absolute inset-0 size-full', big === 'ready' ? 'opacity-100' : 'opacity-0')}
          />
        )}

        {showFaces &&
          faces.map((face) => (
            <FaceFrame
              key={face.id}
              face={face}
              selected={face.id === selectedFaceId}
              inert={drawMode || Boolean(pending)}
              naming={namingFaceId === face.id}
              busy={assign.isPending || confirmSuggestion.isPending || rejectSuggestion.isPending}
              onSelect={() => {
                onSelectFace(face.id);
                // ยังไม่มีชื่อที่ยืนยัน → เปิดช่องตั้งชื่อที่กรอบนี้เลย
                setNamingFaceId(face.person ? null : face.id);
              }}
              onNamingChange={(open) => setNamingFaceId(open ? face.id : null)}
              onPick={(choice) => assign.mutate({ faceId: face.id, choice }, { onSuccess: () => setNamingFaceId(null) })}
              onConfirmSuggestion={() => confirmSuggestion.mutate(face, { onSuccess: () => setNamingFaceId(null) })}
              onRejectSuggestion={() => rejectSuggestion.mutate(face)}
            />
          ))}

        {draft && (
          <Popover
            open={Boolean(pending)}
            onOpenChange={(open) => {
              if (!open && !createManual.isPending) setPending(null);
            }}
          >
            <PopoverAnchor asChild>
              <div
                data-testid="face-draft-box"
                className="pointer-events-none absolute rounded-lg border-[2.5px] border-dashed border-white bg-brand/15 shadow-[0_0_0_1.5px_rgba(0,0,0,0.55)]"
                style={{ left: percent(draft.x), top: percent(draft.y), width: percent(draft.w), height: percent(draft.h) }}
              />
            </PopoverAnchor>
            {pending && (
              <PopoverContent side="right" align="start" onPointerDown={(event) => event.stopPropagation()} aria-label="ใบหน้านี้คือใคร">
                <p className="border-b border-line px-3 pt-2.5 pb-2 text-sm font-bold text-ink">ใบหน้านี้คือใคร</p>
                <PersonPicker
                  busy={createManual.isPending}
                  onPick={(choice) =>
                    createManual.mutate(
                      { requestId: requestId.current, bbox: pending, choice },
                      {
                        onSuccess: () => {
                          setPending(null);
                          onDrawModeChange(false);
                        },
                      },
                    )
                  }
                />
              </PopoverContent>
            )}
          </Popover>
        )}
      </div>

      {thumbFailed && !original && (
        <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 text-white/80">
          <CloudOff className="size-10" aria-hidden />
          <p className="text-[15px] font-semibold">แสดงรูปนี้ไม่ได้ในตอนนี้</p>
          <p className="max-w-sm text-center text-sm text-white/65">ไม่พบทั้งไฟล์ต้นฉบับและภาพย่อ ลองเชื่อมต่อโฟลเดอร์ต้นทางแล้วเปิดใหม่ รูปถัดไปยังดูได้ตามปกติ</p>
        </div>
      )}

      {drawMode && !pending && (
        <div role="status" className="pointer-events-none absolute top-3 left-1/2 -translate-x-1/2 rounded-full bg-black/75 px-4 py-1.5 text-[13.5px] font-medium text-white">
          ลากกรอบรอบใบหน้าที่ต้องการ · กด Esc เพื่อยกเลิก
        </div>
      )}

      <div className="pointer-events-none absolute bottom-3 left-3 flex items-center gap-2">
        <span className="rounded-md bg-black/65 px-2 py-1 text-[12.5px] font-medium text-white" data-testid="viewer-resolution">
          {details
            ? original
              ? fullLoaded
                ? details.edit
                  ? `แต่งแล้ว ${formatCount(details.edit.width)} × ${formatCount(details.edit.height)}`
                  : `ต้นฉบับ ${formatCount(details.width)} × ${formatCount(details.height)}`
                : 'กำลังโหลดภาพต้นฉบับ…'
              : 'ภาพย่อ — ภาพต้นฉบับไม่พร้อม'
            : 'กำลังโหลดข้อมูลรูป…'}
        </span>
        {big === 'loading' && (
          <span role="status" className="rounded-md bg-black/65 px-2 py-1 text-[12.5px] font-medium text-white" data-testid="viewer-full-size-status">
            กำลังโหลดภาพเต็มขนาด…
          </span>
        )}
        {big === 'failed' && (
          <span role="status" className="rounded-md bg-black/75 px-2 py-1 text-[12.5px] font-medium text-white" data-testid="viewer-full-size-status">
            โหลดภาพเต็มขนาดไม่ได้ — ที่เห็นขยายจากภาพที่ย่อไว้ ความคมไม่ใช่ของจริง
          </span>
        )}
      </div>
    </div>
  );
});

interface FaceFrameProps {
  face: FaceBox;
  selected: boolean;
  inert: boolean;
  /** ช่องตั้งชื่อของกรอบนี้เปิดอยู่ (เฉพาะใบหน้าที่ยังไม่มีชื่อที่ยืนยัน) */
  naming: boolean;
  busy: boolean;
  onSelect: () => void;
  onNamingChange: (open: boolean) => void;
  onPick: (choice: PersonChoice) => void;
  onConfirmSuggestion: () => void;
  onRejectSuggestion: () => void;
}

/**
 * กรอบใบหน้าบนภาพ มีสามสถานะที่ต่างกันทั้งรูปแบบเส้นและไอคอน (ไม่ใช่สีอย่างเดียว):
 * ยืนยันแล้ว = เส้นทึบ + เครื่องหมายถูกกับชื่อเท่านั้น (ไม่มีคำว่ายืนยันแล้ว — ข้อ 90) · AI เสนอ = เส้นประสีแบรนด์ + ไอคอนตามระดับ · ยังไม่ทราบชื่อ = เส้นประสีขาว + ไอคอนสแกน
 */
function FaceFrame({ face, selected, inert, naming, busy, onSelect, onNamingChange, onPick, onConfirmSuggestion, onRejectSuggestion }: FaceFrameProps) {
  const confirmed = Boolean(face.person);
  const suggestion = confirmed ? null : face.suggestion;
  const label = confirmed ? face.person?.displayName : suggestion ? `${suggestedName(suggestion.level, suggestion.person.displayName)} · ${suggestion.level === 'close' ? 'AI จับคู่ให้' : 'ควรตรวจสอบ'}` : 'ยังไม่ทราบชื่อ';
  const frame = (
    <button
      type="button"
      data-testid="face-box"
      data-face-id={face.id}
      data-face-state={confirmed ? 'confirmed' : suggestion ? 'suggested' : 'unknown'}
      tabIndex={inert ? -1 : 0}
      aria-label={
        confirmed
          ? `ใบหน้าของ ${face.person?.displayName} ยืนยันแล้ว`
          : suggestion
            ? `ใบหน้าที่ AI จับคู่ว่า${suggestion.level === 'close' ? 'เป็น' : 'อาจเป็น'} ${suggestion.person.displayName} ยังไม่ได้ยืนยัน กดเพื่อยืนยันหรือตั้งชื่อ`
            : 'ใบหน้าที่ยังไม่ทราบชื่อ กดเพื่อตั้งชื่อ'
      }
      aria-pressed={selected}
      onPointerDown={(event) => event.stopPropagation()}
      onClick={(event) => {
        event.stopPropagation();
        onSelect();
      }}
      className={cn(
        'absolute rounded-lg',
        inert && 'pointer-events-none',
        confirmed ? 'border-[3px] border-brand' : suggestion ? 'border-[2.5px] border-dashed border-brand' : 'border-[2.5px] border-dashed border-white',
        'shadow-[0_0_0_1.5px_rgba(0,0,0,0.5)]',
        selected && 'ring-4 ring-white/80',
      )}
      style={{ left: percent(face.bbox.x), top: percent(face.bbox.y), width: percent(face.bbox.w), height: percent(face.bbox.h) }}
    >
      <span
        className={cn(
          'absolute top-full left-1/2 mt-1.5 inline-flex max-w-[260px] -translate-x-1/2 items-center gap-1 rounded-full px-2.5 py-0.5 text-[12.5px] font-semibold whitespace-nowrap shadow-raised',
          confirmed ? 'bg-action text-on-action' : 'bg-white text-[#20242b]',
        )}
      >
        {confirmed ? (
          <CircleCheck className="size-3.5 shrink-0" aria-hidden />
        ) : suggestion ? (
          suggestion.level === 'close' ? (
            <Sparkles className="size-3.5 shrink-0 text-[#b54708]" aria-hidden />
          ) : (
            <CircleHelp className="size-3.5 shrink-0 text-[#b54708]" aria-hidden />
          )
        ) : (
          <ScanFace className="size-3.5 shrink-0" aria-hidden />
        )}
        <span className="truncate">{label}</span>
      </span>
    </button>
  );
  if (confirmed) return frame;
  return (
    <Popover open={naming && !inert} onOpenChange={onNamingChange}>
      <PopoverAnchor asChild>{frame}</PopoverAnchor>
      <PopoverContent side="right" align="start" onPointerDown={(event) => event.stopPropagation()} aria-label="ใบหน้านี้คือใคร" data-testid="face-name-popover">
        <p className="border-b border-line px-3 pt-2.5 pb-2 text-sm font-bold text-ink">ใบหน้านี้คือใคร</p>
        {suggestion && (
          <div className="border-b border-line px-3 py-2.5">
            <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[13.5px] text-ink">
              <span>
                AI เสนอ: <span className="font-bold">{suggestion.person.displayName}</span>
              </span>
              <LevelBadge level={suggestion.level} />
            </p>
            <div className="mt-2 flex gap-2">
              <Button size="sm" variant="primary" icon={<CircleCheck className="size-3.5" aria-hidden />} disabled={busy} onClick={onConfirmSuggestion} data-testid="face-suggestion-yes">
                ใช่ {suggestion.person.displayName}
              </Button>
              <Button size="sm" variant="danger" icon={<X className="size-3.5" aria-hidden />} disabled={busy} onClick={onRejectSuggestion} data-testid="face-suggestion-no">
                ไม่ใช่
              </Button>
            </div>
          </div>
        )}
        <PersonPicker busy={busy} excludeIds={suggestion ? [suggestion.person.id] : []} onPick={onPick} placeholder={suggestion ? 'เป็นคนอื่น — พิมพ์ชื่อเพื่อค้นหาหรือสร้าง' : undefined} />
      </PopoverContent>
    </Popover>
  );
}
