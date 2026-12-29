import type { CullDecision, Id } from '@/lib/ipc/types';

/** กดที่รูป: สลับเก็บ/ไม่เอา — กลับมาตรงกับที่ AI เสนอ (`ai`) = ไม่นับว่าเปลี่ยนเอง */
export function toggled(changes: ReadonlyMap<Id, boolean>, id: Id, ai: boolean): ReadonlyMap<Id, boolean> {
  const next = new Map(changes);
  const keep = !(changes.get(id) ?? ai);
  if (keep === ai) next.delete(id);
  else next.set(id, keep);
  return next;
}

/** จำนวนที่เก็บหลังรวมรูปที่กดเปลี่ยนเอง และจำนวนรูปที่เปลี่ยน */
export function withChanges(decisions: CullDecision[], changes: ReadonlyMap<Id, boolean>) {
  let keep = 0;
  let changed = 0;
  for (const d of decisions) {
    const own = changes.get(d.photoId);
    if (own ?? d.flag === 'pick') keep += 1;
    if (own !== undefined) changed += 1;
  }
  return { keep, changed };
}
