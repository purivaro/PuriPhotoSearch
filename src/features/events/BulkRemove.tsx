import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { ArchiveRestore, CloudOff, FolderMinus, ImageMinus, X } from 'lucide-react';
import { useSelectAll } from '@/app/navigation';
import { Button } from '@/components/ui/Button';
import { ConfirmDialog } from '@/components/ui/Dialog';
import { errorMessage, formatCount } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { EventKind, EventSummary, Id } from '@/lib/ipc/types';
import { invalidatePeopleData } from '@/lib/queries';
import { KIND } from './eventKind';
import { EventTagsButton } from './EventTags';

interface Outcome {
  done: { id: Id; title: string }[];
  failed: { title: string; reason: string }[];
}

/**
 * เปลี่ยนสถานะของทุกกิจกรรมในคำสั่งเดียว (`set_events_archived`: ธุรกรรมเดียว หน้าจอโหลดข้อมูลใหม่รอบเดียว —
 * ทีละกิจกรรม 203 งานในหน้าต่างแอปใช้ 26 วินาที เพราะทุกงานทำให้หน้าจอโหลดใหม่) · กิจกรรมที่ไม่พบไม่หยุดตัวที่เหลือ
 */
async function setArchived(events: { id: Id; title: string }[], archived: boolean): Promise<Outcome> {
  const result = await call('set_events_archived', { eventIds: events.map((event) => event.id), archived });
  const missing = new Set(result.missing);
  return {
    done: events.filter((event) => !missing.has(event.id)).map((event) => ({ id: event.id, title: event.title })),
    failed: events.filter((event) => missing.has(event.id)).map((event) => ({ title: event.title, reason: 'ไม่พบกิจกรรมนี้ในคลังแล้ว' })),
  };
}

interface MissingOutcome {
  /** กิจกรรมที่ตรวจไฟล์สำเร็จ */
  checked: number;
  /** กิจกรรมที่มีรูปถูกนำออก */
  affected: number;
  removed: number;
  unchecked: number;
  /** กิจกรรมที่ไม่เหลือรูปแล้วหลังนำออก */
  emptied: Id[];
  failed: Outcome['failed'];
}

