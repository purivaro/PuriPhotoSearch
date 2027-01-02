import type { FaceBox, FaceLook, Retouch } from '@/lib/ipc/types';

/**
 * แต่งหน้าและรูปร่าง (DECISIONS ข้อ 31, 41, 98, 99, 100) ฝั่ง UI — ภาพคิดใน Rust (`crates/core/src/retouch.rs` `beauty.rs` `beauty/makeup.rs` `face_warp.rs`) ทั้งตัวอย่างสดและไฟล์ที่บันทึก
 */

/** สีของเมคอัพแต่ละอย่าง (0xRRGGBB) */
type TintKey = 'lipColor' | 'blushColor' | 'eyeShadowColor';
export type RetouchKey = Exclude<keyof FaceLook, TintKey>;
type Box = Retouch['faces'][number];

/** ระดับสำเร็จรูป ไม่/เบา/กลาง/มาก (เบา กลาง มาก เท่ากับ retouch::LEVELS ใน Rust) */
export const RETOUCH_LEVELS: { label: string; value: number }[] = [
  { label: 'ไม่', value: 0 },
  { label: 'เบา', value: 25 },
  { label: 'กลาง', value: 50 },
  { label: 'มาก', value: 80 },
];

interface RetouchItem {
  key: RetouchKey;
  label: string;
  description: string;
  /** ใช้จุดบนใบหน้า (ต้องมีตัวหาจุด): skin = หน้าที่หาจุดไม่ได้ยังแต่งจากสีผิวได้ · points = ต้องหาจุดเจอ */
  needs?: 'skin' | 'points';
  /** ปรับได้สองทาง −100 ถึง 100: คำของแต่ละทาง [ลบ, บวก] */
  ways?: [string, string];
  /** เมคอัพที่เลือกสีได้ · `standard` = สีที่ Rust ใช้เมื่อไม่ได้ระบุ (`beauty/makeup.rs`) */
  tint?: { key: TintKey; standard: number; colors: { label: string; value: number }[] };
}

/** ปุ่มระดับของแถบหนึ่ง */
export const levelsOf = ({ ways }: Pick<RetouchItem, 'ways'>): { label: string; value: number }[] =>
  ways ? [{ label: ways[0], value: -50 }, { label: 'เท่าเดิม', value: 0 }, { label: ways[1], value: 50 }] : RETOUCH_LEVELS;

