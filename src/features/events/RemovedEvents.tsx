import { useMemo, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { ArchiveRestore, Calendar, Check, Image as ImageIcon } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { cn } from '@/lib/cn';
import { formatCount, formatInstant, formatThaiDate } from '@/lib/format';
import type { EventKind, EventSummary, Id } from '@/lib/ipc/types';
import { RestoreSelectionBar } from './BulkRemove';
import { EventCover } from './EventCard';
import { KIND } from './eventKind';
import { sortEvents } from './eventSort';
import { restoreEvent } from './RemoveFromLibrary';

/** รายการกิจกรรมที่นำออก: นำกลับทีละกิจกรรมจากปุ่มในแถว หรือเลือกหลายกิจกรรม/ทั้งหมดแล้วนำกลับครั้งเดียว (DECISIONS ข้อ 68) */
export function RemovedEventList({ events, kind = 'event' }: { events: EventSummary[]; kind?: EventKind }) {
  const { unit } = KIND[kind];
  const sorted = useMemo(() => sortEvents(events, 'event_date'), [events]);
  const [picked, setPicked] = useState<ReadonlySet<Id>>(new Set());
  const selected = sorted.filter((event) => picked.has(event.id));
  const toggle = (id: Id) =>
    setPicked((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  const selectAll = () => setPicked(new Set(sorted.map((event) => event.id)));
  const clear = () => setPicked(new Set());
  return (
    <>
      <div className="mb-3 flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <p className="text-[14px] text-muted" data-testid="removed-event-count">
          {formatCount(sorted.length)} {unit} · เลือกหลาย{unit}แล้วนำกลับพร้อมกันได้
        </p>
        {/* เลือกแล้ว ปุ่มชุดนี้ย้ายไปอยู่ในแถบด้านล่าง (ตามจอไปด้วยเมื่อรายการยาว) */}
        {selected.length === 0 && (
          <Button size="sm" onClick={selectAll} data-testid="removed-select-all">
            เลือกทั้งหมด
          </Button>
        )}
      </div>
      <ul className="space-y-2.5" data-testid="removed-event-list">
        {sorted.map((event) => (
          <RemovedEventRow key={event.id} event={event} selected={picked.has(event.id)} onToggle={() => toggle(event.id)} />
        ))}
      </ul>
      <RestoreSelectionBar kind={kind} selected={selected} totalCount={sorted.length} onSelectAll={selectAll} onClear={clear} />
    </>
  );
}

/** กิจกรรมที่นำออกจากคลัง: เปิดดูไม่ได้ (ไม่อยู่ในคลัง) — บอกว่าเป็นงานไหน อยู่โฟลเดอร์ไหน แล้วนำกลับได้ */
function RemovedEventRow({ event, selected, onToggle }: { event: EventSummary; selected: boolean; onToggle: () => void }) {
  const qc = useQueryClient();
  const restore = useMutation({ mutationFn: () => restoreEvent(qc, event.id, event.title) });
  const date = formatThaiDate(event.eventDate);
  const auto = event.archivedReason === 'folder_deleted';
  const removedOn = formatInstant(event.archivedAt);
  return (
    <li
      className={cn('flex flex-wrap items-center gap-x-4 gap-y-3 rounded-card border bg-surface p-3 shadow-card', selected ? 'border-action' : 'border-line')}
      data-testid="removed-event"
      data-auto={auto || undefined}
      data-event-id={event.id}
    >
      <button
        type="button"
        role="checkbox"
        aria-checked={selected}
        aria-label={`เลือก ${event.title}`}
        data-testid="removed-event-select"
        onClick={onToggle}
        className={cn(
          'flex size-7 shrink-0 items-center justify-center rounded-md border-2',
          selected ? 'border-action bg-action text-on-action' : 'border-line-strong bg-surface text-transparent hover:border-action',
        )}
      >
        <Check className="size-4" strokeWidth={3} aria-hidden />
      </button>
      <div className="aspect-[3/2] w-[120px] shrink-0 overflow-hidden rounded-lg bg-sunken">
        <EventCover photoId={event.coverPhotoId} version={event.coverVersion} focus={event.coverFocus} boxAspect={3 / 2} className="opacity-80" />
      </div>
      <div className="min-w-[220px] flex-1">
        <p className="truncate text-[16px] font-bold text-ink">{event.title}</p>
        <p className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-[13.5px] text-muted">
          <span className="inline-flex items-center gap-1.5">
            <Calendar className="size-4" aria-hidden />
            {date ?? 'ยังไม่ระบุวันที่'}
          </span>
          <span className="inline-flex items-center gap-1.5">
            <ImageIcon className="size-4" aria-hidden />
            {formatCount(event.photoCount)} รูป
          </span>
          <span>{event.sourceAvailable ? 'โฟลเดอร์ยังอยู่ในเครื่อง' : event.sourceOffline ? 'ไดรฟ์ไม่ได้ต่ออยู่' : 'ไม่พบโฟลเดอร์ในเครื่อง'}</span>
        </p>
        {auto && (
          <p className="mt-1 text-[13px] text-muted" data-testid="removed-event-reason">
            แอปนำออกให้{removedOn ? `เมื่อ ${removedOn}` : ''} เพราะโฟลเดอร์ถูกลบหรือย้ายไปแล้ว · โฟลเดอร์กลับมาที่เดิมเมื่อไร กลับเข้าคลังเอง ·
            ย้ายโฟลเดอร์ไปที่อื่น: นำกลับเข้าคลัง แล้วเปิดเพื่อระบุตำแหน่งใหม่
          </p>
        )}
        {event.folderPath && (
          <p className="mt-0.5 truncate text-[12.5px] text-faint" title={event.folderPath}>
            {event.folderPath}
          </p>
        )}
      </div>
      <Button icon={<ArchiveRestore className="size-4" aria-hidden />} busy={restore.isPending} onClick={() => restore.mutate()} data-testid="removed-event-restore">
        นำกลับเข้าคลัง
      </Button>
    </li>
  );
}
