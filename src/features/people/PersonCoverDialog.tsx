import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { Check, ScanFace } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { EmptyState, ErrorState, LoadingBlock } from '@/components/ui/Feedback';
import { cn } from '@/lib/cn';
import { errorMessage, formatCount } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { Id, PersonSummary } from '@/lib/ipc/types';
import { invalidatePeopleData } from '@/lib/queries';
import { FaceAvatar } from './FaceAvatar';

/** ใบหน้าที่แสดงต่อครั้ง (หน้าที่ชัดและใหญ่มาก่อน) */
const STEP = 60;

/** เลือกรูปหลักของบุคคลจากใบหน้าที่ยืนยันแล้ว (DECISIONS ข้อ 92) — กดที่รูปใหญ่ในหน้าบุคคล */
export function PersonCoverDialog({ person, onClose }: { person: PersonSummary; onClose: () => void }) {
  const qc = useQueryClient();
  const [choice, setChoice] = useState<Id | null>(null);
  const [limit, setLimit] = useState(STEP);
  const faces = useQuery({ queryKey: ['people', 'faces', person.id], queryFn: () => call('list_person_faces', { personId: person.id }) });
  const save = useMutation({
    mutationFn: (faceId: Id) => call('set_person_cover', { personId: person.id, faceId }),
    onSuccess: () => {
      invalidatePeopleData(qc);
      toast.success(`เปลี่ยนรูปหลักของ ${person.displayName} แล้ว`);
      onClose();
    },
    onError: (error) => toast.error(errorMessage(error)),
  });
  const all = faces.data ?? [];
  const rest = all.length - limit;

  return (
    <Dialog
      open
      onOpenChange={(next) => !next && !save.isPending && onClose()}
      title={`เลือกรูปหลักของ ${person.displayName}`}
      size="lg"
      dismissible={!save.isPending}
      footer={
        <>
          <Button onClick={onClose} disabled={save.isPending}>
            ยกเลิก
          </Button>
          <Button variant="primary" disabled={!choice || choice === person.coverFaceId} busy={save.isPending} onClick={() => choice && save.mutate(choice)} data-testid="person-cover-save">
            ใช้รูปนี้
          </Button>
        </>
      }
    >
      <div data-testid="person-cover-dialog">
        {faces.isPending ? (
          <LoadingBlock label="กำลังโหลดใบหน้า…" />
        ) : faces.isError ? (
          <ErrorState error={faces.error} title="โหลดใบหน้าไม่สำเร็จ" onRetry={() => void faces.refetch()} />
        ) : all.length === 0 ? (
          <EmptyState icon={<ScanFace aria-hidden />} title="ยังไม่มีใบหน้าที่ยืนยันแล้ว" description="เปิดรูปที่มีคนนี้ แล้วกด “ใช่” หรือระบุชื่อให้ใบหน้าก่อน จึงเลือกเป็นรูปหลักได้" />
        ) : (
          <>
            <div className="grid grid-cols-[repeat(auto-fill,minmax(104px,1fr))] gap-2.5 p-0.5" role="radiogroup" aria-label="ใบหน้าที่ใช้เป็นรูปหลักได้">
              {all.slice(0, limit).map((face) => {
                const active = choice === face.faceId;
                const current = person.coverFaceId === face.faceId;
                return (
                  <button
                    key={face.faceId}
                    type="button"
                    role="radio"
                    aria-checked={active}
                    aria-label={`${face.filename} · ${face.eventTitle}${current ? ' (รูปหลักตอนนี้)' : ''}`}
                    title={`${face.filename} · ${face.eventTitle}`}
                    onClick={() => setChoice(face.faceId)}
                    onDoubleClick={() => !current && !save.isPending && save.mutate(face.faceId)}
                    className={cn(
                      'relative aspect-square overflow-hidden rounded-xl bg-sunken outline-none focus-visible:ring-2 focus-visible:ring-[var(--action)]',
                      active ? 'ring-[3px] ring-[var(--action)]' : 'hover:brightness-95',
                    )}
                    data-testid="person-cover-face"
                    data-face-id={face.faceId}
                  >
                    <FaceAvatar asset={`face/${face.faceId}`} name="" decorative shape="square" className="size-full" />
                    {active ? (
                      <span className="absolute inset-x-0 bottom-0 flex items-center justify-center gap-1 bg-[var(--action)] py-0.5 text-[12px] font-bold text-on-action">
                        <Check className="size-3.5" aria-hidden /> เลือกรูปนี้
                      </span>
                    ) : (
                      current && <span className="absolute inset-x-0 bottom-0 bg-black/70 py-0.5 text-center text-[12px] font-semibold text-white">รูปหลักตอนนี้</span>
                    )}
                  </button>
                );
              })}
            </div>
            {rest > 0 && (
              <div className="flex justify-center pt-3">
                <Button size="sm" onClick={() => setLimit(limit + STEP * 2)}>
                  แสดงเพิ่ม (เหลือ {formatCount(rest)})
                </Button>
              </div>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}
