import { useCallback, useEffect, useRef, useState } from 'react';
import { renderPreview } from '@/lib/ipc/client';
import type { PreviewRequest } from '@/lib/ipc/types';

/**
 * ภาพตัวอย่างที่อยู่นอกภาพหลัก: ภาพก่อนปรับของเส้นเทียบ (DECISIONS ข้อ 94) และภาพย่อของทุกฟิลเตอร์ (ข้อ 97) —
 * วาดเฉพาะเมื่อคำขอเปลี่ยน ลากแถบแล้วภาพที่ไม่เกี่ยวไม่ต้องวาดใหม่ · ค้างได้ครั้งละหนึ่งคำขอ คำขอล่าสุดแทนที่รออยู่ ·
 * คืนภาพล่าสุดกับคำขอของมัน ผู้ใช้เทียบเองว่ายังเป็นของกรอบนี้ไหม · มี `looks` = ภาพละหนึ่งแบบตามลำดับ
 */
export function usePreviewImages(wanted: PreviewRequest | null) {
  const [drawn, setDrawn] = useState<{ req: PreviewRequest; images: ImageData[] } | null>(null);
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
      const bytes = await renderPreview(req);
      const size = req.width * req.height * 4;
      const images = Array.from({ length: bytes.byteLength / size }, (_, i) => new ImageData(new Uint8ClampedArray(bytes, i * size, size), req.width, req.height));
      if (alive.current) setDrawn({ req, images });
    } catch {
      // เปิดไฟล์ไม่ได้: ภาพหลัก (คำขอเดียวกันที่ไฟล์เดียวกัน) แจ้งเหตุอยู่แล้ว ภาพเหล่านี้แค่ไม่ขึ้น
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
