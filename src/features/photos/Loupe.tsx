import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { ChevronDown, Crosshair } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { Spinner } from '@/components/ui/Feedback';
import { Tabs } from '@/components/ui/Form';
import { cn } from '@/lib/cn';
import { useRemembered } from '@/lib/useRemembered';
import { errorMessage } from '@/lib/format';
import { call, renderLoupe } from '@/lib/ipc/client';
import type { EditSettings, LoupeRequest, PreviewSource } from '@/lib/ipc/types';

/** ความสูงของช่อง (px ของหน้าจอ) */
const BOX_HEIGHT = 184;
/** เปิดช่องไว้แล้วไปรูปถัดไป = เปิดต่อ (จำเฉพาะระหว่างที่แอปเปิดอยู่) */
let rememberedOpen = false;

type Zoom = '1' | '2';

interface Shown {
  width: number;
  height: number;
  x: number;
  y: number;
  fullWidth: number;
  fullHeight: number;
  /** พิกเซลของภาพต่อ 1 px ของหน้าจอ */
  perCss: number;
}

interface LoupeProps {
  photoId: string;
  sourceKind: PreviewSource;
  settings: EditSettings;
  /** กดค้างดูภาพก่อนปรับ */
  before: boolean;
  /** ภาพตัวอย่างหลักขึ้นแล้ว */
  ready: boolean;
  /** จุดกลางของช่อง (สัดส่วนของภาพที่ตัดแล้ว) */
  point: { x: number; y: number };
  onPoint: (point: { x: number; y: number }) => void;
  /** กำลังรอให้คลิกจุดบนภาพใหญ่ */
  picking: boolean;
  onPicking: (picking: boolean) => void;
  /** เปลี่ยนเมื่อภาพน้ำหนักของ Mask เพิ่งพร้อม (วาดใหม่ให้เห็นผล) */
  token: number;
}

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));

/** คืนหน่วยความจำของภาพเต็มขนาดของรูปนี้ (ไม่สำเร็จ = ไม่กระทบการใช้งาน แต่จดไว้ให้เห็น) */
export function releaseFull(photoId: string) {
  void call('close_loupe', { photoId }).catch((e: unknown) => console.warn('close_loupe', e));
}

/**
 * ช่องขยาย 100% (DECISIONS ข้อ 49): ส่วนเล็ก ๆ ของภาพเต็มขนาด พิกเซลต่อพิกเซล วาดด้วยสูตรเดียวกับไฟล์ที่ส่งออก —
 * ใช้ดูผลของความคมและลดนอยส์ ซึ่งภาพตัวอย่างที่ย่ออยู่แสดงไม่ได้ · ลากในช่องเพื่อเลื่อน หรือคลิกเลือกจุดบนภาพใหญ่
 */
