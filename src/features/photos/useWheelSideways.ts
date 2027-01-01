import { useEffect, type RefObject } from 'react';

/**
 * ล้อเมาส์ขึ้นลงบน `box` = เลื่อน `scroller` ซ้ายขวา (ต้องเป็น listener แบบไม่ passive จึงจะกันการเลื่อนหน้าต่างได้)
 * ไม่มีอะไรให้เลื่อน = ปล่อยให้หน้าเลื่อนตามปกติ
 */
export function useWheelSideways(box: RefObject<HTMLElement | null>, scroller: RefObject<HTMLElement | null>) {
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      const s = scroller.current;
      if (!s || e.ctrlKey || s.scrollWidth <= s.clientWidth) return;
      // ปัดแนวนอนบนส่วนที่เลื่อนได้: เบราว์เซอร์เลื่อนให้เองอยู่แล้ว
      if (Math.abs(e.deltaX) >= Math.abs(e.deltaY) && s.contains(e.target as Node)) return;
      e.preventDefault();
      const delta = Math.abs(e.deltaY) > Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
      s.scrollLeft += delta * (e.deltaMode === 1 ? 32 : 1);
    };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => el.removeEventListener('wheel', wheel);
  }, [box, scroller]);
}