export const SKIN_ITEMS: RetouchItem[] = [
  { key: 'smooth', label: 'ผิวเนียน', description: 'ลดรูขุมขนและผิวไม่เรียบ ตา คิ้ว ปากยังคม' },
  { key: 'spots', label: 'ลบสิวฝ้า', description: 'สิว จุดแดง และจุดด่างดำหายไป ร่องแก้มและไรผมอยู่ครบ', needs: 'skin' },
  { key: 'even', label: 'ผิวเสมอ', description: 'สีผิวเสมอกันทั้งหน้า ลดรอยแดงและรอยคล้ำ', needs: 'skin' },
  { key: 'bright', label: 'ผิวกระจ่าง', description: 'หน้าสว่างใสขึ้น ฉากหลังเท่าเดิม', needs: 'skin' },
  { key: 'shine', label: 'ลดมัน', description: 'แสงสะท้อนบนหน้าผาก จมูก แก้มจางลง', needs: 'skin' },
  { key: 'wrinkles', label: 'ลดริ้วรอย', description: 'ริ้วรอยและร่องเงาบนหน้าจางลง' },
];
export const EYE_ITEMS: RetouchItem[] = [
  { key: 'underEye', label: 'ใต้ตาสว่าง', description: 'ถุงใต้ตาและรอยคล้ำใต้ตาจางลง', needs: 'points' },
  { key: 'eyes', label: 'ตาใส', description: 'ตาขาวสะอาด ตาดำคมชัด', needs: 'points' },
  { key: 'eyeSize', label: 'ตาโต', description: 'ตาโตขึ้นทั้งสองข้าง', needs: 'points' },
  { key: 'teeth', label: 'ฟันขาว', description: 'ฟันขาวขึ้นและไม่เหลือง', needs: 'points' },
  { key: 'smile', label: 'ยิ้ม', description: 'มุมปากยกขึ้น', needs: 'points' },
  { key: 'mouthSize', label: 'ปาก', description: 'ปากเล็กลงหรือใหญ่ขึ้น', needs: 'points', ways: ['เล็กลง', 'ใหญ่ขึ้น'] },
];
export const SHAPE_ITEMS: RetouchItem[] = [
  { key: 'slim', label: 'หน้าเรียว', description: 'กรามถึงคางเรียวลง' },
  { key: 'thin', label: 'หน้าผอม', description: 'แก้มเล็กลง' },
  { key: 'chinLength', label: 'คาง', description: 'คางสั้นลงหรือยาวขึ้น', needs: 'points', ways: ['สั้นลง', 'ยาวขึ้น'] },
  { key: 'noseSlim', label: 'จมูกเรียว', description: 'ปีกจมูกแคบลง', needs: 'points' },
];
export const RETOUCH_ITEMS: RetouchItem[] = [...SKIN_ITEMS, ...EYE_ITEMS, ...SHAPE_ITEMS];
/** เมคอัพ (DECISIONS ข้อ 100) — แยกจากรีทัช: แบบอัตโนมัติไม่เพิ่มหรือลบ และวางไปรูปอื่นเมื่อเลือกเองเท่านั้น · ที่เก็บคือตัวสี จานสีจึงเปลี่ยนได้ */
export const MAKEUP_ITEMS: RetouchItem[] = [
  {
    key: 'lips',
    label: 'ลิปสติก',
    description: 'ทาสีริมฝีปาก ฟันไม่ติดสี',
    needs: 'points',
    tint: {
      key: 'lipColor',
      standard: 0xb8475a,
      colors: [
        { label: 'ชมพูนู้ด', value: 0xc77b78 },
        { label: 'ชมพู', value: 0xd4607f },
        { label: 'กุหลาบ', value: 0xb8475a },
        { label: 'คอรัล', value: 0xd9614f },
        { label: 'แดง', value: 0xb3202e },
        { label: 'เบอร์รี', value: 0x8e2a4b },
        { label: 'อิฐ', value: 0x9e3b2e },
        { label: 'น้ำตาลนู้ด', value: 0xa65b4b },
      ],
    },
  },
  {
    key: 'blush',
    label: 'ปัดแก้ม',
    description: 'แก้มมีเลือดฝาด',
    needs: 'points',
    tint: {
      key: 'blushColor',
      standard: 0xee8095,
      colors: [
        { label: 'พีช', value: 0xf0957a },
        { label: 'ชมพู', value: 0xee8095 },
        { label: 'คอรัล', value: 0xf07f66 },
        { label: 'กุหลาบ', value: 0xd9687a },
        { label: 'เบอร์รี', value: 0xc45a78 },
      ],
    },
  },
  {
    key: 'eyeShadow',
    label: 'อายแชโดว์',
    description: 'ทาสีเปลือกตา',
    needs: 'points',
    tint: {
      key: 'eyeShadowColor',
      standard: 0x8a5a44,
      colors: [
        { label: 'น้ำตาล', value: 0x8a5a44 },
        { label: 'ทอง', value: 0xc99a62 },
        { label: 'ส้มอิฐ', value: 0xa9553a },
        { label: 'ชมพูกุหลาบ', value: 0xb56a70 },
        { label: 'ม่วง', value: 0x7d5a86 },
        { label: 'เทาควัน', value: 0x55504f },
      ],
    },
  },
  { key: 'eyeLiner', label: 'อายไลเนอร์', description: 'ขอบตาบนคมขึ้น', needs: 'points' },
  { key: 'brows', label: 'คิ้ว', description: 'คิ้วเข้มและเต็มขึ้น', needs: 'points' },
  { key: 'contour', label: 'คอนทัวร์', description: 'หน้ามีมิติ สันจมูกสว่าง ข้างแก้มและกรามเข้มลง', needs: 'points' },
];

/** เรียงตามที่ Rust เก็บ (`Look`) — ค่าที่เก็บไว้กับค่าบนจอจึงเทียบกันได้ตรง ๆ */
const ALWAYS = ['smooth', 'wrinkles', 'slim', 'thin'] as const;
const SHAPES = ['eyeSize', 'noseSlim', 'chinLength', 'mouthSize', 'smile'] as const;
const OPTIONAL = ['spots', 'even', 'shine', 'bright', 'underEye', 'eyes', 'teeth', ...SHAPES] as const;
const MAKEUP: [RetouchKey, TintKey?][] = [['lips', 'lipColor'], ['blush', 'blushColor'], ['eyeShadow', 'eyeShadowColor'], ['eyeLiner'], ['brows'], ['contour']];