export function Loupe({ photoId, sourceKind, settings, before, ready, point, onPoint, picking, onPicking, token }: LoupeProps) {
  const [open, setOpen] = useState(rememberedOpen);
  const [zoom, setZoom] = useRemembered<Zoom>('editor.loupeZoom', '1', (v) => v === '1' || v === '2');
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [width, setWidth] = useState(0);
  const [state, setState] = useState<'loading' | 'ready' | 'failed'>('loading');
  const [problem, setProblem] = useState<string | null>(null);
  const [shown, setShown] = useState<Shown | null>(null);
  // คำขอที่นานเกินครู่หนึ่ง (การแต่งที่ต้องวาดทั้งภาพ): บอกว่ากำลังวาด
  const [slow, setSlow] = useState(false);

  useLayoutEffect(() => {
    const el = box.current;
    if (!open || !el) return;
    const measure = () => setWidth(el.clientWidth);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [open]);

  // ค้างได้ครั้งละหนึ่งคำขอ ค่าล่าสุดแทนค่าที่ยังไม่ได้ส่ง (แบบเดียวกับภาพตัวอย่างหลัก)
  const busy = useRef(false);
  const pending = useRef<{ req: LoupeRequest; perCss: number } | null>(null);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  // ปิดช่อง (หรือออกจากหน้าแต่งภาพ) = คืนหน่วยความจำของภาพเต็มขนาด และไม่ส่งคำขอที่ค้างอยู่
  const showing = useRef(open);
  useEffect(() => {
    showing.current = open;
    if (!open) return;
    return () => {
      showing.current = false;
      pending.current = null;
      releaseFull(photoId);
    };
  }, [open, photoId]);
  const send = useCallback(async (req: LoupeRequest, perCss: number) => {
    busy.current = true;
    const timer = window.setTimeout(() => alive.current && setSlow(true), 350);
    try {
      const image = await renderLoupe(req);
      const el = canvas.current;
      if (alive.current && el) {
        el.width = image.width;
        el.height = image.height;
        el.getContext('2d')?.putImageData(new ImageData(image.pixels, image.width, image.height), 0, 0);
        setShown({ width: image.width, height: image.height, x: image.x, y: image.y, fullWidth: image.fullWidth, fullHeight: image.fullHeight, perCss });
        setState('ready');
      }
    } catch (e) {
      // ภาพแรกเปิดไม่ได้ = แจ้ง · หลังจากนั้นคงภาพเดิมไว้ (คำขอถัดไปมักใช้ได้)
      if (alive.current) {
        setProblem(errorMessage(e));
        setState((s) => (s === 'ready' ? s : 'failed'));
      }
    } finally {
      window.clearTimeout(timer);
      if (alive.current) setSlow(false);
      busy.current = false;
      const next = pending.current;
      pending.current = null;
      if (alive.current && showing.current) {
        if (next) void send(next.req, next.perCss);
      } else {
        // ช่องปิดไประหว่างรอ: คำขอนี้อาจไปถึงหลังคำสั่งปิด แล้วเปิดภาพเต็มขนาดค้างไว้ — สั่งคืนอีกครั้ง
        releaseFull(req.photoId);
      }
    }
  }, []);
  useEffect(() => {
    if (!open || !ready || width === 0) return;
    // 100% = หนึ่งพิกเซลของภาพต่อหนึ่งพิกเซลของจอ (จอ Retina: 2 พิกเซลของจอต่อ 1 px)
    const perCss = (window.devicePixelRatio || 1) / Number(zoom);
    const req: LoupeRequest = {
      photoId,
      source: sourceKind,
      settings,
      x: point.x,
      y: point.y,
      width: Math.max(1, Math.round(width * perCss)),
      height: Math.max(1, Math.round(BOX_HEIGHT * perCss)),
      adjust: !before,
    };
    if (busy.current) pending.current = { req, perCss };
    else void send(req, perCss);
    // token: ภาพน้ำหนักของ Mask เพิ่งพร้อม — คำขอเดิมแต่ภาพที่ได้ต่างจากเดิม
  }, [open, ready, width, zoom, photoId, sourceKind, settings, point.x, point.y, before, send, token]);

  // ลากในช่อง = เลื่อนภาพตามมือ · เริ่มจากจุดกลางที่แสดงอยู่จริง (ชิดขอบแล้วจุดที่ขอกับที่แสดงต่างกัน)
  const drag = useRef<{ x: number; y: number; cx: number; cy: number } | null>(null);
  const centre = (s: Shown) => ({ cx: (s.x + s.width / 2) / s.fullWidth, cy: (s.y + s.height / 2) / s.fullHeight });
  const onPointerDown = (event: React.PointerEvent) => {
    if (!shown) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { x: event.clientX, y: event.clientY, ...centre(shown) };
  };
  const onPointerMove = (event: React.PointerEvent) => {
    const d = drag.current;
    if (!d || !shown) return;
    onPoint({
      x: clamp01(d.cx - ((event.clientX - d.x) * shown.perCss) / shown.fullWidth),
      y: clamp01(d.cy - ((event.clientY - d.y) * shown.perCss) / shown.fullHeight),
    });
  };
  const onPointerEnd = () => {
    drag.current = null;
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    const step: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
    const move = step[event.key];
    if (!move || !shown) return;
    event.preventDefault();
    const { cx, cy } = centre(shown);
    // ครั้งละหนึ่งในสี่ของช่อง
    onPoint({ x: clamp01(cx + (move[0] * shown.width) / 4 / shown.fullWidth), y: clamp01(cy + (move[1] * shown.height) / 4 / shown.fullHeight) });
  };

  const toggle = () => {
    rememberedOpen = !open;
    if (open) {
      onPicking(false);
      setState('loading');
      setShown(null);
    }
    setOpen(!open);
  };

  return (
    <section className="rounded-xl border border-line" data-testid="editor-loupe">
      <button
        type="button"
        aria-expanded={open}
        onClick={toggle}
        className="flex min-h-10 w-full items-center gap-1.5 rounded-xl px-3 text-left text-sm font-semibold text-ink"
        data-testid="editor-loupe-toggle"
      >
        <ChevronDown className={cn('size-4 text-muted transition-transform', !open && '-rotate-90')} aria-hidden />
        ดูที่ 100%
        {!open && <span className="ml-auto text-[12.5px] font-normal text-muted">ดูความคมและนอยส์ของไฟล์จริง</span>}
      </button>
      {open && (
        <div className="space-y-2.5 border-t border-line px-3 pt-3 pb-3.5">
          <div
            ref={box}
            role="img"
            aria-label="ส่วนของภาพที่ขนาด 100% — ลากหรือกดลูกศรเพื่อเลื่อน"
            tabIndex={0}
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={onPointerEnd}
            onPointerCancel={onPointerEnd}
            onKeyDown={onKeyDown}
            className={cn(
              'relative flex touch-none items-center justify-center overflow-hidden rounded-lg bg-viewer outline-none focus-visible:ring-2 focus-visible:ring-action',
              state === 'ready' && 'cursor-grab active:cursor-grabbing',
            )}
            style={{ height: BOX_HEIGHT }}
            data-testid="editor-loupe-box"
          >
            <canvas
              ref={canvas}
              className={cn('shrink-0', state !== 'ready' && 'invisible')}
              style={shown ? { width: shown.width / shown.perCss, height: shown.height / shown.perCss, imageRendering: shown.perCss < (window.devicePixelRatio || 1) ? 'pixelated' : 'auto' } : undefined}
              data-testid="editor-loupe-canvas"
            />
            {state !== 'ready' && (
              <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 px-4 text-center text-[13px] text-white/80">
                {state === 'failed' ? (
                  <p data-testid="editor-loupe-failed">
                    เปิดภาพขนาดเต็มไม่ได้ ตรวจว่าไดรฟ์ของไฟล์ต้นฉบับต่ออยู่
                    {problem && <span className="mt-1 block text-[12.5px] text-white/60">{problem}</span>}
                  </p>
                ) : (
                  <>
                    <Spinner className="size-5" />
                    <p>กำลังเปิดภาพขนาดเต็ม…</p>
                  </>
                )}
              </div>
            )}
            {state === 'ready' && slow && (
              <span className="pointer-events-none absolute top-1.5 right-1.5 flex items-center gap-1 rounded-full bg-black/70 px-2 py-0.5 text-[12px] font-semibold text-white" data-testid="editor-loupe-working">
                <Spinner className="size-3" /> กำลังวาด…
              </span>
            )}
            {state === 'ready' && before && (
              <span className="pointer-events-none absolute top-1.5 left-1/2 -translate-x-1/2 rounded-full bg-black/70 px-2.5 py-0.5 text-[12px] font-semibold text-white">ภาพก่อนปรับ</span>
            )}
          </div>
          <div className="flex items-center gap-1.5">
            <Button
              size="sm"
              variant={picking ? 'primary' : 'ghost'}
              icon={<Crosshair className="size-4" aria-hidden />}
              disabled={state !== 'ready'}
              onClick={() => onPicking(!picking)}
              aria-pressed={picking}
              aria-label="เลือกจุดบนภาพที่จะดูที่ 100%"
              className="min-w-0 flex-1"
              data-testid="editor-loupe-pick"
            >
              {picking ? 'คลิกบนภาพ' : 'เลือกจุด'}
            </Button>
            <Tabs<Zoom>
              variant="pill"
              label="ระดับการขยาย"
              value={zoom}
              onChange={setZoom}
              items={[
                { value: '1', label: '100%' },
                { value: '2', label: '200%' },
              ]}
              testId="editor-loupe-zoom"
            />
          </div>
          <p className="text-[12.5px] text-muted">ลากในช่องเพื่อเลื่อน · ภาพในช่องคือภาพเดียวกับไฟล์ที่ส่งออกขนาดเต็ม</p>
        </div>
      )}
    </section>
  );
}
