import type { FaceBox } from '@/lib/ipc/types';

/** ใบหน้าที่เห็นไม่ชัดและไม่มีชื่อให้บอก: ไม่ขึ้นกรอบและไม่อยู่ในรายการ จนกว่าผู้ใช้จะกดแสดง (DECISIONS ข้อ 91) */
export const isUnclear = (face: FaceBox) => !face.clear && !face.person && !face.suggestion;

/** ใบหน้าที่แสดง · ใบที่เลือกอยู่แสดงเสมอ (เพิ่งเอาชื่อออกจากใบที่ไม่ชัด ต้องไม่หายไปต่อหน้า) */
export const shownFaces = (faces: FaceBox[], withUnclear: boolean, selectedId: string | null) =>
  withUnclear ? faces : faces.filter((face) => !isUnclear(face) || face.id === selectedId);

/** ใบที่ "เอากรอบที่ไม่มีชื่อออก" เอาออก: ไม่มีทั้งชื่อที่ยืนยันแล้วและชื่อที่ AI เสนอ (DECISIONS ข้อ 95) */
export const isUnnamed = (face: FaceBox) => !face.person && !face.suggestion;