export const NO_LOOK: FaceLook = { smooth: 0, wrinkles: 0, slim: 0, thin: 0 };
export const NO_RETOUCH: Retouch = { faces: [], ...NO_LOOK };

/** แต่งให้ในคลิกเดียว: แทนทุกแถบของใบหน้า (เมคอัพและตัวผอมไม่เปลี่ยน) */
export const AUTO_LOOKS: { key: string; label: string; look: FaceLook }[] = [
  { key: 'natural', label: 'ธรรมชาติ', look: { ...NO_LOOK, smooth: 25, spots: 50, even: 25, shine: 20, underEye: 30, eyes: 15, teeth: 20 } },
  { key: 'glow', label: 'สวยใส', look: { ...NO_LOOK, smooth: 45, wrinkles: 25, spots: 70, even: 45, shine: 35, bright: 30, underEye: 50, eyes: 35, teeth: 40 } },
  { key: 'full', label: 'จัดเต็ม', look: { ...NO_LOOK, smooth: 65, wrinkles: 50, slim: 25, spots: 90, even: 60, shine: 50, bright: 50, underEye: 70, eyes: 50, teeth: 60, eyeSize: 25, noseSlim: 20 } },
];

export const valueOf = (look: FaceLook, key: RetouchKey): number => look[key] ?? 0;

/** เฉพาะแถบแต่งหน้า เรียงแบบเดียวกันเสมอ และไม่มีแถบที่เป็น 0 (ยกเว้นสี่แถบแรกที่ Rust เก็บเสมอ) */
function plain(look: FaceLook): FaceLook {
  const out: FaceLook = { smooth: look.smooth, wrinkles: look.wrinkles, slim: look.slim, thin: look.thin };
  for (const key of OPTIONAL) if (valueOf(look, key) !== 0) out[key] = look[key];
  for (const [key, tint] of MAKEUP) {
    if (valueOf(look, key) === 0) continue;
    out[key] = valueOf(look, key);
    if (tint && look[tint]) out[tint] = look[tint];
  }
  return out;
}
/** ทุกแถบยกเว้นเมคอัพ */
export const sameBeauty = (a: FaceLook, b: FaceLook) => [...ALWAYS, ...OPTIONAL].every((key) => valueOf(a, key) === valueOf(b, key));
export const sameMakeup = (a: FaceLook, b: FaceLook) =>
  MAKEUP.every(([key, tint]) => valueOf(a, key) === valueOf(b, key) && (!tint || valueOf(a, key) === 0 || (a[tint] ?? 0) === (b[tint] ?? 0)));
export const sameLook = (a: FaceLook, b: FaceLook) => sameBeauty(a, b) && sameMakeup(a, b);
const lookIsActive = (look: FaceLook) => !sameLook(look, NO_LOOK);

/** ตัวผอม (DECISIONS ข้อ 41) — ระดับเดียวกับรีทัชใบหน้า */
export const bodyAmount = (r: Retouch | null | undefined): number => r?.body ?? 0;

/** ค่าของคนที่ `i` ในกรอบ (ตั้งแยกไว้ หรือค่าของทุกคน) */
export const lookOf = (r: Retouch, i: number): FaceLook => r.own?.[i] ?? r;

const looksOf = (r: Retouch | null | undefined): FaceLook[] => (r ? r.faces.map((_, i) => lookOf(r, i)) : []);

/** มีผลกับภาพ (ตัวผอมไม่ต้องมีกรอบใบหน้า) */
export const retouchIsActive = (r: Retouch | null | undefined): r is Retouch => !!r && (looksOf(r).some(lookIsActive) || bodyAmount(r) > 0);

