import type { AppError, AssetKind, CommandName, Commands, DataChangedEvent, LoupeImage, LoupeRequest, PreviewRequest, UpdateStatus } from './types';

/**
 * ทางเรียก Rust ทางเดียวของ UI
 *
 * - ในแอป Tauri: `invoke(cmd, { args })` — หนึ่งคำสั่ง Tauri ต่อหนึ่งคำสั่งโดเมน (แบบเดียวกับ PuriCat)
 *   ทุกตัวเป็น wrapper บาง ๆ ไปยัง `puri_core::api::dispatch`
 * - ใน development preview บนเบราว์เซอร์: POST ไปที่ dev bridge (`cargo run -p puri-devbridge`)
 *   ซึ่งเรียก dispatch ตัวเดียวกันกับคลังทดสอบ ไม่มีข้อมูลปลอมฝั่ง UI
 */

const DEV_BRIDGE = 'http://127.0.0.1:1421';

export const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export class IpcError extends Error implements AppError {
  code: AppError['code'];
  retryable: boolean;
  affectedIds?: string[];
  nextAction?: AppError['nextAction'];

  constructor(e: AppError) {
    super(e.message);
    this.name = 'IpcError';
    this.code = e.code;
    this.retryable = e.retryable;
    this.affectedIds = e.affectedIds;
    this.nextAction = e.nextAction;
  }
}

function toIpcError(raw: unknown): IpcError {
  if (raw && typeof raw === 'object' && 'code' in raw && 'message' in raw) {
    return new IpcError(raw as AppError);
  }
  return new IpcError({
    code: 'INTERNAL',
    message: 'เชื่อมต่อกับส่วนประมวลผลของแอปไม่ได้ กรุณาลองใหม่',
    retryable: true,
  });
}

export async function call<K extends CommandName>(
  cmd: K,
  args: Commands[K][0],
): Promise<Commands[K][1]> {
  if (isTauri) {
    const { invoke } = await import('@tauri-apps/api/core');
    try {
      return await invoke<Commands[K][1]>(cmd, { args });
    } catch (e) {
      throw toIpcError(e);
    }
  }
  let res: Response;
  try {
    res = await fetch(`${DEV_BRIDGE}/rpc`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ cmd, args }),
    });
  } catch {
    throw toIpcError(null);
  }
  const body = await res.json();
  if (!res.ok) throw toIpcError(body);
  return body as Commands[K][1];
}

/**
 * ภาพตัวอย่างสดของหน้าแต่งภาพหนึ่งเฟรม (DECISIONS ข้อ 30): Rust วาดด้วยสูตรเดียวกับไฟล์ที่บันทึก แล้วส่งพิกเซล RGBA
 * ขนาด `width`×`height` กลับมาเป็น bytes (ในแอปผ่าน IPC · ใน development preview ผ่าน dev bridge)
 */
export async function renderPreview(req: PreviewRequest): Promise<ArrayBuffer> {
  if (isTauri) {
    const { invoke } = await import('@tauri-apps/api/core');
    try {
      return await invoke<ArrayBuffer>('render_preview', { args: req });
    } catch (e) {
      throw toIpcError(e);
    }
  }
  let res: Response;
  try {
    res = await fetch(`${DEV_BRIDGE}/preview`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(req) });
  } catch {
    throw toIpcError(null);
  }
  if (!res.ok) throw toIpcError(await res.json().catch(() => null));
  return res.arrayBuffer();
}

/**
 * ช่องขยาย 100% ของหน้าแต่งภาพ (DECISIONS ข้อ 49): Rust วาดส่วนเล็ก ๆ ของภาพเต็มขนาดด้วยสูตรเดียวกับไฟล์ที่บันทึก
 * · คำตอบ = หัว 24 ไบต์ (กว้าง สูง x y กว้างเต็ม สูงเต็ม — u32 little-endian) ตามด้วยพิกเซล RGBA
 */
export async function renderLoupe(req: LoupeRequest): Promise<LoupeImage> {
  let bytes: ArrayBuffer;
  if (isTauri) {
    const { invoke } = await import('@tauri-apps/api/core');
    try {
      bytes = await invoke<ArrayBuffer>('render_loupe', { args: req });
    } catch (e) {
      throw toIpcError(e);
    }
  } else {
    let res: Response;
    try {
      res = await fetch(`${DEV_BRIDGE}/loupe`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(req) });
    } catch {
      throw toIpcError(null);
    }
    if (!res.ok) throw toIpcError(await res.json().catch(() => null));
    bytes = await res.arrayBuffer();
  }
  const head = new DataView(bytes, 0, 24);
  const at = (offset: number) => head.getUint32(offset, true);
  const [width, height] = [at(0), at(4)];
  return { pixels: new Uint8ClampedArray(bytes, 24, width * height * 4), width, height, x: at(8), y: at(12), fullWidth: at(16), fullHeight: at(20) };
}

