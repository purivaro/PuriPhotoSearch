/** แป้นลัดของรูปภาพ (ตัวดูภาพ · มุมมองรูปใหญ่) ต้องไม่ทำงานขณะพิมพ์ หรือมีกล่อง/เมนูเปิดซ้อนอยู่ */
export function isTypingTarget(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  if (!el) return false;
  return el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT' || el.isContentEditable;
}

export function overlayOpen(): boolean {
  if (document.querySelector('[role="dialog"][data-state="open"], [role="menu"][data-state="open"]')) return true;
  // คำอธิบายปุ่ม (tooltip) อยู่ใน popper เหมือนเมนูและ popover แต่ไม่ใช่ชั้นที่รับปุ่ม: ชี้ปุ่มค้างไว้แล้วลูกศร/Esc ของตัวดูภาพต้องยังใช้ได้
  return [...document.querySelectorAll('[data-radix-popper-content-wrapper]')].some((wrapper) => !wrapper.querySelector('[role="tooltip"]'));
}

let lastKeyStep = -Infinity;
/**
 * กดลูกศรค้าง: ไปไม่เกินราว ๙ รูปต่อวินาที — แต่ละรูปเปลี่ยน URL หนึ่งครั้ง และ WebKit ยอมให้เปลี่ยนได้ไม่เกิน 100 ครั้งใน 10 วินาที
 * เกินนั้นโยน SecurityError แล้วตัวดูภาพหยุดเดิน · กดทีละครั้งไม่ถูกหน่วง
 */
export function tooSoon(event: KeyboardEvent): boolean {
  if (event.repeat && event.timeStamp - lastKeyStep < 110) return true;
  lastKeyStep = event.timeStamp;
  return false;
}