export const hasBeauty = (look: FaceLook) => !sameBeauty(look, NO_LOOK);
export const hasMakeup = (look: FaceLook) => !sameMakeup(look, NO_LOOK);
/** ค่าที่ใส่ให้ทุกคนในรูปที่วาง: ค่าของทุกคนหรือตัวผอม — เมคอัพแยกไปอีกส่วน */
export const sharedIsActive = (r: Retouch | null | undefined): r is Retouch => !!r && ((r.faces.length > 0 && hasBeauty(r)) || bodyAmount(r) > 0);
export const sharedMakeupIsActive = (r: Retouch | null | undefined): r is Retouch => !!r && r.faces.length > 0 && hasMakeup(r);

/** ขยับเนื้อภาพ (รูปหน้า ตา จมูก ปาก ตัวผอม) */
export const retouchMoves = (r: Retouch | null | undefined) => looksOf(r).some((l) => l.slim > 0 || l.thin > 0 || SHAPES.some((key) => valueOf(l, key) !== 0)) || bodyAmount(r) > 0;

/** ใช้เครื่องมือที่ต้องมีตัวหาจุดบนใบหน้า */
export const lookNeedsPoints = (look: Partial<FaceLook>) => OPTIONAL.some((key) => (look[key] ?? 0) !== 0) || MAKEUP.some(([key]) => (look[key] ?? 0) !== 0);
export const needsPoints = (r: Retouch | null | undefined) => looksOf(r).some(lookNeedsPoints);

/** กรอบของใบหน้าทุกหน้าของรูป (บนภาพเดิม) */
export const faceBoxes = (faces: FaceBox[]): Box[] => faces.map((f) => [f.sourceBbox.x, f.sourceBbox.y, f.sourceBbox.w, f.sourceBbox.h]);

/** รูปแบบเดียวเสมอสำหรับค่าเดียวกัน (ลำดับช่องเหมือนที่ Rust เก็บ) */
export function tidy(r: Retouch): Retouch {
  const own = r.faces.map((_, i) => {
    const look = r.own?.[i];
    return look && !sameLook(look, r) ? plain(look) : null;
  });
  return { faces: r.faces, ...plain(r), ...(own.some(Boolean) && { own }), ...(bodyAmount(r) > 0 && { body: r.body }) };
}

function overlap(a: Box, b: Box): number {
  const side = (p: number, n: number, q: number, m: number) => Math.max(0, Math.min(p + n, q + m) - Math.max(p, q));
  const both = side(a[0], a[2], b[0], b[2]) * side(a[1], a[3], b[1], b[3]);
  return both / (a[2] * a[3] + b[2] * b[3] - both || 1);
}

/** ใช้กรอบใบหน้าของรูปตอนนี้ (เพิ่ม ลบ หรือขยับในตัวดูภาพ) — ค่าที่ตั้งแยกไว้ตามคนเดิมไป (แบบเดียวกับ `Retouch::with_faces`) */
export function onBoxes(r: Retouch, boxes: Box[]): Retouch {
  const own = boxes.map((b) => {
    const i = r.faces.findIndex((f) => overlap(f, b) >= 0.5);
    return (i >= 0 && r.own?.[i]) || null;
  });
  return { ...r, faces: boxes, own };
}

/** คนที่ยืนยันชื่อแล้วและตั้งค่าแยกไว้ — วางการแต่งให้รูปอื่นแล้วค่านี้ตามคนนั้นไป (DECISIONS ข้อ 101 · ฝั่ง Rust `looks_by_person`) */
export function looksByPerson(r: Retouch | null | undefined, faces: FaceBox[]): { name: string; look: FaceLook }[] {
  const own = r ? onBoxes(r, faceBoxes(faces)).own : undefined;
  return faces.flatMap((f, i) => (f.person && own?.[i] ? [{ name: f.person.displayName, look: own[i] }] : []));
}

/**
 * ปรับแถบของใบหน้า: `person` = null ปรับทุกคน (คนที่ตั้งแยกไว้ได้แถบนี้ด้วย แถบอื่นของคนนั้นเท่าเดิม) · เลข = เฉพาะคนนั้น
 * คืน null เมื่อไม่เหลืออะไรที่มีผล
 */
export function patchLook(r: Retouch | null, boxes: Box[], person: number | null, patch: Partial<FaceLook>): Retouch | null {
  const now = onBoxes(r ?? NO_RETOUCH, boxes);
  const next: Retouch =
    person === null
      ? { ...now, ...patch, own: now.own?.map((look) => look && { ...look, ...patch }) }
      : { ...now, own: now.own?.map((look, i) => (i === person ? { ...plain(look ?? now), ...patch } : look)) };
  return retouchIsActive(next) ? tidy(next) : null;
}

