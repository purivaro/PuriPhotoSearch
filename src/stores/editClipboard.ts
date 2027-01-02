import { create } from 'zustand';
import type { EditSettings } from '@/lib/ipc/types';

/** การแต่งของรูปหนึ่งที่จะวางให้รูปอื่น · start = ค่าที่รูปนั้นเริ่มต้น (ไฟล์ RAW หรือค่าจาก Lightroom ของคู่ RAW) ซึ่งไม่นับว่าแต่ง · null = ภาพเดิม */
export interface EditSource {
  settings: EditSettings;
  filename: string;
  start: EditSettings | null;
}

/** การแต่งที่คัดลอกไว้ (อยู่จนปิดแอป) — วางให้รูปอื่นได้แบบ Lightroom */
interface EditClipboard {
  copied: EditSource | null;
  copy: (source: EditSource) => void;
}

export const useEditClipboard = create<EditClipboard>((set) => ({
  copied: null,
  copy: (copied) => set({ copied }),
}));
