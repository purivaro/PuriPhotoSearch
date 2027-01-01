import { useCallback, useEffect, useRef, useState, type RefObject } from 'react';
import { actualZoom, clampPan, clampZoom, imageRect, maxZoom, zoomAround, type Point, type Size } from './geometry';

interface Options {
  /** พื้นที่วางภาพ (พิกัดของตัวชี้คิดจากมุมซ้ายบนของช่องนี้) */
  area: RefObject<HTMLDivElement | null>;
  /** ขนาดของพื้นที่ที่ภาพพอดี และระยะจากขอบของ `area` */
  container: Size;
  pad: Point;
  /** กว้าง ÷ สูง ของภาพที่แสดง */
  aspect: number;
  /** ขนาดเต็มของภาพที่จะบันทึก (พิกเซล) — 100% = หนึ่งพิกเซลของไฟล์ต่อหนึ่งพิกเซลของจอ */
  pixels: Size;
  dpr: number;
  /** ตอนเปิด "ตัดและหมุน" แสดงทั้งภาพเสมอ (พับแล้วยังขยายเท่าเดิม) */
  enabled: boolean;
  /** มีเครื่องมือที่ใช้การลากหรือคลิกบนภาพอยู่: ลากเปล่า ๆ เป็นของเครื่องมือ กด Space ค้างจึงเลื่อนภาพ */
  toolActive: boolean;
  /** กำลังใช้แปรง: ล้อเมาส์ขยาย/ย่อแปรง (คูณด้วยค่านี้) แบบ Lightroom · null = ล้อขยายภาพ */
  onBrushWheel: ((factor: number) => void) | null;
}

/** ล้อหยุดนานเท่านี้ (ms) = กลิ้งครั้งใหม่ */
const WHEEL_REST_MS = 180;