/** คนนี้กลับไปใช้ค่าเดียวกับทุกคน */
export function shareLook(r: Retouch, boxes: Box[], person: number): Retouch | null {
  const now = onBoxes(r, boxes);
  const next = { ...now, own: now.own?.map((look, i) => (i === person ? null : look)) };
  return retouchIsActive(next) ? tidy(next) : null;
}

export function setBody(r: Retouch | null, boxes: Box[], body: number): Retouch | null {
  const next = { ...onBoxes(r ?? NO_RETOUCH, boxes), body };
  return retouchIsActive(next) ? tidy(next) : null;
}

const listed = (look: FaceLook, items: RetouchItem[]) =>
  items.flatMap(({ key, label, ways }) => {
    const v = valueOf(look, key);
    return v === 0 ? [] : [`${label}${ways ? ways[v < 0 ? 0 : 1] : ''} ${Math.abs(v)}`];
  });

const MAX_LISTED = 3;
const brief = (parts: string[]) => (parts.length > MAX_LISTED + 1 ? [...parts.slice(0, MAX_LISTED), `และอีก ${parts.length - MAX_LISTED} อย่าง`] : parts).join(' · ');

/** ค่าของกลุ่มเครื่องมือ เช่น "ผิวเนียน 50 · ผิวเสมอ 25" */
export const describeLook = (look: FaceLook, items: RetouchItem[]): string | null => listed(look, items).join(' · ') || null;

/** สรุปเป็นภาษาผู้ใช้ เช่น "ผิวเนียน 50 · หน้าเรียว 25" · `shared` = เฉพาะส่วน "แต่งหน้าและรูปร่าง" ที่วางให้รูปอื่นได้ */
export function describeRetouch(r: Retouch | null | undefined, shared = false): string | null {
  if (!(shared ? sharedIsActive(r) : retouchIsActive(r))) return null;
  const parts = r!.faces.length > 0 ? listed(r!, shared ? RETOUCH_ITEMS : [...RETOUCH_ITEMS, ...MAKEUP_ITEMS]) : [];
  if (bodyAmount(r) > 0) parts.push(`ตัวผอม ${bodyAmount(r)}`);
  const own = shared ? 0 : (r!.own?.filter(Boolean).length ?? 0);
  return [brief(parts), own > 0 && `ปรับแยก ${own} คน`].filter(Boolean).join(' · ');
}

/** เมคอัพของทุกคนที่วางให้รูปอื่นได้ เช่น "ลิปสติก 50 · ปัดแก้ม 25" */
export const describeMakeup = (r: Retouch | null | undefined): string | null => (sharedMakeupIsActive(r) ? brief(listed(r, MAKEUP_ITEMS)) : null);

/**
 * ช่อง "แต่งหน้าและรูปร่าง" กับ "เมคอัพ" ตอนวางการแต่ง: ค่าของทุกคน และใครมีค่าของตัวเองตามไป (DECISIONS ข้อ 101) · null = ไม่ได้แต่งส่วนนี้
 * `same` = ส่วนนี้ของสองค่าเหมือนกัน
 */
export function describePasted(r: Retouch | null | undefined, people: { name: string; look: FaceLook }[], all: string | null, where: string, same: typeof sameBeauty): string | null {
  const differs = (look: FaceLook | null) => !!look && !same(look, r ?? NO_LOOK);
  const names = people.filter((p) => differs(p.look)).map((p) => p.name);
  const who = names.length > MAX_LISTED ? `${names.slice(0, MAX_LISTED).join(', ')} และอีก ${names.length - MAX_LISTED} คน` : names.join(', ');
  if (all) return `${all} — ${where}${who && ` · ${who} ตามที่ตั้งแยกไว้`}`;
  if (who) return `เฉพาะ ${who} — ในรูปที่ยืนยันชื่อไว้แล้ว`;
  return r?.own?.some(differs) ? 'ตั้งแยกให้คนที่ยังไม่มีชื่อ จึงตามไปรูปอื่นไม่ได้' : null;
}
