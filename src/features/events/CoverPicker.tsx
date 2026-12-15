import { useEffect, useMemo, useRef, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { Check, ImageOff } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { EmptyState, ErrorState, LoadingBlock } from '@/components/ui/Feedback';
import { PhotoThumb } from '@/features/photos/PhotoThumb';
import { cn } from '@/lib/cn';
import { errorMessage, formatCount } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { EventSummary, Id } from '@/lib/ipc/types';
import { PHOTO_PAGE_SIZE, usePhotoList, type PhotoQuery } from '@/lib/queries';

type CoverEvent = Pick<EventSummary, 'id' | 'title' | 'coverPhotoId'>;

/**
 * เลือกภาพปกของกิจกรรมจากรูปในงานนั้น — เปิดได้จากภาพปกในหน้ากิจกรรมและจากเมนูบนการ์ด
 * ภาพปกเป็นข้อมูลของคลัง ไม่เขียนอะไรลงไฟล์ต้นฉบับ · การ์ดเลื่อนภาพให้หน้าคนอยู่ในกรอบเอง (`coverFocus`)
 */
export function CoverPickerDialog({ event, open, onOpenChange }: { event: CoverEvent; open: boolean; onOpenChange: (open: boolean) => void }) {
  // เนื้อหาอยู่ใน component แยก: ปิดแล้วเปิดใหม่ = เริ่มเลือกใหม่ และไม่ค้นรูปจนกว่าจะเปิด (การ์ดทุกใบมีกล่องนี้)
  return open ? <CoverPicker event={event} onClose={() => onOpenChange(false)} /> : null;
}

function CoverPicker({ event, onClose }: { event: CoverEvent; onClose: () => void }) {
  const qc = useQueryClient();
  const [choice, setChoice] = useState<Id | null>(null);
  const query = useMemo<PhotoQuery>(
    () => ({ eventIds: [event.id], personIds: [], personMode: 'all', faceFilter: 'any', sort: 'taken_asc', limit: PHOTO_PAGE_SIZE }),
    [event.id],
  );
  const photos = usePhotoList(query);
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = photos;

  // เลื่อนถึงท้ายรายการแล้วโหลดหน้าถัดไปเอง
  const sentinel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = sentinel.current;
    if (!el || !hasNextPage) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting) && !isFetchingNextPage) void fetchNextPage();
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [hasNextPage, isFetchingNextPage, fetchNextPage, photos.items.length]);

  const save = useMutation({
    mutationFn: (photoId: Id) => call('set_event_cover', { eventId: event.id, photoId }),
    onSuccess: (updated) => {
      void qc.invalidateQueries({ queryKey: ['events'] });
      toast.success(`เปลี่ยนภาพปกของ ${updated.title} แล้ว`);
      onClose();
    },
    onError: (error) => toast.error(errorMessage(error)),
  });

  return (
    <Dialog
      open
      onOpenChange={(next) => !next && !save.isPending && onClose()}
      title="เลือกภาพปก"
      description={`รูปในกิจกรรม ${event.title} — แอปเลื่อนภาพบนการ์ดให้หน้าคนอยู่ในกรอบเอง ไม่แตะไฟล์ต้นฉบับ`}
      size="xl"
      dismissible={!save.isPending}
      footer={
        <>
          <Button onClick={onClose} disabled={save.isPending}>
            ยกเลิก
          </Button>
          <Button variant="primary" disabled={!choice || choice === event.coverPhotoId} busy={save.isPending} onClick={() => choice && save.mutate(choice)} data-testid="cover-picker-save">
            ใช้เป็นภาพปก
          </Button>
        </>
      }
    >
      <div data-testid="cover-picker">
        {photos.isPending ? (
          <LoadingBlock label="กำลังโหลดรูปของกิจกรรม…" />
        ) : photos.isError ? (
          <ErrorState error={photos.error} title="โหลดรูปของกิจกรรมไม่สำเร็จ" onRetry={() => void photos.refetch()} />
        ) : photos.items.length === 0 ? (
          <EmptyState icon={<ImageOff aria-hidden />} title="กิจกรรมนี้ยังไม่มีรูป" description="เมื่อมีรูปในกิจกรรมแล้ว กลับมาเลือกภาพปกได้ที่นี่" />
        ) : (
          <>
            <p className="mb-2 text-[13px] text-muted" aria-live="polite">
              {formatCount(photos.total)} รูป · คลิกรูปที่ต้องการ แล้วกด “ใช้เป็นภาพปก”
            </p>
            <div className="grid grid-cols-[repeat(auto-fill,minmax(132px,1fr))] gap-2 p-0.5" role="radiogroup" aria-label="รูปที่ใช้เป็นภาพปกได้">
              {photos.items.map((photo) => {
                const active = choice === photo.id;
                const current = event.coverPhotoId === photo.id;
                return (
                  <button
                    key={photo.id}
                    type="button"
                    role="radio"
                    aria-checked={active}
                    aria-label={`ใช้ ${photo.filename} เป็นภาพปก${current ? ' (ภาพปกตอนนี้)' : ''}`}
                    title={photo.filename}
                    disabled={photo.thumbStatus !== 'ready'}
                    onClick={() => setChoice(photo.id)}
                    onDoubleClick={() => !current && save.mutate(photo.id)}
                    className={cn(
                      'relative aspect-[3/2] overflow-hidden rounded-lg bg-sunken outline-none focus-visible:ring-2 focus-visible:ring-[var(--action)] disabled:opacity-60',
                      active ? 'ring-[3px] ring-[var(--action)]' : 'hover:brightness-95',
                    )}
                    data-testid="cover-picker-photo"
                    data-photo-id={photo.id}
                  >
                    <PhotoThumb photo={photo} className="size-full" />
                    {active ? (
                      <span className="absolute inset-x-0 bottom-0 flex items-center justify-center gap-1 bg-[var(--action)] py-0.5 text-[12px] font-bold text-on-action">
                        <Check className="size-3.5" aria-hidden /> เลือกรูปนี้
                      </span>
                    ) : (
                      current && <span className="absolute inset-x-0 bottom-0 bg-black/70 py-0.5 text-center text-[12px] font-semibold text-white">ภาพปกตอนนี้</span>
                    )}
                  </button>
                );
              })}
            </div>
            {hasNextPage && (
              <div ref={sentinel} className="flex justify-center py-3">
                <Button size="sm" busy={isFetchingNextPage} onClick={() => void fetchNextPage()}>
                  โหลดรูปเพิ่ม
                </Button>
              </div>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}
