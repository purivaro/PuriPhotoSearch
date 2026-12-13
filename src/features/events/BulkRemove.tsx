import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { CloudOff, FolderMinus, X } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { ConfirmDialog } from '@/components/ui/Dialog';
import { errorMessage, formatCount } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { EventSummary, Id } from '@/lib/ipc/types';
import { invalidatePeopleData } from '@/lib/queries';

interface Outcome {
  done: { id: Id; title: string }[];
  failed: { title: string; reason: string }[];
}

/** เปลี่ยนสถานะทีละกิจกรรมตามลำดับ (คำสั่งเดิม `set_event_archived`) — ตัวที่ไม่สำเร็จไม่หยุดตัวที่เหลือ */
async function setArchived(events: { id: Id; title: string }[], archived: boolean): Promise<Outcome> {
  const outcome: Outcome = { done: [], failed: [] };
  for (const event of events) {
    try {
      await call('set_event_archived', { eventId: event.id, archived });
      outcome.done.push({ id: event.id, title: event.title });
    } catch (error) {
      outcome.failed.push({ title: event.title, reason: errorMessage(error) });
    }
  }
  return outcome;
}

function failureText(failed: Outcome['failed']): string {
  const first = failed[0];
  if (!first) return '';
  return failed.length === 1 ? `“${first.title}”: ${first.reason}` : `${formatCount(failed.length)} กิจกรรม เช่น “${first.title}”: ${first.reason}`;
}

/**
 * แถบของกิจกรรมที่เลือกในหน้ารายการกิจกรรม: นำออกจากคลังพร้อมกันหลายกิจกรรม (DECISIONS ข้อ 62)
 * ยืนยันครั้งเดียว แจ้งผลครั้งเดียว และ "เลิกทำ" ครั้งเดียวนำกลับเฉพาะกิจกรรมที่นำออกสำเร็จ
 */
