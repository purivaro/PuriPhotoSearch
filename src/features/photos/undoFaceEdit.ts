import { toast, type ExternalToast } from 'sonner';
import { errorMessage } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { FaceMutationResult, Id } from '@/lib/ipc/types';

/**
 * ตัวเลือกของแถบแจ้งผลหลังแก้ใบหน้า (ยืนยัน · เปลี่ยนคน · เอาชื่อออก · ไม่ใช่ใบหน้า): ปุ่ม "เลิกทำ" 10 วินาที
 * ย้อนรายการนั้นทั้งชุดด้วย `undo_operation` — ชื่อเดิมกลับมาด้วยคำยืนยันแถวเดิม ไม่ใช่การยืนยันใหม่ (DECISIONS ข้อ 60)
 * พลาดแถบนี้แล้วย้อนได้ที่ งานและประวัติ › การแก้ข้อมูล · รายการที่ไม่ได้เปลี่ยนอะไรไม่มีปุ่ม
 * ไม่ผูกกับ component ที่อาจปิดไปแล้ว: `refresh` ต้องเรียกได้หลังหน้าจอเปลี่ยน
 */
export function undoFaceEdit(result: FaceMutationResult, undone: string, refresh: () => void): ExternalToast {
  if (!result.undoable) return {};
  return {
    duration: 10_000,
    action: {
      label: 'เลิกทำ',
      onClick: () => {
        void call('undo_operation', { operationId: result.operationId })
          .then(() => {
            refresh();
            toast.success(undone);
          })
          .catch((error: unknown) => {
            // ย้อนไม่ได้เพราะถูกแก้ต่อ: หน้าจออาจไม่ตรงกับข้อมูลแล้ว โหลดใหม่ให้ตรง
            refresh();
            toast.error(errorMessage(error));
          });
      },
    },
  };
}

/**
 * "เลิกทำ" ของ "ไม่ใช่ (ชื่อ)" ต่อข้อเสนอของ AI: ลบคำแจ้งของคู่ ใบหน้า–บุคคล (`restore_suggestions`) ใบหน้ากลับไปเป็นข้อเสนอตามเดิม
 * คู่ที่เคยแจ้งไว้ไม่ถูกเสนอ จึงไม่มีคำแจ้งเก่าของคู่เดียวกันให้ลบเกิน
 */
export function undoRejection(faceIds: Id[], personId: Id, undone: string, refresh: () => void): ExternalToast {
  return {
    duration: 10_000,
    action: {
      label: 'เลิกทำ',
      onClick: () => {
        void call('restore_suggestions', { faceIds, personId })
          .then(() => {
            refresh();
            toast.success(undone);
          })
          .catch((error: unknown) => {
            refresh();
            toast.error(errorMessage(error));
          });
      },
    },
  };
}
