import { useCallback, useEffect, useRef, useState } from 'react';
import { errorMessage } from '@/lib/format';
import { renderLoupe } from '@/lib/ipc/client';
import type { EditSettings, LoupeImage, LoupeRequest, PreviewSource } from '@/lib/ipc/types';
import { releaseFull } from './Loupe';
import type { Rect, Size } from './geometry';

/** ด้านยาวสุดที่ Rust วาดให้ (`MAX_CANVAS` ของ `crates/core/src/preview.rs`) */
const MAX_SIDE = 8192;
/** ส่วนที่เห็นใหญ่กว่านี้ใช้ภาพตัวอย่างต่อ: ไฟล์ใหญ่ที่เพิ่งขยายนิดเดียว ภาพตัวอย่างละเอียดเกือบพออยู่แล้ว ไม่คุ้มส่งข้อมูลหลายสิบ MB */
const MAX_PIXELS = 20_000_000;
/** หยุดปรับ/หยุดเลื่อนนานเท่านี้แล้วจึงวาด: ระหว่างลากใช้ภาพตัวอย่างซึ่งเร็วกว่า */
const SETTLE_MS = 180;
const SLOW_MS = 400;

interface Drawn {
  image: LoupeImage;
  of: object;
}

interface Options {
  photoId: string;
  sourceKind: PreviewSource;
  settings: EditSettings;
  before: boolean;
  /** เปลี่ยนเมื่อภาพน้ำหนักของ Mask หรือภาพที่ลบเพิ่งพร้อม */
  token: number;
  /** ส่วนที่เห็นของภาพ (สัดส่วน) · null = ไม่ต้องใช้ภาพเต็มขนาด (ภาพตัวอย่างละเอียดพอแล้ว) */
  part: Rect | null;
  /** ขนาดเต็มของภาพที่จะบันทึก */
  full: Size;
}

/**
 * ภาพเต็มขนาดเฉพาะส่วนที่เห็น เมื่อขยายเกินความละเอียดของภาพตัวอย่าง (DECISIONS ข้อ 76) — ภาพเดียวกับช่อง "ดูที่ 100%"
 * (ข้อ 49): พิกเซลของไฟล์ที่จะบันทึก · คืนเฉพาะภาพที่เป็นของค่าปัจจุบัน ค่าเปลี่ยนแล้วไม่ใช้ภาพเก่า
 */
export function useFullView({ photoId, sourceKind, settings, before, token, part, full }: Options) {
  const [drawn, setDrawn] = useState<Drawn | null>(null);
  const [status, setStatus] = useState<'idle' | 'drawing' | 'failed'>('idle');
  const [problem, setProblem] = useState<string | null>(null);
  // ของค่าชุดนี้: เทียบตัวตนของ object (ค่าที่แต่งเป็น object ใหม่ทุกครั้งที่เปลี่ยน)
  const [of, setOf] = useState({ photoId, sourceKind, settings, before, token });
  if (of.photoId !== photoId || of.sourceKind !== sourceKind || of.settings !== settings || of.before !== before || of.token !== token) {
    setOf({ photoId, sourceKind, settings, before, token });
  }

  const busy = useRef(false);
  const pending = useRef<{ req: LoupeRequest; of: object } | null>(null);
  const alive = useRef(true);
  const opened = useRef(false);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      pending.current = null;
      // คืนหน่วยความจำของภาพเต็มขนาดเมื่อออกจากรูปนี้
      if (opened.current && !busy.current) releaseFull(photoId);
    };
  }, [photoId]);

  const send = useCallback(async (req: LoupeRequest, made: object) => {
    busy.current = true;
    opened.current = true;
    const slow = window.setTimeout(() => alive.current && setStatus('drawing'), SLOW_MS);
    try {
      const image = await renderLoupe(req);
      if (alive.current) {
        setDrawn({ image, of: made });
        setStatus('idle');
      }
    } catch (e) {
      if (alive.current) {
        setProblem(errorMessage(e));
        setStatus('failed');
      }
    } finally {
      window.clearTimeout(slow);
      busy.current = false;
      const next = pending.current;
      pending.current = null;
      if (!alive.current) releaseFull(req.photoId);
      else if (next) void send(next.req, next.of);
    }
  }, []);

  const width = part ? Math.min(Math.ceil(part.w * full.w), full.w) : 0;
  const height = part ? Math.min(Math.ceil(part.h * full.h), full.h) : 0;
  const wanted = part !== null && width > 0 && height > 0 && Math.max(width, height) <= MAX_SIDE && width * height <= MAX_PIXELS;
  const x = part ? part.x + part.w / 2 : 0;
  const y = part ? part.y + part.h / 2 : 0;
  useEffect(() => {
    if (!wanted) return;
    const req: LoupeRequest = { photoId: of.photoId, source: of.sourceKind, settings: of.settings, x, y, width, height, adjust: !of.before };
    const timer = window.setTimeout(() => {
      if (busy.current) pending.current = { req, of };
      else void send(req, of);
    }, SETTLE_MS);
    return () => {
      window.clearTimeout(timer);
      pending.current = null;
    };
  }, [wanted, of, x, y, width, height, send]);

  const image = wanted && drawn?.of === of ? drawn.image : null;
  return { image, drawing: wanted && status === 'drawing', problem: wanted && status === 'failed' ? problem : null };
}
