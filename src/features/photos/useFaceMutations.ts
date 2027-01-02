import { useMutation, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import type { PersonChoice } from '@/features/people/PersonPicker';
import { errorMessage, formatCount, newRequestId } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { FaceBox, Id } from '@/lib/ipc/types';
import { invalidatePeopleData, qk } from '@/lib/queries';
import { undoFaceEdit, undoRejection } from './undoFaceEdit';

function choiceArgs(choice: PersonChoice): { personId?: Id; newPersonName?: string } {
  return choice.kind === 'existing' ? { personId: choice.person.id } : { newPersonName: choice.name };
}

function choiceName(choice: PersonChoice): string {
  return choice.kind === 'existing' ? choice.person.displayName : choice.name;
}

/** คำสั่งแก้ตัวตนระดับใบหน้าในรูปหนึ่งใบ: แสดงผลสำเร็จหลัง backend ยืนยันเท่านั้น · ทุกคำสั่งที่เปลี่ยนชื่อของใบหน้ามี "เลิกทำ" ในแถบแจ้งผล */
export function useFaceMutations(photoId: Id) {
  const qc = useQueryClient();
  const refresh = () => {
    void qc.invalidateQueries({ queryKey: qk.photo(photoId) });
    invalidatePeopleData(qc);
  };
  const onError = (error: unknown) => toast.error(errorMessage(error));

  const createManual = useMutation({
    mutationFn: (args: { requestId: Id; bbox: FaceBox['bbox']; choice: PersonChoice }) =>
      call('create_manual_face', { requestId: args.requestId, photoId, bbox: args.bbox, ...choiceArgs(args.choice) }),
    onSuccess: (_result, args) => {
      refresh();
      toast.success(`บันทึกใบหน้าของ ${choiceName(args.choice)} แล้ว ค้นรูปนี้จากชื่อได้ทันที`);
    },
    onError,
  });

  const assign = useMutation({
    mutationFn: (args: { faceId: Id; choice: PersonChoice }) =>
      call('assign_faces', { requestId: newRequestId(), faceIds: [args.faceId], ...choiceArgs(args.choice) }),
    onSuccess: (result, args) => {
      refresh();
      toast.success(`กำหนดใบหน้านี้เป็น ${choiceName(args.choice)} แล้ว`, undoFaceEdit(result, 'เลิกทำแล้ว ใบหน้านี้กลับไปเป็นอย่างก่อนกำหนดชื่อ', refresh));
    },
    onError,
  });

  /** "ใช่" ต่อข้อเสนอของ AI: กลายเป็นคำยืนยันของผู้ใช้เฉพาะใบหน้านี้ */
  const confirmSuggestion = useMutation({
    mutationFn: (face: FaceBox) => {
      if (!face.suggestion) throw new Error('ใบหน้านี้ไม่มีข้อเสนอให้ยืนยัน');
      return call('assign_faces', { requestId: newRequestId(), faceIds: [face.id], personId: face.suggestion.person.id });
    },
    onSuccess: (result, face) => {
      refresh();
      toast.success(`ยืนยันว่าใบหน้านี้คือ ${face.suggestion?.person.displayName ?? 'บุคคลที่เสนอ'} แล้ว`, undoFaceEdit(result, 'เลิกทำแล้ว ใบหน้านี้กลับไปเป็นข้อเสนอที่ยังไม่ได้ยืนยัน', refresh));
    },
    onError,
  });

  /** "ไม่ใช่" ต่อข้อเสนอของ AI: จำไว้ไม่เสนอคู่นี้ซ้ำ ใบหน้ายังอยู่ให้ตั้งชื่อเป็นคนอื่น */
  const rejectSuggestion = useMutation({
    mutationFn: (face: FaceBox) => {
      if (!face.suggestion) throw new Error('ใบหน้านี้ไม่มีข้อเสนอให้ปฏิเสธ');
      return call('reject_suggestions', { faceIds: [face.id], personId: face.suggestion.person.id });
    },
    onSuccess: (_result, face) => {
      refresh();
      const person = face.suggestion?.person;
      toast.success(
        `จะไม่เสนอ ${person?.displayName ?? 'บุคคลนี้'} ให้ใบหน้านี้อีก ตั้งชื่อเป็นคนอื่นได้`,
        person ? undoRejection([face.id], person.id, `เลิกทำแล้ว ${person.displayName} กลับมาเป็นข้อเสนอของใบหน้านี้`, refresh) : {},
      );
    },
    onError,
  });

  const unassign = useMutation({
    mutationFn: (face: FaceBox) => call('unassign_faces', { faceIds: [face.id] }),
    onSuccess: (result, face) => {
      refresh();
      const previous = face.person;
      toast.success(
        previous ? `เอา ${previous.displayName} ออกจากใบหน้านี้แล้ว กรอบใบหน้ายังอยู่` : 'เอาชื่อออกจากใบหน้านี้แล้ว',
        undoFaceEdit(result, previous ? `คืน ${previous.displayName} ให้ใบหน้านี้แล้ว` : 'คืนชื่อเดิมให้ใบหน้านี้แล้ว', refresh),
      );
    },
    onError,
  });

  /** เอากรอบออก: ใบเดียวหรือหลายใบเป็นรายการเดียว "เลิกทำ" ครั้งเดียวได้คืนทั้งหมด (DECISIONS ข้อ 95) */
  const ignore = useMutation({
    mutationFn: (faces: FaceBox[]) => call('ignore_faces', { faceIds: faces.map((face) => face.id) }),
    onSuccess: (result, faces) => {
      refresh();
      const count = formatCount(faces.length);
      toast.success(
        faces.length === 1 ? 'เอากรอบนี้ออกแล้ว' : `เอา ${count} กรอบออกแล้ว`,
        undoFaceEdit(result, faces.length === 1 ? 'นำกรอบกลับมาแล้ว' : `นำ ${count} กรอบกลับมาแล้ว`, refresh),
      );
    },
    onError,
  });

  const setPersonCover = useMutation({
    mutationFn: (args: { personId: Id; faceId: Id }) => call('set_person_cover', args),
    onSuccess: (person) => {
      refresh();
      toast.success(`เปลี่ยนรูปหลักของ ${person.displayName} แล้ว`);
    },
    onError,
  });

  return { createManual, assign, confirmSuggestion, rejectSuggestion, unassign, ignore, setPersonCover };
}
