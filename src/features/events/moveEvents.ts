import { useMutation, useQueryClient, type QueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { errorMessage, formatCount } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { EventKind, Id } from '@/lib/ipc/types';
import { invalidatePeopleData } from '@/lib/queries';
import { KIND } from './eventKind';

function setKind(qc: QueryClient, eventIds: Id[], kind: EventKind) {
  return call('set_event_kind', { eventIds, kind }).finally(() => invalidatePeopleData(qc));
}

/** ย้ายไปเป็นงานแต่งภาพ หรือกลับเป็นกิจกรรม (DECISIONS ข้อ 102): เปลี่ยนเฉพาะว่านับเป็นอะไร จึงทำทันทีและเลิกทำได้ ไม่ต้องถามยืนยัน */
export function useMoveEvents() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ events, kind }: { events: { id: Id; title: string }[]; kind: EventKind }) =>
      setKind(
        qc,
        events.map((event) => event.id),
        kind,
      ),
    onSuccess: (result, { events, kind }) => {
      const from = kind === 'edit' ? 'event' : 'edit';
      const what = events.length === 1 ? `“${events[0]?.title ?? ''}”` : `${formatCount(events.length)} ${KIND[from].unit}`;
      toast.success(`ย้าย ${what} ไป${KIND[kind].noun}แล้ว`, {
        duration: 10_000,
        action: {
          label: 'เลิกทำ',
          onClick: () => void setKind(qc, result.eventIds, from).catch((error: unknown) => toast.error(errorMessage(error))),
        },
      });
    },
    onError: (error) => toast.error(errorMessage(error)),
  });
}

/** ทำเครื่องหมายว่างานแต่งภาพเสร็จแล้ว หรือกลับมาทำต่อ */
export function useFinishJob() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ event, finished }: { event: { id: Id; title: string }; finished: boolean }) => call('set_edit_job_finished', { eventId: event.id, finished }),
    onSuccess: (_, { event, finished }) => {
      void qc.invalidateQueries({ queryKey: ['events'] });
      void qc.invalidateQueries({ queryKey: ['summary'] });
      toast.success(finished ? `ย้าย “${event.title}” ไป “เสร็จแล้ว”` : `“${event.title}” กลับมาอยู่ใน “กำลังทำ”`);
    },
    onError: (error) => toast.error(errorMessage(error)),
  });
}
