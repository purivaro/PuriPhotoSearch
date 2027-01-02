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
/** ลบสิวฝ้า: จุดบนแก้ม */
export const SpotsIcon = () => (
  <Line>
    <path d={FACE} />
    <path d="M9.3 11.2h.01M12.3 14.6h.01M14.6 10.4h.01M10.2 8h.01M14 7.4h.01M10.6 17h.01" strokeWidth={2.1} />
  </Line>
);
/** ผิวเสมอ: ครึ่งหน้าที่แต่งแล้วเรียบเป็นสีเดียว */
export const EvenIcon = () => (
  <Line>
    <path d={FACE} />
    <path d="M12 3.2c3.7 0 6 2.5 6 6.3 0 5.3-3.1 11.3-6 11.3Z" fill="currentColor" stroke="none" opacity={0.85} />
  </Line>
);
/** ผิวกระจ่าง: แสงรอบหน้า */
export const BrightIcon = () => (
  <Line>
    <path d="M12 7.2c-2.5 0-4 1.6-4 4.1 0 3.4 2 7.3 4 7.3s4-3.9 4-7.3c0-2.5-1.5-4.1-4-4.1Z" />
    <path d="M12 4.4V2.6M6.9 6.2 5.6 4.9M17.1 6.2l1.3-1.3M5 11.4H3.2M19 11.4h1.8M6.3 16.6 5 17.8M17.7 16.6l1.3 1.2" />
  </Line>
);
/** ลดมัน: แสงสะท้อนบนหน้าผากกับแก้ม */
export const ShineIcon = () => (
  <Line>
    <path d={FACE} />
    <path d="m9.2 9.6 2.2-3M11 11.2l3.6-4.9M14 11.4l1.5-2" strokeWidth={1.4} />
  </Line>
);
const EYE = 'M2.8 10.4c2.4-3.5 5.6-5.2 9.2-5.2s6.8 1.7 9.2 5.2c-2.4 3.3-5.6 5-9.2 5s-6.8-1.7-9.2-5Z';
/** ใต้ตาสว่าง: เส้นใต้ตา */
export const UnderEyeIcon = () => (
  <Line>
    <path d={EYE} />
    <circle cx="12" cy="10.3" r="2.3" />
    <path d="M6 17.8c3.9 2.3 8.1 2.3 12 0" strokeDasharray="1.6 2.2" />
  </Line>
);
/** ตาใส: ประกายในตา */
export const EyesIcon = () => (
  <Line>
    <path d="M2.8 12c2.4-3.5 5.6-5.2 9.2-5.2s6.8 1.7 9.2 5.2c-2.4 3.3-5.6 5-9.2 5S5.2 15.3 2.8 12Z" />
    <path d="M12 8.6c.3 2.2 1.1 3 3.3 3.4-2.2.3-3 1.1-3.3 3.3-.3-2.2-1.1-3-3.3-3.3 2.2-.4 3-1.2 3.3-3.4Z" fill="currentColor" stroke="none" />
  </Line>
);
/** ฟันขาว: รอยยิ้มเห็นฟัน */
export const TeethIcon = () => (
  <Line>
    <path d="M3.4 8.4c2.7 1.2 5.6 1.8 8.6 1.8s5.9-.6 8.6-1.8c-.5 5.4-3.8 8.6-8.6 8.6s-8.1-3.2-8.6-8.6Z" />
    <path d="M8.2 9.9v5.9M12 10.2V17M15.8 9.9v5.9" strokeWidth={1.3} />
  </Line>
);
/** ตาโต: ตาพร้อมลูกศรดันเปลือกตาออก */
export const EyeSizeIcon = () => (
  <Line>
    <path d="M3.2 12c2.3-3.3 5.3-5 8.8-5s6.5 1.7 8.8 5c-2.3 3.2-5.3 4.8-8.8 4.8S5.5 15.2 3.2 12Z" />
    <circle cx="12" cy="11.9" r="2.5" />
    <path d="M12 4.4V1.8m-1.5 1.3L12 1.6l1.5 1.5M12 19.6v2.6m-1.5-1.3 1.5 1.5 1.5-1.5" strokeWidth={1.3} />
  </Line>
);
/** จมูกเรียว: ปีกจมูกบีบเข้า */
export const NoseIcon = () => (
  <Line>
    <path d="M10.4 3.6c0 4.4-.5 7.1-2.1 10-1.2 2.2.1 4 2.1 3.5.9 1.3 2.3 1.3 3.2 0 2 .5 3.3-1.3 2.1-3.5-1.6-2.9-2.1-5.6-2.1-10" />
    <path d={IN(15.2)} strokeWidth={1.3} />
  </Line>
);
/** คาง: ปลายคางกับลูกศรขึ้นลง */
export const ChinIcon = () => (
  <Line>
    <path d="M5.4 3.4c0 5.6 2.9 11 6.6 11s6.6-5.4 6.6-11M9.8 9c1.5.9 2.9.9 4.4 0" />
    <path d="M12 17v4.8m-1.5-3.4L12 16.9l1.5 1.5m-3 2 1.5 1.5 1.5-1.5" strokeWidth={1.3} />
  </Line>
);
/** ปาก: ริมฝีปาก */
export const MouthIcon = () => (
  <Line>
    <path d="M2.8 11.6c2.6-1.3 4.5-4 6.6-4 1.1 0 1.7.8 2.6.8s1.5-.8 2.6-.8c2.1 0 4 2.7 6.6 4-2.5 3.5-5.5 5.4-9.2 5.4s-6.7-1.9-9.2-5.4Z" />
    <path d="M3.4 11.7c2.9.2 5.6.9 8.6.9s5.7-.7 8.6-.9" strokeWidth={1.3} />
  </Line>
);
/** ยิ้ม: มุมปากยกขึ้น */
export const SmileIcon = () => (
  <Line>
    <path d="M5 11.6c1.4 4.3 4 6.4 7 6.4s5.6-2.1 7-6.4" />
    <path d="M5 8V4.4M3.5 5.8 5 4.2l1.5 1.6M19 8V4.4m-1.5 1.4L19 4.2l1.5 1.6" strokeWidth={1.3} />
  </Line>
);
/** ลิปสติก: แท่งลิปสติก */
export const LipstickIcon = () => (
  <Line>
    <path d="M8.2 13h7.6v7.8H8.2zM9.6 13V7.4l4.8-4V13" />
    <path d="M9.6 7.4l4.8-4V13H9.6Z" fill="currentColor" stroke="none" />
  </Line>
);
/** ปัดแก้ม: สีบนแก้มสองข้าง */
export const BlushIcon = () => (
  <Line>
    <path d={FACE} />
    <ellipse cx="8.9" cy="12.4" rx="1.7" ry="1.4" fill="currentColor" stroke="none" />
    <ellipse cx="15.1" cy="12.4" rx="1.7" ry="1.4" fill="currentColor" stroke="none" />
    <path d="M10.4 16.2c1 .7 2.2.7 3.2 0" strokeWidth={1.3} />
  </Line>
);
/** อายแชโดว์: สีบนเปลือกตา */
export const EyeShadowIcon = () => (
  <Line>
    <path d="M2.8 14.2C4.6 8.4 8 5.4 12 5.4s7.4 3 9.2 8.8c-2.4-3.3-5.6-5-9.2-5s-6.8 1.7-9.2 5Z" fill="currentColor" stroke="none" />
    <path d="M2.8 14.2c2.4-3.3 5.6-5 9.2-5s6.8 1.7 9.2 5c-2.4 3.2-5.6 4.8-9.2 4.8s-6.8-1.6-9.2-4.8Z" />
    <circle cx="12" cy="14" r="2.2" />
  </Line>
);
/** อายไลเนอร์: เส้นขอบตาบนหนา หางตวัดขึ้น */
export const EyeLinerIcon = () => (
  <Line>
    <path d="M2.6 14.2c2.3-4 5.4-6 9-6 3.2 0 5.9 1.5 7.9 4.2l2.2-3.6" strokeWidth={2.8} />
    <path d="M4.2 15.4c2 2.1 4.4 3.2 7.2 3.2s5.6-1.4 7.8-4.4" strokeWidth={1.3} />
    <circle cx="11.5" cy="13.6" r="2.2" />
  </Line>
);
/** คิ้ว */
export const BrowIcon = () => (
  <Line>
    <path d="M2.8 11.6c3.6-5 10.4-6.8 18.4-2.8-6.7-1-12.3-.3-16.9 3.4-.9.7-2.1.2-1.5-.6Z" fill="currentColor" strokeWidth={1} />
    <path d="M5 17.6c1.9-2.4 4.2-3.6 7-3.6s5.1 1.2 7 3.6" strokeWidth={1.3} />
  </Line>
);
/** คอนทัวร์: เงาข้างแก้มและกราม แสงบนสันจมูก */
export const ContourIcon = () => (
  <Line>
    <path d={FACE} />
    <path d="M6 9.8c.1 4.7 2.5 9.6 4.9 10.8-1.3-2.7-1.6-6.2-4.9-10.8ZM18 9.8c-.1 4.7-2.5 9.6-4.9 10.8 1.3-2.7 1.6-6.2 4.9-10.8Z" fill="currentColor" strokeWidth={1} />
    <path d="M12 8v5" strokeWidth={1.3} />
  </Line>
);
/** ผม */
export const HairIcon = () => (
  <Line>
    <path d={FACE} />
    <path d="M6 10.4C5.6 5.8 8.2 3.2 12 3.2s6.4 2.6 6 7.2c-1.3-.7-2.1-1.8-2.5-3.2-2 1.7-5.7 2-7.3 1.3-.5.9-1.2 1.5-2.2 1.9Z" fill="currentColor" stroke="none" />
  </Line>
);