/** URL ของ asset สำหรับ `<img src>`; `version` ใช้กัน cache เมื่อข้อมูลเปลี่ยน */
export function assetUrl(kind: AssetKind, id: string, version?: string | number): string {
  const q = version === undefined ? '' : `?v=${encodeURIComponent(String(version))}`;
  if (!isTauri) return `${DEV_BRIDGE}/asset/${kind}/${id}${q}`;
  // custom protocol ของ Tauri: macOS/Linux ใช้ scheme ตรง ๆ ส่วน Windows ใช้ http://<scheme>.localhost
  const base = navigator.userAgent.includes('Windows') ? 'http://puri.localhost' : 'puri://localhost';
  return `${base}/${kind}/${id}${q}`;
}

/** URL จาก path ของ asset ที่ Rust ส่งมาแล้ว เช่น `PersonRef.coverAsset` = "face/{id}" หรือ "sample/{id}" */
export function assetPath(path: string, version?: string | number): string {
  const [kind, ...rest] = path.split('/');
  return assetUrl(kind as AssetKind, rest.join('/'), version);
}

/** ปิดแล้วเปิดแอปใหม่ (เฉพาะในแอป Tauri) */
export async function restartApp(): Promise<void> {
  if (!isTauri) throw new Error('restartApp ใช้ได้เฉพาะในแอป');
  const { invoke } = await import('@tauri-apps/api/core');
  await invoke('restart_app');
}

/** คำสั่งของตัวอัปเดต (เฉพาะในแอป Tauri): `check` คืนสถานะหลังถามเซิร์ฟเวอร์เสร็จ, `install` สำเร็จแล้วแอปเปิดใหม่ */
export async function updateCommand(command: 'status' | 'check'): Promise<UpdateStatus>;
export async function updateCommand(command: 'install'): Promise<void>;
export async function updateCommand(command: 'status' | 'check' | 'install'): Promise<UpdateStatus | void> {
  if (!isTauri) throw new Error('ตัวอัปเดตใช้ได้เฉพาะในแอป');
  const { invoke } = await import('@tauri-apps/api/core');
  try {
    return await invoke<UpdateStatus | void>(`update_${command}`);
  } catch (e) {
    throw toIpcError(e);
  }
}

/** ฟังสถานะตัวอัปเดตที่เปลี่ยน (ความคืบหน้าการดาวน์โหลด, พร้อมติดตั้ง) */
export async function onUpdateStatus(handler: (status: UpdateStatus) => void): Promise<() => void> {
  if (!isTauri) return () => {};
  const { listen } = await import('@tauri-apps/api/event');
  return listen<UpdateStatus>('update-status', (ev) => handler(ev.payload));
}

/** เปิด native folder picker (เฉพาะในแอป Tauri); คืน null เมื่อผู้ใช้ยกเลิก */
export async function pickFolder(title: string): Promise<string | null> {
  if (!isTauri) throw new Error('pickFolder ใช้ได้เฉพาะในแอป');
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<string | null>('pick_folder', { title });
}

/** เลือกไฟล์รูปหนึ่งไฟล์ผ่าน native picker · `photos` = ทุกชนิดที่แอปเปิดได้ รวม HEIC (ภาพตัวอย่าง) · ไม่ใช่ = PNG/JPEG (โลโก้ของลายน้ำ) */
export async function pickImage(title: string, photos = false): Promise<string | null> {
  if (!isTauri) throw new Error('pickImage ใช้ได้เฉพาะในแอป');
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<string | null>('pick_image', { title, photos });
}

/** เลือกไฟล์ preset ของ Lightroom (.xmp) หนึ่งไฟล์ผ่าน native picker */
export async function pickPreset(title: string): Promise<string | null> {
  if (!isTauri) throw new Error('pickPreset ใช้ได้เฉพาะในแอป');
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<string | null>('pick_preset', { title });
}

/** ฟังการเปลี่ยนข้อมูลจาก Rust; ใน dev bridge ไม่มี event ให้ UI ใช้ polling ตามปกติ */
export async function onDataChanged(handler: (e: DataChangedEvent) => void): Promise<() => void> {
  if (!isTauri) return () => {};
  const { listen } = await import('@tauri-apps/api/event');
  return listen<DataChangedEvent>('data-changed', (ev) => handler(ev.payload));
}

/** ฟังโฟลเดอร์ที่ถูกลากมาวางบนหน้าต่าง (เฉพาะในแอป Tauri) */
export async function onFolderDropped(handler: (path: string) => void): Promise<() => void> {
  if (!isTauri) return () => {};
  const { getCurrentWebview } = await import('@tauri-apps/api/webview');
  return getCurrentWebview().onDragDropEvent((ev) => {
    if (ev.payload.type !== 'drop') return;
    const [first] = ev.payload.paths;
    if (first) handler(first);
  });
}
