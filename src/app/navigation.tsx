import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { useLocation, useNavigate, type Location } from 'react-router';
import type { EventKind, Id, PhotoFlag } from '@/lib/ipc/types';
import type { EditSource } from '@/stores/editClipboard';
import { useFolderChooser } from './FolderChooser';

// ── เพิ่มโฟลเดอร์ ───────────────────────────────────────────────

export interface ImportLocationState {
  path: string;
  /** เปลี่ยนทุกครั้งที่เลือกโฟลเดอร์ เพื่อให้ตรวจรายการใหม่แม้เลือก path เดิม */
  nonce: string;
  /** เปิดเป็นงานแต่งภาพ (มาจากหน้างานแต่งภาพ) — ไม่ระบุ = หน้าตรวจรายการเลือกให้จากชนิดไฟล์ในโฟลเดอร์ */
  kind?: EventKind;
}

/** เริ่มขั้นที่ 1 ของการเพิ่มโฟลเดอร์: เลือก (หรือรับ path ที่ลากมาวาง) แล้วไปหน้าตรวจรายการ */
export function useStartImport() {
  const choose = useFolderChooser();
  const navigate = useNavigate();
  return useCallback(
    async ({ path: given, kind }: { path?: string; kind?: EventKind } = {}) => {
      const path =
        given ??
        (await choose(
          kind === 'edit'
            ? { title: 'เลือกโฟลเดอร์ที่จะแต่ง', hint: 'โฟลเดอร์ RAW JPEG หรือ HEIC ก็ได้ รูปต้นฉบับไม่ถูกแก้ไข' }
            : { title: 'เลือกโฟลเดอร์กิจกรรม', hint: 'เลือกโฟลเดอร์งานเดียว หรือโฟลเดอร์ที่รวมหลายงานก็ได้' },
        ));
      if (!path) return;
      const state: ImportLocationState = { path, kind, nonce: crypto.randomUUID() };
      navigate('/import/review', { state });
    },
    [choose, navigate],
  );
}

// ── ย้อนกลับ / ไปข้างหน้า ───────────────────────────────────────

export type HistoryDirection = 'back' | 'forward';

/** เหตุการณ์ที่ฝั่ง native ส่งมาเมื่อกดปุ่มข้างของเมาส์ (macOS — WKWebView ไม่ส่งปุ่มนี้ให้หน้าเว็บเอง) */
export const HISTORY_EVENT = 'puri:history';

type HistoryGuard = (direction: HistoryDirection) => boolean;
const historyGuards: HistoryGuard[] = [];

/**
 * ส่วนที่การย้อนกลับ/ไปข้างหน้าต้องผ่านขั้นของตัวเองก่อน (ตัวดูภาพคืน focus, หน้าแต่งภาพถามเรื่องงานที่ยังไม่บันทึก)
 * ตัวที่เปิดทีหลังได้คำสั่งก่อน · คืน true = จัดการแล้ว ไม่ต้องเปลี่ยน history
 */
export function useHistoryGuard(guard: HistoryGuard) {
  const latest = useRef(guard);
  latest.current = guard;
  useEffect(() => {
    const entry: HistoryGuard = (direction) => latest.current(direction);
    historyGuards.push(entry);
    return () => {
      const at = historyGuards.indexOf(entry);
      if (at >= 0) historyGuards.splice(at, 1);
    };
  }, []);
}

/** มีหน้าก่อนหน้าให้ย้อนหรือไม่ — react-router เก็บลำดับของ entry ไว้ใน history.state.idx */
export function canGoBack(): boolean {
  const idx = (window.history.state as { idx?: number | null } | null)?.idx;
  // entry ที่ไม่ได้สร้างผ่าน router ไม่มี idx (ในแอปไม่มี — เกิดได้เมื่อเปลี่ยน hash ตรง ๆ เช่นในเทสต์): ดูจากความยาวของ history แทน
  return typeof idx === 'number' ? idx > 0 : window.history.length > 1;
}

/** กล่องหรือเมนูที่เปิดซ้อนอยู่ — ไม่นับหน้าแต่งภาพ ซึ่งรับคำสั่งเองผ่าน useHistoryGuard */
function modalOpen(): boolean {
  return Boolean(
    document.querySelector(
      '[role="dialog"][data-state="open"]:not([data-testid="photo-editor"]), [role="alertdialog"][data-state="open"], [role="menu"][data-state="open"]',
    ),
  );
}

/** ย้อนกลับ/ไปข้างหน้าแบบเบราว์เซอร์ ใช้ร่วมกันทั้งปุ่มบนจอ ปุ่มข้างของเมาส์ และแป้นลัด */
export function useHistoryNav() {
  const navigate = useNavigate();
  return useCallback(
    (direction: HistoryDirection) => {
      // มีกล่องหรือเมนูเปิดค้าง: ไม่เปลี่ยนหน้าที่อยู่ข้างใต้ (ผู้ใช้ปิดกล่องนั้นก่อน)
      if (modalOpen()) return;
      if (historyGuards.at(-1)?.(direction)) return;
      if (direction === 'back' && !canGoBack()) return;
      void navigate(direction === 'back' ? -1 : 1);
    },
    [navigate],
  );
}

