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
  for (const d of decisions) {
    if (changes.get(d.photoId) ?? d.flag === 'pick') keep += 1;
  }
  // รูปที่คัดเองไว้ก่อนแล้วไม่อยู่ใน decisions แต่กดเปลี่ยนในหน้าต่างนี้ได้ (เป็นตัวแทนของช่วง) จึงนับจากที่กดจริง
  return { keep, changed: changes.size };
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
    .map(([keep, others]) => ({ keep, own: !order.has(keep), others }))
    .sort((a, b) => (order.get(a.keep) ?? 0) - (order.get(b.keep) ?? 0));
  return { groups, blurry };
}

/** รูปหนึ่งใบในชุดของมุมมองเทียบ · `ai` = AI เสนอให้เก็บ */
export interface CullPhoto {
  id: Id;
  ai: boolean;
  /** ผู้ใช้เลือกไว้เองก่อนแล้ว (ไม่ใช่ผลของ AI) */
  own?: boolean;
  eyesShut: boolean;
}

export interface CullSet {
  /** similar = ช่วงที่ถ่ายซ้ำ (ใบแรกคือใบที่ AI เก็บ) · blurry = รูปที่เบลอทั้งงาน */
  kind: 'similar' | 'blurry';
  photos: CullPhoto[];
}

/** ทุกชุดที่ต้องดูทีละชุดในมุมมองเทียบ: ช่วงที่ถ่ายซ้ำตามเวลา แล้วปิดท้ายด้วยรูปที่เบลอ */
export function setsOf({ groups, blurry }: ReturnType<typeof grouped>): CullSet[] {
  const sets: CullSet[] = groups.map((g) => ({
    kind: 'similar',
    photos: [{ id: g.keep, ai: true, own: g.own, eyesShut: false }, ...g.others.map((o) => ({ ...o, ai: false }))],
  }));
  if (blurry.length > 0) sets.push({ kind: 'blurry', photos: blurry.map((id) => ({ id, ai: false, eyesShut: false })) });
  return sets;
}

/** ชุดที่มีรูป `at` — เปลี่ยนระดับแล้วรูปนั้นไม่อยู่ในชุดไหน ให้อยู่ใกล้ตำแหน่งเดิม (`last`) ไม่กลับไปเริ่มใหม่ */
export function setIndex(sets: CullSet[], at: Id | null, last: number): number {
  const found = at === null ? -1 : sets.findIndex((s) => s.photos.some((p) => p.id === at));
  return found >= 0 ? found : Math.max(0, Math.min(last, sets.length - 1));
}

/** จำนวนรูปใหญ่ที่เห็นพร้อมกัน: เท่าที่เรียงได้โดยไม่เล็กลงกว่าความสูงของพื้นที่ อย่างน้อย 2 ไม่เกิน 4 (`aspect` = กว้าง ÷ สูง) */
export function columnsFor(width: number, height: number, aspect: number, count: number): number {
  if (count <= 1 || width <= 0 || height <= 0) return 1;
  // ยอมให้รูปเตี้ยลงได้เล็กน้อยเพื่อให้เห็นเพิ่มอีกใบ
  const fit = Math.floor(width / (height * aspect) + 0.3);
  return Math.min(count, Math.max(2, Math.min(4, fit)));
}
