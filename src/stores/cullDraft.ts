import { create } from 'zustand';
import type { Id } from '@/lib/ipc/types';

/** งานคัดที่ค้างไว้ในหน้าต่าง "AI ช่วยคัด" ของกิจกรรมหนึ่ง */
export interface CullDraft {
  /** รูปที่กดเปลี่ยนเอง (จริง = เก็บ) */
  changes: ReadonlyMap<Id, boolean>;
  /** รูปในชุดที่ดูอยู่ (มุมมองเทียบรูปใหญ่) */
  at: Id | null;
}

/** ค่าว่างตัวเดียวกันเสมอ — กิจกรรมที่ยังไม่มีอะไรค้างต้องไม่ทำให้วาดใหม่ */
export const NO_CULL_DRAFT: CullDraft = { changes: new Map(), at: null };

interface CullDraftState {
  drafts: Readonly<Record<Id, CullDraft>>;
  update: (eventId: Id, patch: Partial<CullDraft>) => void;
  /** ใช้ผลแล้ว: ไม่มีอะไรค้าง */
  clear: (eventId: Id) => void;
  /** ผู้ใช้คัดรูปเหล่านี้เองจากที่อื่นหลังจากนั้น (null = ไม่รู้ว่ารูปไหนบ้าง): ที่ทำทีหลังชนะ ของที่ค้างไว้ต้องไม่ไปทับ */
  forget: (photoIds: readonly Id[] | null) => void;
}

/** ปิดหน้าต่างคัดกลางคันแล้วเปิดใหม่ ทำต่อจากเดิมได้ — อยู่ในหน่วยความจำจนปิดแอป ยังไม่มีผลกับรูปจนกว่าจะกด "ใช้ผลการคัดนี้" */
export const useCullDraft = create<CullDraftState>((set) => ({
  drafts: {},
  update: (eventId, patch) => set((s) => ({ drafts: { ...s.drafts, [eventId]: { ...(s.drafts[eventId] ?? NO_CULL_DRAFT), ...patch } } })),
  clear: (eventId) =>
    set((s) => {
      const { [eventId]: _done, ...drafts } = s.drafts;
      return { drafts };
    }),
  forget: (photoIds) =>
    set((s) => {
      const out = new Set(photoIds);
      const drafts = Object.fromEntries(
        Object.entries(s.drafts).map(([eventId, draft]) => [eventId, { ...draft, changes: new Map(photoIds ? [...draft.changes].filter(([id]) => !out.has(id)) : []) }]),
      );
      return { drafts };
    }),
}));
