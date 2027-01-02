import type { ReactNode } from 'react';

/** ไอคอนเส้นของเครื่องมือแต่งหน้าและรูปร่าง — วาดเอง ชุดไอคอนที่ใช้ทั้งแอปไม่มีรูปหน้าที่บอกว่าแต่งตรงไหน */
function Line({ children }: { children: ReactNode }) {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.6} strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      {children}
    </svg>
  );
}

const FACE = 'M12 3.2c-3.7 0-6 2.5-6 6.3 0 5.3 3.1 11.3 6 11.3s6-6 6-11.3c0-3.8-2.3-6.3-6-6.3Z';
const IN = (y: number) => `M1.2 ${y}h3.2m-1.5-1.6 1.6 1.6-1.6 1.6M22.8 ${y}h-3.2m1.5-1.6-1.6 1.6 1.6 1.6`;

/** ผิวเนียน: ประกายบนแก้ม */
export const SmoothIcon = () => (
  <Line>
    <path d={FACE} />
    <path d="M12 7.6c.35 2.3 1.25 3.2 3.5 3.6-2.25.4-3.15 1.3-3.5 3.6-.35-2.3-1.25-3.2-3.5-3.6 2.25-.4 3.15-1.3 3.5-3.6Z" fill="currentColor" stroke="none" />
  </Line>
);
/** ลดริ้วรอย: เส้นหน้าผากและร่องแก้ม */
export const WrinkleIcon = () => (
  <Line>
    <path d={FACE} />
    <path d="M9 7.4c2-.7 4-.7 6 0M9.6 9.8c1.6-.5 3.2-.5 4.8 0M9.7 13c-.7.7-1 1.5-1 2.4M14.3 13c.7.7 1 1.5 1 2.4" strokeWidth={1.3} />
  </Line>
);
/** หน้าเรียว: กรามบีบเข้า */
export const SlimIcon = () => (
  <Line>
    <path d={FACE} />
    <path d={IN(16.4)} strokeWidth={1.3} />
  </Line>
);
/** หน้าผอม: แก้มบีบเข้า */
export const ThinIcon = () => (
  <Line>
    <path d={FACE} />
    <path d={IN(10.6)} strokeWidth={1.3} />
  </Line>
);
/** ตัวผอม: เอวบีบเข้า */
export const BodyIcon = () => (
  <Line>
    <circle cx="12" cy="4.4" r="2.3" />
    <path d="M7.6 20.8c0-2.4 1.3-4 1.3-6.2 0-1.8-1.1-2.9-1.3-5.2.1-1.1 8.7-1.1 8.8 0-.2 2.3-1.3 3.4-1.3 5.2 0 2.2 1.3 3.8 1.3 6.2" />
    <path d={IN(14.4)} strokeWidth={1.3} />
  </Line>
);
/** ผม */
export const HairIcon = () => (
  <Line>
    <path d={FACE} />
    <path d="M6 10.4C5.6 5.8 8.2 3.2 12 3.2s6.4 2.6 6 7.2c-1.3-.7-2.1-1.8-2.5-3.2-2 1.7-5.7 2-7.3 1.3-.5.9-1.2 1.5-2.2 1.9Z" fill="currentColor" stroke="none" />
  </Line>
);
