import { useCallback, useEffect, useRef, useState } from 'react';
import { renderPreview } from '@/lib/ipc/client';
import type { PreviewRequest } from '@/lib/ipc/types';

/**
 * ภาพก่อนปรับสำหรับเส้นเทียบ (DECISIONS ข้อ 94): วาดเฉพาะเมื่อรูป กรอบ หรือขนาดเปลี่ยน — ลากแถบแสงสีแล้วฝั่งนี้ไม่ต้องวาดใหม่ ·
 * ค้างได้ครั้งละหนึ่งคำขอ คำขอล่าสุดแทนที่รออยู่ · คืนภาพล่าสุดกับคำขอของมัน ผู้ใช้เทียบเองว่ายังเป็นของกรอบนี้ไหม
 */
export function useBeforeImage(wanted: PreviewRequest | null) {
  const [drawn, setDrawn] = useState<{ req: PreviewRequest; image: ImageData } | null>(null);
  const busy = useRef(false);
  const pending = useRef<PreviewRequest | null>(null);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  const send = useCallback(async (req: PreviewRequest) => {
    busy.current = true;
    try {
      const pixels = new Uint8ClampedArray(await renderPreview(req));
      if (alive.current) setDrawn({ req, image: new ImageData(pixels, req.width, req.height) });
    } catch {
      // เปิดไฟล์ไม่ได้: ภาพที่แต่ง (คำขอเดียวกันที่ไฟล์เดียวกัน) แจ้งเหตุอยู่แล้ว ฝั่งก่อนปรับแค่ไม่ขึ้น
    } finally {
      busy.current = false;
      const next = pending.current;
      pending.current = null;
      if (next && alive.current) void send(next);
    }
  }, []);
  useEffect(() => {
    if (!wanted) pending.current = null;
    else if (busy.current) pending.current = wanted;
    else void send(wanted);
  }, [wanted, send]);
  return drawn;
}