// ── เลือกทั้งหมด (⌘A) ────────────────────────────────────────────

const selectAlls: (() => void)[] = [];

/**
 * ⌘A = ปุ่ม "เลือกทั้งหมด" ของหน้านั้น (DECISIONS ข้อ 89) ไม่ว่าจะกดไว้ที่ไหนบนหน้า
 * ตัวดูภาพเปิดทับอยู่: ใช้ได้เฉพาะหน้าที่เป็นเจ้าของชุดรูปที่กำลังดู (`viewerOwner`) ไม่เลือกของที่มองไม่เห็น
 */
export function useSelectAll(select: () => void, viewerOwner?: string) {
  const { session } = useViewer();
  const latest = useRef(select);
  latest.current = select;
  useEffect(() => {
    const entry = () => {
      if (!viewerPhotoIdNow() || (viewerOwner && session.current.owner === viewerOwner)) latest.current();
    };
    selectAlls.push(entry);
    return () => {
      const at = selectAlls.indexOf(entry);
      if (at >= 0) selectAlls.splice(at, 1);
    };
  }, [session, viewerOwner]);
}

/** มีกล่องหรือเมนูเปิดค้าง = ไม่เลือกของที่อยู่ข้างใต้ */
export function selectAllOnPage() {
  if (!modalOpen()) selectAlls.at(-1)?.();
}

const NOT_TEXT = new Set(['range', 'checkbox', 'radio', 'button', 'submit', 'reset', 'color', 'file', 'image']);

/** ช่องที่พิมพ์ข้อความได้: ⌘A เลือกข้อความในช่องนั้นตามปกติ — แถบเลื่อนและช่องติ๊กเป็น input เหมือนกันแต่ไม่มีข้อความให้เลือก */
export function isTextField(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.isContentEditable || target.tagName === 'TEXTAREA' || (target instanceof HTMLInputElement && !NOT_TEXT.has(target.type));
}

// ── ตัวดูภาพ (overlay ที่คงหน้าที่มาไว้ข้างหลัง) ─────────────────────

/** รูปที่เลือกไว้ในหน้าที่มา: แถวภาพย่อแสดงและเลือกเพิ่มได้ แล้วสั่งกับทุกรูปที่เลือกพร้อมกัน (DECISIONS ข้อ 89) */
export interface PickedPhotos {
  count: number;
  has: (id: Id) => boolean;
  /** ⌘+คลิก: เลือกเพิ่ม/เอาออกทีละรูป (ยังไม่ได้เลือกอะไร = เริ่มจากรูปที่กำลังดู) */
  toggle: (id: Id, viewing: Id) => void;
  /** Shift+คลิก: ตั้งแต่รูปที่กำลังดูถึงรูปที่คลิก */
  range: (viewing: Id, to: Id) => void;
  clear: () => void;
  exportAll: () => void;
  /** วางการแต่งของรูปที่กำลังดูให้รูปอื่นที่เลือก */
  matchEdit: (viewing: Id, source: EditSource) => void;
}

export interface ViewerSession {
  /** ลำดับรูปตามผลที่ผู้ใช้กำลังดู ใช้กับปุ่มก่อนหน้า/ถัดไป (เฉพาะที่โหลดแล้ว) */
  ids: Id[];
  /** ข้อความปุ่มย้อนกลับ เช่น "กลับไปกิจกรรม" */
  originLabel: string;
  /** จำนวนรูปทั้งหมดของชุดผล (อาจมากกว่าที่โหลดแล้ว) */
  total?: number;
  /** เจ้าของชุดผล ใช้ให้หน้าที่มาอัปเดตลำดับเมื่อโหลดรูปเพิ่ม */
  owner?: string;
  /** ขอให้หน้าที่มาโหลดรูปหน้าถัดไป (มีเมื่อยังโหลดไม่ครบ) */
  requestMore?: () => void;
  /** รูปในชุดนี้ที่คัดไว้แล้ว แสดงที่แถวภาพย่อ */
  flags?: ReadonlyMap<Id, PhotoFlag>;
  /** รุ่นของภาพย่อแต่ละรูป (เปลี่ยนเมื่อแต่งใหม่) */
  versions?: ReadonlyMap<Id, Id>;
  picked?: PickedPhotos;
  /** เปิดมาที่หน้าแต่งภาพเลย (แต่งทีละรูป — DECISIONS ข้อ 32) ตัวดูภาพใช้ครั้งเดียวแล้วล้าง */
  edit?: boolean;
}

export interface ViewerLocationState {
  backgroundLocation: Location;
  /** true เมื่อเปิดจากในแอป: ปิดด้วยการย้อน history หนึ่งขั้น */
  pushed: boolean;
}