/** ตรวจไฟล์แล้วนำรูปที่ไม่พบไฟล์ออกทีละกิจกรรม (คำสั่งเดิม `remove_missing_photos` — ตรวจดิสก์ตอนสั่ง) */
async function removeMissing(events: EventSummary[]): Promise<MissingOutcome> {
  const outcome: MissingOutcome = { checked: 0, affected: 0, removed: 0, unchecked: 0, emptied: [], failed: [] };
  for (const event of events) {
    try {
      const result = await call('remove_missing_photos', { eventId: event.id });
      outcome.checked += 1;
      outcome.removed += result.removed;
      outcome.unchecked += result.unchecked;
      if (result.removed > 0) outcome.affected += 1;
      if (result.removed > 0 && result.remaining === 0) outcome.emptied.push(event.id);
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
 * อีกคำสั่งหนึ่งสำหรับโฟลเดอร์ที่ยังอยู่: ตรวจไฟล์ของกิจกรรมที่เลือกแล้วนำเฉพาะรูปที่ไม่พบไฟล์ออก
 */
export function EventSelectionBar({
  selected,
  visibleCount,
  missingCount,
  onSelectVisible,
  onSelectMissing,
  onSelect,
}: {
  /** กิจกรรมที่เลือกและยังแสดงอยู่ในรายการ */
  selected: EventSummary[];
  visibleCount: number;
  /** กิจกรรมที่แสดงอยู่และไม่พบโฟลเดอร์ (ไม่นับที่ไดรฟ์ไม่ได้ต่อ — ไม่ใช่ของที่ควรนำออก) */
  missingCount: number;
  onSelectVisible: () => void;
  onSelectMissing: () => void;
  /** แทนที่เลือกอยู่ด้วยชุดนี้ (ชุดว่าง = ล้าง) */
  onSelect: (ids: Id[]) => void;
}) {
  const qc = useQueryClient();
  useSelectAll(onSelectVisible);
  const onClear = () => onSelect([]);
  const [asking, setAsking] = useState(false);
  const [askingMissing, setAskingMissing] = useState(false);
  const photoCount = selected.reduce((sum, event) => sum + event.photoCount, 0);
  const withFolder = selected.filter((event) => event.sourceAvailable).length;
  const missingSelected = selected.length - withFolder;

  const restore = async (events: { id: Id; title: string }[]) => {
    try {
      const outcome = await setArchived(events, false);
      if (outcome.failed.length > 0) toast.error(`นำกลับเข้าคลังไม่สำเร็จ ${failureText(outcome.failed)}`);
      if (outcome.done.length > 0) toast.success(`นำ ${formatCount(outcome.done.length)} กิจกรรมกลับเข้าคลังแล้ว รูปกลับมาพร้อมชื่อบุคคลเดิม`);
    } catch (error) {
      // คำสั่งชุดเดียวล้มทั้งชุดได้ (ต่างจากการวนทีละกิจกรรมเดิม): "เลิกทำ" ที่ไม่สำเร็จต้องบอก ไม่เงียบ
      toast.error(`นำกลับเข้าคลังไม่สำเร็จ ${errorMessage(error)}`);
    }
    invalidatePeopleData(qc);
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

  // ตรวจได้เฉพาะกิจกรรมที่โฟลเดอร์ยังเปิดได้ (โฟลเดอร์ไม่อยู่ แยกไม่ออกว่ารูปถูกลบหรือไดรฟ์ไม่ได้ต่อ)
  const checkable = selected.filter((event) => event.sourceAvailable && event.photoCount > 0);
  const removeMissingPhotos = useMutation({
    mutationFn: () => removeMissing(checkable),
    onSuccess: (outcome) => {
      setAskingMissing(false);
      invalidatePeopleData(qc);
      // กิจกรรมที่ไม่เหลือรูปแล้วถูกเลือกค้างไว้ ให้กด "นำออกจากคลัง" ต่อได้เลย · ตรวจไม่ได้สักกิจกรรม = คงที่เลือกไว้ให้ลองใหม่
      if (outcome.checked > 0) onSelect(outcome.emptied);
      const failed = outcome.failed.length > 0 ? ` · ตรวจไม่สำเร็จ ${failureText(outcome.failed)}` : '';
      const unchecked = outcome.unchecked > 0 ? ` · ตรวจไฟล์ของ ${formatCount(outcome.unchecked)} รูปไม่ได้ (อาจไม่มีสิทธิ์อ่าน) จึงไม่ได้นำออก` : '';
      if (outcome.removed === 0) {
        if (outcome.checked === 0) toast.error(`ไม่ได้นำรูปใดออก${failed}`);
        else toast[failed || unchecked ? 'warning' : 'info'](`ไม่มีรูปที่ไฟล์หายใน ${formatCount(outcome.checked)} กิจกรรมที่ตรวจ${unchecked}${failed}`);
        return;
      }
      const emptied =
        outcome.emptied.length > 0 ? ` · ${formatCount(outcome.emptied.length)} กิจกรรมไม่เหลือรูป จึงเลือกค้างไว้ให้ กด “นำออกจากคลัง…” ต่อได้เลย` : '';
      toast[failed ? 'warning' : 'success'](
        `นำ ${formatCount(outcome.removed)} รูปที่ไม่พบไฟล์ออกจาก ${formatCount(outcome.affected)} กิจกรรมแล้ว${emptied}${unchecked}${failed}`,
        { duration: 12_000 },
      );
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
            รวม {formatCount(photoCount)} รูป{missingSelected > 0 ? ` · เปิดโฟลเดอร์ไม่ได้ ${formatCount(missingSelected)} กิจกรรม` : ''}
          </p>
        </div>
        {selected.length < visibleCount && (
          <Button size="sm" variant="ghost" onClick={onSelectVisible} data-testid="event-select-visible">
            เลือกทั้งหมดที่แสดง ({formatCount(visibleCount)})
          </Button>
        )}
        {missingCount > missingSelected && (
          <Button size="sm" variant="ghost" icon={<CloudOff className="size-4" aria-hidden />} onClick={onSelectMissing} data-testid="event-select-missing">
            เลือกที่ไม่พบโฟลเดอร์ ({formatCount(missingCount)})
          </Button>
        )}
        <Button size="sm" icon={<X className="size-4" aria-hidden />} onClick={onClear} data-testid="event-selection-clear">
          ล้างที่เลือก
        </Button>
        <EventTagsButton events={selected} size="md" testId="event-selection-tags">
          ติดป้าย
        </EventTagsButton>
        {checkable.length > 0 && (
          <Button icon={<ImageMinus className="size-4" aria-hidden />} onClick={() => setAskingMissing(true)} data-testid="event-selection-remove-missing">
            นำรูปที่หายออก…
          </Button>
        )}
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
                    {formatCount(event.photoCount)} รูป{event.sourceAvailable ? '' : event.sourceOffline ? ' · ไดรฟ์ไม่ได้ต่อ' : ' · ไม่พบโฟลเดอร์'}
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
      <ConfirmDialog
        open={askingMissing}
        onOpenChange={(open) => !open && !removeMissingPhotos.isPending && setAskingMissing(false)}
        title={`ตรวจ ${formatCount(checkable.length)} กิจกรรม แล้วนำรูปที่ไม่พบไฟล์ออก?`}
        description={
          <ul className="list-disc space-y-1.5 pl-5" data-testid="event-bulk-remove-missing-effects">
            <li>แอปจะตรวจไฟล์ของทุกรูปในกิจกรรมที่เลือกตอนนี้ แล้วนำออกเฉพาะรูปที่ไม่พบไฟล์ รูปที่ยังมีไฟล์ไม่ถูกแตะ</li>
            <li>ไม่ลบไฟล์ใด และชื่อบุคคลบนรูปที่นำออกถูกเก็บไว้</li>
            <li>ถ้าไฟล์กลับมาที่เดิม กด “ตรวจรูปใหม่” ในกิจกรรมนั้น รูปจะกลับเข้าคลังพร้อมชื่อบุคคลเดิม</li>
            {missingSelected > 0 && (
              <li data-testid="event-bulk-remove-missing-skipped">
                <b>ข้าม {formatCount(missingSelected)} กิจกรรมที่เปิดโฟลเดอร์ไม่ได้</b> — แยกไม่ออกว่ารูปถูกลบหรือไดรฟ์ไม่ได้ต่ออยู่
              </li>
            )}
          </ul>
        }
        confirmLabel="ตรวจแล้วนำออก"
        tone="danger"
        busy={removeMissingPhotos.isPending}
        onConfirm={() => removeMissingPhotos.mutate()}
      />
    </div>
  );
}

/**
 * แถบของกิจกรรมที่เลือกในรายการ "กิจกรรมที่นำออก": นำกลับเข้าคลังพร้อมกันหลายกิจกรรม (DECISIONS ข้อ 68)
 * ยืนยันครั้งเดียว แจ้งผลครั้งเดียว · ไม่มี "เลิกทำ": การนำออกซ้ำด้วยมือทำให้กิจกรรมที่แอปนำออกให้ไม่กลับเข้าคลังเองเมื่อโฟลเดอร์กลับมา
 */
export function RestoreSelectionBar({
  kind = 'event',
  selected,
  totalCount,
  onSelectAll,
  onClear,
}: {
  kind?: EventKind;
  selected: EventSummary[];
  /** กิจกรรมที่นำออกทั้งหมดในรายการ */
  totalCount: number;
  onSelectAll: () => void;
  onClear: () => void;
}) {
  const { unit, noun } = KIND[kind];
  const qc = useQueryClient();
  useSelectAll(onSelectAll);
  const [asking, setAsking] = useState(false);
  const photoCount = selected.reduce((sum, event) => sum + event.photoCount, 0);
  // ไดรฟ์ไม่ได้ต่อ: ต่อกลับแล้วใช้ได้ตามเดิม · ไม่พบโฟลเดอร์: กลับเข้าคลังแบบ "เก็บไว้" แอปไม่นำออกเองซ้ำ
  const missing = selected.filter((event) => !event.sourceAvailable && !event.sourceOffline).length;
  const offline = selected.filter((event) => !event.sourceAvailable && event.sourceOffline).length;

  const restore = useMutation({
    mutationFn: () => setArchived(selected, false),
    onSuccess: (outcome) => {
      setAsking(false);
      invalidatePeopleData(qc);
      onClear();
      const failed = outcome.failed.length > 0 ? ` · นำกลับไม่สำเร็จ ${failureText(outcome.failed)}` : '';
      if (outcome.done.length === 0) toast.error(`ไม่ได้นำ${unit}ใดกลับ${failed}`);
      else toast[failed ? 'warning' : 'success'](`นำ ${formatCount(outcome.done.length)} ${unit}กลับเข้าคลังแล้ว รูปกลับมาพร้อมชื่อบุคคลเดิม${failed}`);
    },
    onError: (error) => toast.error(errorMessage(error)),
  });

  if (selected.length === 0) return null;
  return (
    <div className="sticky bottom-4 z-10 mt-4" data-testid="removed-selection-bar">
      <div role="region" aria-label="กิจกรรมที่เลือก" className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-2xl border border-brand-line bg-surface px-4 py-3 shadow-pop">
        <div className="min-w-[min(100%,220px)] flex-1">
          <p className="text-[15px] font-bold text-ink" aria-live="polite" data-testid="removed-selection-count">
            เลือก {formatCount(selected.length)} {unit}
          </p>
          <p className="text-[13px] text-muted">
            รวม {formatCount(photoCount)} รูป{missing > 0 ? ` · ไม่พบโฟลเดอร์ ${formatCount(missing)} ${unit}` : ''}
          </p>
        </div>
        {selected.length < totalCount && (
          <Button size="sm" variant="ghost" onClick={onSelectAll} data-testid="removed-selection-all">
            เลือกทั้งหมด ({formatCount(totalCount)})
          </Button>
        )}
        <Button size="sm" icon={<X className="size-4" aria-hidden />} onClick={onClear} data-testid="removed-selection-clear">
          ล้างที่เลือก
        </Button>
        <Button variant="primary" icon={<ArchiveRestore className="size-4" aria-hidden />} onClick={() => setAsking(true)} data-testid="removed-selection-restore">
          นำกลับ…
        </Button>
      </div>
      <ConfirmDialog
        open={asking}
        onOpenChange={(open) => !open && !restore.isPending && setAsking(false)}
        title={`นำ ${formatCount(selected.length)} ${unit}กลับเข้าคลัง?`}
        description={
          <ul className="list-disc space-y-1.5 pl-5" data-testid="removed-bulk-restore-effects">
            <li>{kind === 'event' ? `รูปรวม ${formatCount(photoCount)} รูปกลับเข้าผลค้นหาและหน้าบุคคล พร้อมชื่อบุคคลเดิม` : `รูปรวม ${formatCount(photoCount)} รูปกลับมาพร้อมการคัดและการแต่งที่ทำไว้`}</li>
            {missing > 0 && (
              <li data-testid="removed-bulk-restore-missing">
                <b>{formatCount(missing)} {unit}ไม่พบโฟลเดอร์ในเครื่อง</b> — กลับเข้าคลังพร้อมป้าย “ไม่พบโฟลเดอร์” เปิดรูปขนาดเต็มไม่ได้จนกว่าจะระบุตำแหน่งใหม่ของโฟลเดอร์ และแอปจะไม่นำ{unit}เหล่านี้ออกให้เองอีก
              </li>
            )}
            {offline > 0 && <li>{formatCount(offline)} {unit}อยู่ในไดรฟ์ที่ไม่ได้ต่ออยู่ — ต่อไดรฟ์กลับแล้วใช้ได้ตามเดิม</li>}
            <li>ไม่มีไฟล์ใดถูกแตะ · นำออกอีกครั้งได้จากหน้า{noun}</li>
          </ul>
        }
        confirmLabel={`นำกลับ ${formatCount(selected.length)} ${unit}`}
        busy={restore.isPending}
        onConfirm={() => restore.mutate()}
      />
    </div>
  );
}
