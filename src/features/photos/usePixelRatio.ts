import { useEffect, useState } from 'react';

/** พิกเซลของจอต่อ 1 px ของหน้า — วาดใหม่เมื่อย้ายหน้าต่างไปจออีกแบบ (จอธรรมดา ↔ Retina) ไม่งั้น "100%" ยังเป็นของจอเดิม */
export function usePixelRatio(): number {
  const [ratio, setRatio] = useState(() => window.devicePixelRatio || 1);
  useEffect(() => {
    const media = window.matchMedia(`(resolution: ${ratio}dppx)`);
    const update = () => setRatio(window.devicePixelRatio || 1);
    media.addEventListener('change', update);
    update();
    return () => media.removeEventListener('change', update);
  }, [ratio]);
  return ratio;
}
