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

/** ช่วงที่ถ่ายต่อเนื่อง (ใบที่เก็บ + ใบที่ไม่เอาเพราะซ้ำหรือตาหลับ) และรูปที่เบลอ */
export function grouped(decisions: CullDecision[]) {
  const dupes = new Map<Id, { id: Id; eyesShut: boolean }[]>();
  const blurry: Id[] = [];
  for (const d of decisions) {
    const r = d.reason;
    if (r.kind === 'duplicate' || r.kind === 'eyes') dupes.set(r.of, [...(dupes.get(r.of) ?? []), { id: d.photoId, eyesShut: r.kind === 'eyes' }]);
    if (r.kind === 'blur') blurry.push(d.photoId);
  }
  // เรียงช่วงตามลำดับรูปที่เก็บ (decisions เรียงตามเวลาถ่ายแล้ว)
  const order = new Map(decisions.map((d, i) => [d.photoId, i]));
  const groups = [...dupes.entries()]
    .map(([keep, others]) => ({ keep, others }))
    .sort((a, b) => (order.get(a.keep) ?? 0) - (order.get(b.keep) ?? 0));
  return { groups, blurry };
}
