/**
 * ความจำของ "มุมมอง" ในแต่ละหน้า (DECISIONS ข้อ 84): ออกจากหน้าไปแล้วกลับเข้ามา ต้องเห็นอย่างที่ตั้งไว้
 *
 * - `kept`    ตัวกรองและการเรียง — จำข้ามการปิดแอป (localStorage)
 * - `session` แท็บ คำค้น กลุ่มที่เปิดอยู่ — จำจนปิดแอป (sessionStorage) เปิดแอปวันใหม่จึงเริ่มที่แท็บแรก ไม่ค้างคำค้นเก่า
 *
 * ไม่จำ: รูปหรือคนที่ติ๊กเลือกไว้ และหน้าต่างยืนยัน — สิ่งที่สั่งงานได้ต้องมาจากการเลือกครั้งนั้นเท่านั้น
 */
export interface ViewSpec {
  /** จำข้ามการปิดแอป และเติมให้แม้ลิงก์จะระบุตัวกรองมาเอง (การเรียง) */
  always?: readonly string[];
  /** จำข้ามการปิดแอป */
  kept?: readonly string[];
  /** จำจนปิดแอป */
  session?: readonly string[];
  /** จำสิ่งที่เปิดดูล่าสุดแม้มาจากลิงก์ ไม่ใช่เฉพาะที่เปลี่ยนเองในหน้า (หน้าค้นหา) */
  followLinks?: boolean;
}

type Store = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
export interface ViewStores {
  kept: Store | null;
  session: Store | null;
}

const KEY = 'puriphoto.views';
/** หนึ่งกิจกรรม/บุคคล = หนึ่งรายการ: เก็บเท่าที่ใช้ล่าสุด ไม่โตไม่มีที่สิ้นสุด */
const MAX_SCOPES = 400;

const browserStores = (): ViewStores => {
  const open = (get: () => Storage): Store | null => {
    try {
      return get();
    } catch {
      return null; // โหมดส่วนตัว: ใช้งานได้ตามปกติ แค่ไม่จำ
    }
  };
  return { kept: open(() => localStorage), session: open(() => sessionStorage) };
};

function readAll(store: Store | null): Record<string, string> {
  try {
    const value: unknown = JSON.parse(store?.getItem(KEY) ?? '{}');
    return value && typeof value === 'object' && !Array.isArray(value) ? (value as Record<string, string>) : {};
  } catch {
    return {}; // ค่าเสียหรืออ่านไม่ได้: เหมือนไม่เคยตั้ง
  }
}

function readScope(store: Store | null, scope: string): URLSearchParams {
  const value = readAll(store)[scope];
  return new URLSearchParams(typeof value === 'string' ? value : '');
}

function writeScope(store: Store | null, scope: string, params: URLSearchParams, keys: readonly string[]) {
  const all = readAll(store);
  const out = new URLSearchParams();
  for (const key of keys) {
    const value = params.get(key);
    if (value) out.set(key, value);
  }
  const text = out.toString();
  if ((all[scope] ?? '') === text) return;
  // ลบก่อนใส่ใหม่: ลำดับใน object = ลำดับที่ใช้ล่าสุด ตัวเก่าสุดจึงเป็นตัวที่ถูกตัดเมื่อเกินจำนวน
  delete all[scope];
  if (text) all[scope] = text;
  const scopes = Object.keys(all);
  for (const old of scopes.slice(0, Math.max(0, scopes.length - MAX_SCOPES))) delete all[old];
  try {
    store?.setItem(KEY, JSON.stringify(all));
  } catch {
    /* ค่านี้เป็นเพียงความสะดวกของ UI */
  }
}

/** จำสิ่งที่เห็นอยู่ตอนนี้ของหน้านี้ */
export function rememberView(scope: string, params: URLSearchParams, spec: ViewSpec, stores: ViewStores = browserStores()) {
  const kept = [...(spec.always ?? []), ...(spec.kept ?? [])];
  if (kept.length > 0) writeScope(stores.kept, scope, params, kept);
  if (spec.session?.length) writeScope(stores.session, scope, params, spec.session);
}

/**
 * สิ่งที่หน้านี้ควรแสดงเมื่อเข้ามาด้วย URL นี้ — คืน `url` ตัวเดิมเมื่อไม่มีอะไรต้องเติม
 * ลิงก์ที่ระบุตัวกรองมาเอง (เช่น "ดูรูปของคนนี้ในงานนี้") ใช้ตามลิงก์ทั้งหมด ไม่เอาของที่จำไว้ไปปน · เติมเฉพาะการเรียง
 */
export function withRememberedView(scope: string, url: URLSearchParams, spec: ViewSpec, stores: ViewStores = browserStores()): URLSearchParams {
  const always = spec.always ?? [];
  const explicit = [...url.keys()].some((key) => !always.includes(key));
  const kept = readScope(stores.kept, scope);
  const session = readScope(stores.session, scope);
  const out = new URLSearchParams(url);
  const fill = (from: URLSearchParams, keys: readonly string[]) => {
    for (const key of keys) {
      const value = from.get(key);
      if (value && !out.has(key)) out.set(key, value);
    }
  };
  fill(kept, always);
  if (!explicit) {
    fill(kept, spec.kept ?? []);
    fill(session, spec.session ?? []);
  }
  return out.size === url.size ? url : out;
}