export function EventSelectionBar({
  selected,
  visibleCount,
  missingCount,
  onSelectVisible,
  onSelectMissing,
  onClear,
}: {
  /** กิจกรรมที่เลือกและยังแสดงอยู่ในรายการ */
  selected: EventSummary[];
  visibleCount: number;
  /** กิจกรรมที่แสดงอยู่และโฟลเดอร์ไม่พร้อม */
  missingCount: number;
  onSelectVisible: () => void;
  onSelectMissing: () => void;
  onClear: () => void;
}) {
  const qc = useQueryClient();
  const [asking, setAsking] = useState(false);
  const photoCount = selected.reduce((sum, event) => sum + event.photoCount, 0);
  const withFolder = selected.filter((event) => event.sourceAvailable).length;
  const missingSelected = selected.length - withFolder;

  const restore = async (events: { id: Id; title: string }[]) => {
    const outcome = await setArchived(events, false);
    invalidatePeopleData(qc);
    if (outcome.failed.length > 0) toast.error(`นำกลับเข้าคลังไม่สำเร็จ ${failureText(outcome.failed)}`);
    if (outcome.done.length > 0) toast.success(`นำ ${formatCount(outcome.done.length)} กิจกรรมกลับเข้าคลังแล้ว รูปกลับมาพร้อมชื่อบุคคลเดิม`);
  };

  const remove = useMutation({
    mutationFn: () => setArchived(selected, true),
    onSuccess: (outcome) => {
      setAsking(false);
      invalidatePeopleData(qc);
      onClear();
      const failed = outcome.failed.length > 0 ? ` · นำออกไม่สำเร็จ ${failureText(outcome.failed)}` : '';
      if (outcome.done.length === 0) {
        toast.error(`ไม่ได้นำกิจกรรมใดออก${failed}`);
        return;
      }
      toast[outcome.failed.length > 0 ? 'warning' : 'success'](`นำ ${formatCount(outcome.done.length)} กิจกรรมออกจากคลังแล้ว ไฟล์ในเครื่องไม่ถูกแตะ${failed}`, {
        duration: 12_000,
        action: { label: 'เลิกทำ', onClick: () => void restore(outcome.done) },
      });
    },
    onError: (error) => toast.error(errorMessage(error)),
  });

  if (selected.length === 0) return null;
  return (
    <div className="sticky bottom-4 z-10 mt-4" data-testid="event-selection-bar">
      <div role="region" aria-label="กิจกรรมที่เลือก" className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-2xl border border-brand-line bg-surface px-4 py-3 shadow-pop">
        <div className="min-w-[min(100%,220px)] flex-1">
          <p className="text-[15px] font-bold text-ink" aria-live="polite" data-testid="event-selection-count">
            เลือก {formatCount(selected.length)} กิจกรรม
          </p>
          <p className="text-[13px] text-muted">
            รวม {formatCount(photoCount)} รูป{missingSelected > 0 ? ` · โฟลเดอร์ไม่พร้อม ${formatCount(missingSelected)} กิจกรรม` : ''}
          </p>
        </div>
        {selected.length < visibleCount && (
          <Button size="sm" variant="ghost" onClick={onSelectVisible} data-testid="event-select-visible">
            เลือกทั้งหมดที่แสดง ({formatCount(visibleCount)})
          </Button>
        )}
        {missingCount > missingSelected && (
          <Button size="sm" variant="ghost" icon={<CloudOff className="size-4" aria-hidden />} onClick={onSelectMissing} data-testid="event-select-missing">
            เลือกที่โฟลเดอร์ไม่พร้อม ({formatCount(missingCount)})
          </Button>
        )}
        <Button size="sm" icon={<X className="size-4" aria-hidden />} onClick={onClear} data-testid="event-selection-clear">
          ล้างที่เลือก
        </Button>
        <Button variant="danger" icon={<FolderMinus className="size-4" aria-hidden />} onClick={() => setAsking(true)} data-testid="event-selection-remove">
          นำออกจากคลัง…
        </Button>
      </div>
      <ConfirmDialog
        open={asking}
        onOpenChange={(open) => !open && !remove.isPending && setAsking(false)}
        title={`นำ ${formatCount(selected.length)} กิจกรรมออกจากคลัง?`}
        description={
          <div data-testid="event-bulk-remove-effects">
            <ul className="list-disc space-y-1.5 pl-5">
              <li>รูปรวม {formatCount(photoCount)} รูปของกิจกรรมเหล่านี้จะไม่อยู่ในผลค้นหา หน้าบุคคล และคิวตรวจสอบใบหน้า</li>
              <li>ไม่ลบไฟล์ในเครื่อง และชื่อบุคคลที่ตั้งไว้บนรูปเหล่านี้ถูกเก็บไว้</li>
              <li>นำกลับได้ที่ กิจกรรม › กิจกรรมที่นำออก หรือเพิ่มโฟลเดอร์เดิมอีกครั้ง</li>
              {withFolder > 0 && (
                <li data-testid="event-bulk-remove-with-folder">
                  <b>{formatCount(withFolder)} กิจกรรมยังมีโฟลเดอร์อยู่ในเครื่อง</b> — นำออกได้ แต่ตรวจให้แน่ใจว่าตั้งใจนำออก
                </li>
              )}
              {missingSelected > 0 && <li>ถ้าโฟลเดอร์อยู่ในไดรฟ์ที่ถอดไว้ ไม่ต้องนำออก — ต่อไดรฟ์กลับแล้วใช้ได้ตามเดิม</li>}
            </ul>
            <ul className="scroll-thin mt-3 max-h-[168px] space-y-1 overflow-y-auto rounded-lg border border-line bg-sunken px-3 py-2 text-[13px] text-ink" aria-label="กิจกรรมที่จะนำออก">
              {selected.map((event) => (
                <li key={event.id} className="flex items-baseline justify-between gap-3">
                  <span className="min-w-0 truncate">{event.title}</span>
                  <span className="shrink-0 text-muted">
                    {formatCount(event.photoCount)} รูป{event.sourceAvailable ? '' : ' · โฟลเดอร์ไม่พร้อม'}
                  </span>
                </li>
              ))}
            </ul>
          </div>
        }
        confirmLabel={`นำออก ${formatCount(selected.length)} กิจกรรม`}
        tone="danger"
        busy={remove.isPending}
        onConfirm={() => remove.mutate()}
      />
    </div>
  );
}