/** ขยายภาพในหน้าแต่งภาพ (DECISIONS ข้อ 76) — ล้อเมาส์/หยิก · ⌘ + − · 0 Z · ดับเบิลคลิก · ลากเลื่อน · ใช้แปรงอยู่ = ⌘ + ล้อ */
export function useEditorZoom({ area, container, pad, aspect, pixels, dpr, enabled, toolActive, onBrushWheel }: Options) {
  const [view, setView] = useState<{ zoom: number | 'actual'; pan: Point }>({ zoom: 1, pan: { x: 0, y: 0 } });
  const [panning, setPanning] = useState(false);
  const [space, setSpace] = useState(false);

  const image = { w: aspect, h: 1 };
  const actual = actualZoom(container, image, pixels, dpr);
  const max = maxZoom(actual);
  const canActual = actual !== null && actual > 1.001;
  const zoom = !enabled ? 1 : view.zoom === 'actual' ? (canActual ? actual : 1) : clampZoom(view.zoom, max);
  // หน้าต่างหรือกรอบตัดเปลี่ยนขนาดแล้ว ระยะเลื่อนเดิมอาจเลยขอบภาพ
  const pan = clampPan(container, image, zoom, view.pan);
  const box = imageRect(container, image, zoom, pan);
  const rect = { ...box, x: box.x + pad.x, y: box.y + pad.y };
  const zoomed = zoom > 1.001;
  const atActual = canActual && Math.abs(zoom - actual) <= actual * 0.005;

  const latest = { container, pad, image, actual, canActual, atActual, max, zoom, pan, enabled, zoomed, toolActive, space, onBrushWheel };
  const now = useRef(latest);
  now.current = latest;
  /** ตำแหน่งตัวชี้บน `area` · null = อยู่นอกภาพ */
  const hover = useRef<Point | null>(null);
  /** เมาส์กดค้างบนภาพ: ไม่ขยายกลางเส้นที่กำลังลาก (จุดที่เก็บไว้เป็นพิกัดของขนาดเดิม) */
  const pressed = useRef(false);

  const zoomTo = useCallback((next: number, focus?: Point | null) => {
    const v = now.current;
    if (!v.enabled || pressed.current) return;
    const point = focus ? { x: focus.x - v.pad.x, y: focus.y - v.pad.y } : { x: v.container.w / 2, y: v.container.h / 2 };
    setView(zoomAround(v.container, v.image, v.zoom, v.pan, next, point, v.max));
  }, []);
  const zoomBy = useCallback((factor: number) => zoomTo(now.current.zoom * factor), [zoomTo]);
  const fit = useCallback(() => {
    if (!pressed.current) setView({ zoom: 1, pan: { x: 0, y: 0 } });
  }, []);
  /** 100% ↔ พอดีหน้าต่าง · ขยายอยู่แต่ไม่ใช่ 100% = ไป 100% */
  const toggleActual = useCallback(
    (focus?: Point | null) => {
      const v = now.current;
      if (v.atActual || !v.canActual) return fit();
      if (!v.enabled || pressed.current) return;
      const point = focus ?? hover.current;
      const at = point ? { x: point.x - v.pad.x, y: point.y - v.pad.y } : { x: v.container.w / 2, y: v.container.h / 2 };
      setView({ zoom: 'actual', pan: zoomAround(v.container, v.image, v.zoom, v.pan, v.actual!, at, v.max).pan });
    },
    [fit],
  );

  const at = (event: { clientX: number; clientY: number }): Point => {
    const r = area.current?.getBoundingClientRect();
    return { x: event.clientX - (r?.left ?? 0), y: event.clientY - (r?.top ?? 0) };
  };

  // wheel ต้องเป็น listener แบบ non-passive จึงจะกันหน้าเลื่อนได้
  useEffect(() => {
    const el = area.current;
    if (!el) return;
    let zoomedAt = -Infinity;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const v = now.current;
      // ปล่อย ⌘ แล้วล้อยังไหลต่อ = ยังเป็นการขยายภาพครั้งเดิม ไม่เปลี่ยนเป็นขยายแปรงกลางคัน
      const zooming = !v.onBrushWheel || event.metaKey || event.ctrlKey || v.space || event.timeStamp - zoomedAt < WHEEL_REST_MS;
      if (!zooming) {
        if (!pressed.current) v.onBrushWheel?.(Math.exp(-event.deltaY * 0.002));
        return;
      }
      zoomedAt = event.timeStamp;
      // หยิกบนแทร็กแพดมาเป็นล้อที่มี ctrlKey ทีละน้อย
      const pinch = event.ctrlKey && Math.abs(event.deltaY) < 50;
      const r = el.getBoundingClientRect();
      zoomTo(v.zoom * Math.exp(-event.deltaY * (pinch ? 0.012 : 0.0022)), { x: event.clientX - r.left, y: event.clientY - r.top });
    };
    // capture: เครื่องมือบนภาพหยุดเหตุการณ์ของตัวเองไว้
    const down = () => (pressed.current = true);
    const up = () => (pressed.current = false);
    const ends = ['pointerup', 'pointercancel', 'blur'] as const;
    el.addEventListener('wheel', onWheel, { passive: false });
    el.addEventListener('pointerdown', down, true);
    ends.forEach((name) => window.addEventListener(name, up, true));
    return () => {
      el.removeEventListener('wheel', onWheel);
      el.removeEventListener('pointerdown', down, true);
      ends.forEach((name) => window.removeEventListener(name, up, true));
    };
  }, [area, zoomTo]);

  /** กด Space ค้างขณะชี้ที่ภาพ = เลื่อนภาพได้แม้ใช้เครื่องมืออยู่ · คืน true เมื่อรับแป้นนี้แล้ว
   * (ใช้เครื่องมืออยู่ รับแม้ยังไม่ได้ขยาย: โฟกัสค้างที่ปุ่มของเครื่องมือ Space จะไปกดปุ่มนั้นซ้ำ เครื่องมือเลิกเอง) */
  const holdSpace = useCallback((down: boolean) => {
    if (!down) {
      setSpace(false);
      return false;
    }
    if (!hover.current || !(now.current.zoomed || now.current.toolActive)) return false;
    if (!pressed.current) setSpace(true);
    return true;
  }, []);
  useEffect(() => {
    const drop = () => setSpace(false);
    window.addEventListener('blur', drop);
    return () => window.removeEventListener('blur', drop);
  }, []);

  const start = useRef<{ pointer: Point; pan: Point } | null>(null);
  const handlers = {
    onPointerDown: (event: React.PointerEvent<HTMLDivElement>) => {
      if (event.button !== 0 || !zoomed || (toolActive && !space)) return;
      event.currentTarget.setPointerCapture(event.pointerId);
      start.current = { pointer: at(event), pan };
      setPanning(true);
    },
    onPointerMove: (event: React.PointerEvent<HTMLDivElement>) => {
      const point = at(event);
      hover.current = point;
      const from = start.current;
      if (from) setView((v) => ({ ...v, pan: clampPan(container, image, zoom, { x: from.pan.x + point.x - from.pointer.x, y: from.pan.y + point.y - from.pointer.y }) }));
    },
    onPointerUp: () => {
      start.current = null;
      setPanning(false);
    },
    onPointerCancel: () => {
      start.current = null;
      setPanning(false);
    },
    onPointerLeave: () => {
      hover.current = null;
    },
    onDoubleClick: (event: React.MouseEvent<HTMLDivElement>) => {
      // จุดจับของ Mask เป็นปุ่ม: คลิกซ้ำที่จุดจับไม่ใช่การขยาย
      if (!toolActive && !(event.target as Element).closest('button')) toggleActual(at(event));
    },
  };

  return { rect, zoom, zoomed, actual, atActual, canActual, canZoomIn: zoom < max - 0.001, zoomBy, fit, toggleActual, holdSpace, space: space && zoomed, panning, handlers };
}