interface ViewerContextValue {
  session: React.RefObject<ViewerSession>;
  /** เปลี่ยนทุกครั้งที่ลำดับรูปของชุดผลถูกอัปเดต */
  version: number;
  open: (photoId: Id, session: ViewerSession) => void;
  /** หน้าที่มาเรียกเมื่อชุดผลของตนโหลดรูปเพิ่ม */
  sync: (owner: string, patch: Pick<ViewerSession, 'ids' | 'total' | 'requestMore' | 'flags' | 'versions' | 'picked'>) => void;
  /** คืน focus ไปยังจุดที่เปิดตัวดูภาพ (เรียกเมื่อปิด) */
  restoreFocus: () => void;
  /** ไปดูรูปอื่นแล้ว: ปิดเมื่อไรให้ focus ไปที่รูปนั้นแทนจุดที่เปิดตอนแรก */
  returnTo: (element: HTMLElement) => void;
}

const ViewerContext = createContext<ViewerContextValue | null>(null);

export function ViewerProvider({ children }: { children: ReactNode }) {
  const navigate = useNavigate();
  const location = useLocation();
  const session = useRef<ViewerSession>({ ids: [], originLabel: 'กลับ' });
  const locationRef = useRef(location);
  locationRef.current = location;
  const returnFocus = useRef<HTMLElement | null>(null);
  const [version, setVersion] = useState(0);

  const open = useCallback(
    (photoId: Id, next: ViewerSession) => {
      session.current = next;
      const current = locationRef.current;
      const existing = current.state as ViewerLocationState | null;
      if (!existing?.backgroundLocation) returnFocus.current = document.activeElement as HTMLElement | null;
      const state: ViewerLocationState = {
        backgroundLocation: existing?.backgroundLocation ?? current,
        pushed: true,
      };
      navigate(`/photos/${photoId}`, { state, replace: Boolean(existing?.backgroundLocation) });
    },
    [navigate],
  );

  const restoreFocus = useCallback(() => {
    const el = returnFocus.current;
    returnFocus.current = null;
    if (el && document.contains(el)) el.focus({ preventScroll: true });
  }, []);

  const returnTo = useCallback((element: HTMLElement) => {
    returnFocus.current = element;
  }, []);

  const sync = useCallback<ViewerContextValue['sync']>((owner, patch) => {
    if (session.current.owner !== owner) return;
    session.current = { ...session.current, ...patch };
    setVersion((v) => v + 1);
  }, []);

  const value = useMemo(() => ({ session, version, open, sync, restoreFocus, returnTo }), [version, open, sync, restoreFocus, returnTo]);
  return <ViewerContext.Provider value={value}>{children}</ViewerContext.Provider>;
}

export function useViewer(): ViewerContextValue {
  const value = useContext(ViewerContext);
  if (!value) throw new Error('useViewer ต้องอยู่ใน ViewerProvider');
  return value;
}

const RealLocationContext = createContext<Location | null>(null);

/**
 * หน้าพื้นหลังถูก render ด้วย `<Routes location={background}>` ซึ่งทำให้ `useLocation()` ข้างในเห็นแต่ตำแหน่งพื้นหลัง
 * ส่วนที่ต้องรู้ตำแหน่งจริง (เช่น "ตัวดูภาพเปิดอยู่หรือไม่") ใช้ค่านี้แทน
 */
export const RealLocationProvider = RealLocationContext.Provider;

export function useRealLocation(): Location {
  const fallback = useLocation();
  return useContext(RealLocationContext) ?? fallback;
}

export function useViewerOpen(): boolean {
  return useRealLocation().pathname.startsWith('/photos/');
}

/** รูปที่เปิดอยู่ในตัวดูภาพ (null = ตัวดูภาพปิดอยู่) */
export function useViewingPhotoId(): Id | null {
  const id = useRealLocation().pathname.match(/^\/photos\/([^/]+)/)?.[1];
  return id ? decodeURIComponent(id) : null;
}

/**
 * รูปที่ตัวดูภาพเปิดอยู่ตาม URL ณ ตอนนี้ — router เปลี่ยน URL ทันทีแต่ React วาดรูปใหม่ตามหลัง (transition)
 * แป้นลัดที่กดถี่ ๆ (คัดรูป P/X) จึงต้องอ่านจากที่นี่ ไม่ใช่จาก state ของรอบที่วาดอยู่
 */
export function viewerPhotoIdNow(): string | null {
  const id = window.location.hash.match(/^#\/photos\/([^/?#]+)/)?.[1];
  return id ? decodeURIComponent(id) : null;
}

/** ตำแหน่งที่ใช้ตัดสินเมนูที่เลือกและหน้าพื้นหลัง: ถ้าเปิดตัวดูภาพอยู่ให้ใช้หน้าที่มา */
export function useBackgroundLocation(): Location {
  const location = useLocation();
  const state = location.state as ViewerLocationState | null;
  return useMemo(() => {
    if (state?.backgroundLocation) return state.backgroundLocation;
    // เปิดลิงก์รูปตรง ๆ (เช่นหลัง reload): ใช้หน้าหลักเป็นพื้นหลัง
    if (location.pathname.startsWith('/photos/')) {
      return { ...location, pathname: '/home', search: '', hash: '', state: null, key: 'viewer-direct' };
    }
    return location;
  }, [location, state]);
}
