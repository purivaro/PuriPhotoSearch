import { useDeferredValue, useEffect, useMemo, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useSearchParams } from 'react-router';
import { ArchiveRestore, ArrowLeft, Calendar, CloudOff, FolderMinus, FolderPlus, Image as ImageIcon, ImageOff, Search, SearchX, Sparkles } from 'lucide-react';
import { AddFolderButton, Page, PageHeader, useDocumentTitle } from '@/app/PageLayout';
import { Button } from '@/components/ui/Button';
import { EmptyState, ErrorState, InlineNotice, LoadingBlock } from '@/components/ui/Feedback';
import { Select, TextInput } from '@/components/ui/Form';
import { formatCount, formatThaiDate } from '@/lib/format';
import { assetUrl } from '@/lib/ipc/client';
import type { EventSummary, Id } from '@/lib/ipc/types';
import { useEvents, useRemovedEvents } from '@/lib/queries';
import { EventSelectionBar } from './BulkRemove';
import { EVENT_GRID, EventCard } from './EventCard';
import { hasMissingPhotos, restoreEvent } from './RemoveFromLibrary';

type EventSort = 'event_date' | 'added' | 'title';

function sortEvents(events: EventSummary[], sort: EventSort): EventSummary[] {
  const list = [...events];
  // ตัวตัดสินสุดท้ายเป็น ID เสมอ งานไม่ทราบวันที่จึงมีตำแหน่งแน่นอน (ท้ายรายการ)
  const byId = (a: EventSummary, b: EventSummary) => a.id.localeCompare(b.id);
  if (sort === 'title') return list.sort((a, b) => a.title.localeCompare(b.title, 'th') || byId(a, b));
  if (sort === 'added') return list.sort((a, b) => b.createdAt.localeCompare(a.createdAt) || byId(a, b));
  return list.sort((a, b) => {
    if (a.eventDate && b.eventDate) return b.eventDate.localeCompare(a.eventDate) || byId(a, b);
    if (a.eventDate) return -1;
    if (b.eventDate) return 1;
    return b.createdAt.localeCompare(a.createdAt) || byId(a, b);
  });
}

/** S12 — กิจกรรมและโฟลเดอร์: เห็นงานตามโฟลเดอร์ที่คุ้นเคย */
export function EventsPage() {
  useDocumentTitle('กิจกรรม / โฟลเดอร์');
  const [params, setParams] = useSearchParams();
  const [text, setText] = useState('');
  const [sort, setSort] = useState<EventSort>('event_date');
  const term = useDeferredValue(text.trim());
  const events = useEvents(term);
  const all = useEvents('');
  const libraryEmpty = all.data?.length === 0;
  // กิจกรรมที่นำออกจากคลัง (DECISIONS ข้อ 62): รายการแยก เปิดจากปุ่มเมื่อมีอย่างน้อยหนึ่งกิจกรรม
  const removed = useRemovedEvents();
  const removedCount = removed.data?.length ?? 0;
  const showRemoved = params.get('removed') === '1';
  const setShowRemoved = (on: boolean) => {
    const next = new URLSearchParams(params);
    if (on) next.set('removed', '1');
    else next.delete('removed');
    setParams(next, { replace: true });
  };

  const newIds = useMemo(() => (params.get('new') ?? '').split(',').filter(Boolean), [params]);
  const onlyNew = newIds.length > 0 && params.get('all') !== '1';
  const sorted = useMemo(() => sortEvents(events.data ?? [], sort), [events.data, sort]);
  const visible = onlyNew ? sorted.filter((event) => newIds.includes(event.id)) : sorted;

  // เลือกหลายกิจกรรมเพื่อนำออกพร้อมกัน (DECISIONS ข้อ 62) — นับเฉพาะกิจกรรมที่แสดงอยู่: ค้นหรือเปลี่ยนมุมมองแล้วการ์ดที่มองไม่เห็นไม่ถูกแตะ
  const [picked, setPicked] = useState<ReadonlySet<Id>>(new Set());
  const selected = visible.filter((event) => picked.has(event.id));
  const missing = visible.filter((event) => !event.sourceAvailable);
  const filesMissing = visible.filter(hasMissingPhotos);
  const toggle = (id: Id) =>
    setPicked((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  // การ์ดที่หายจากรายการ (ค้นคำใหม่ เปลี่ยนมุมมอง ถูกนำออก) หลุดจากที่เลือกเลย — กลับมาแสดงอีกครั้งก็ไม่ถูกเลือกเองโดยผู้ใช้ไม่รู้
  useEffect(() => {
    setPicked((current) => {
      const shown = new Set(visible.map((event) => event.id));
      const kept = [...current].filter((id) => shown.has(id));
      return kept.length === current.size ? current : new Set(kept);
    });
  }, [visible]);

  const clearNew = () => {
    const next = new URLSearchParams(params);
    next.delete('new');
    next.delete('all');
    setParams(next, { replace: true });
  };

  if (showRemoved) {
    return (
      <Page>
        <PageHeader title="กิจกรรมที่นำออก" subtitle="กิจกรรมที่นำออกจากคลัง ไฟล์ในเครื่องไม่ถูกลบ และชื่อบุคคลบนรูปถูกเก็บไว้" />
        <div className="mb-4">
          <Button icon={<ArrowLeft className="size-4" aria-hidden />} onClick={() => setShowRemoved(false)} data-testid="events-removed-back">
            กลับไปกิจกรรมในคลัง
          </Button>
        </div>
        {removed.isPending ? (
          <LoadingBlock label="กำลังโหลดกิจกรรมที่นำออก…" />
        ) : removed.isError ? (
          <ErrorState error={removed.error} title="โหลดรายการกิจกรรมที่นำออกไม่สำเร็จ" onRetry={() => void removed.refetch()} />
        ) : removedCount === 0 ? (
          <EmptyState icon={<FolderMinus aria-hidden />} title="ไม่มีกิจกรรมที่นำออก" description="กิจกรรมที่นำออกจากคลังจะอยู่ที่นี่ และนำกลับได้ทุกเมื่อ" />
        ) : (
          <ul className="space-y-2.5" data-testid="removed-event-list">
            {sortEvents(removed.data, 'event_date').map((event) => (
              <RemovedEventRow key={event.id} event={event} />
            ))}
          </ul>
        )}
      </Page>
    );
  }

  return (
    <Page>
      <PageHeader title="กิจกรรม / โฟลเดอร์" subtitle="หนึ่งโฟลเดอร์งานเป็นหนึ่งกิจกรรม รูปต้นฉบับอยู่ในโฟลเดอร์เดิม" />

      {newIds.length > 0 && (
        <InlineNotice
          tone="brand"
          icon={<Sparkles aria-hidden />}
          className="mb-4"
          action={
            <span className="flex gap-2">
              {onlyNew ? (
                <Button size="sm" onClick={clearNew} data-testid="events-show-all">
                  แสดงกิจกรรมทั้งหมด
                </Button>
              ) : (
                <Button size="sm" onClick={clearNew}>
                  ปิด
                </Button>
              )}
            </span>
          }
        >
          <span className="font-semibold">เพิ่มกิจกรรมแล้ว {formatCount(newIds.length)} รายการ</span> กำลังเตรียมข้อมูลรูปเบื้องหลัง ใช้รูปที่พร้อมได้ทันที
          {onlyNew ? ' — กำลังแสดงเฉพาะชุดที่เพิ่งเพิ่ม' : ''}
        </InlineNotice>
      )}

      {!libraryEmpty && (
        <div className="mb-4 flex flex-wrap items-center gap-3">
          <div className="relative min-w-[240px] flex-1 sm:max-w-[420px]">
            <Search className="pointer-events-none absolute top-1/2 left-3 size-[18px] -translate-y-1/2 text-muted" aria-hidden />
            <TextInput
              data-page-search
              data-testid="events-search"
              type="search"
              aria-label="ค้นชื่อกิจกรรม"
              value={text}
              onChange={(event) => setText(event.target.value)}
              placeholder="ค้นชื่อกิจกรรม"
              className="pl-10"
            />
          </div>
          <label className="flex items-center gap-2 text-sm text-muted">
            เรียงตาม
            <Select value={sort} onChange={(event) => setSort(event.target.value as EventSort)} aria-label="เรียงกิจกรรมตาม">
              <option value="event_date">วันกิจกรรมล่าสุด</option>
              <option value="added">วันเพิ่มล่าสุด</option>
              <option value="title">ชื่อกิจกรรม</option>
            </Select>
          </label>
          {events.data && <p className="ml-auto text-sm text-muted">{formatCount(visible.length)} กิจกรรม</p>}
        </div>
      )}
      {missing.length > 0 && selected.length === 0 && (
        <InlineNotice
          tone="warn"
          icon={<CloudOff aria-hidden />}
          className="mb-4"
          action={
            <Button size="sm" onClick={() => setPicked(new Set(missing.map((event) => event.id)))} data-testid="events-select-missing">
              เลือกทั้ง {formatCount(missing.length)} กิจกรรม
            </Button>
          }
        >
          <span data-testid="events-missing-notice">
            <span className="font-semibold">โฟลเดอร์ของ {formatCount(missing.length)} กิจกรรมไม่พร้อม</span> — ถ้าลบโฟลเดอร์ไปแล้ว เลือกแล้วนำออกจากคลังพร้อมกันได้ · ถ้าอยู่ในไดรฟ์ที่ถอดไว้
            ไม่ต้องทำอะไร ต่อกลับแล้วใช้ได้ตามเดิม
          </span>
        </InlineNotice>
      )}
      {filesMissing.length > 0 && selected.length === 0 && (
        <InlineNotice
          tone="warn"
          icon={<ImageOff aria-hidden />}
          className="mb-4"
          action={
            <Button size="sm" onClick={() => setPicked(new Set(filesMissing.map((event) => event.id)))} data-testid="events-select-files-missing">
              เลือกทั้ง {formatCount(filesMissing.length)} กิจกรรม
            </Button>
          }
        >
          <span data-testid="events-files-missing-notice">
            <span className="font-semibold">{formatCount(filesMissing.length)} กิจกรรมมีรูปที่ไฟล์หาย</span> — โฟลเดอร์ยังอยู่ แต่ไม่พบไฟล์ของบางรูป (ถูกลบหรือย้าย) ·
            เลือกแล้วกด “นำรูปที่หายออก…” เพื่อนำเฉพาะรูปที่ไม่พบไฟล์ออกจากคลัง
          </span>
        </InlineNotice>
      )}
      {removedCount > 0 && (
        <div className="mb-4">
          <Button size="sm" variant="ghost" icon={<FolderMinus className="size-4" aria-hidden />} onClick={() => setShowRemoved(true)} data-testid="events-show-removed">
            กิจกรรมที่นำออก ({formatCount(removedCount)})
          </Button>
        </div>
      )}

      {events.isPending ? (
        <LoadingBlock label="กำลังโหลดกิจกรรม…" />
      ) : events.isError ? (
        <ErrorState error={events.error} title="โหลดรายการกิจกรรมไม่สำเร็จ" onRetry={() => void events.refetch()} />
      ) : libraryEmpty ? (
        <EmptyState
          icon={<FolderPlus aria-hidden />}
          title="ยังไม่มีกิจกรรม"
          description="เพิ่มโฟลเดอร์ที่เก็บรูปของงาน เช่น “691118 งานอบรม AI” — หนึ่งโฟลเดอร์งานจะเป็นหนึ่งกิจกรรม โดยรูปยังอยู่ที่เดิม"
          action={<AddFolderButton size="lg" />}
        />
      ) : visible.length === 0 ? (
        <EmptyState
          icon={<SearchX aria-hidden />}
          title={term ? `ไม่พบกิจกรรมที่ชื่อตรงกับ “${term}”` : 'ไม่มีกิจกรรมในมุมมองนี้'}
          description={term ? 'คลังยังมีกิจกรรมอื่นอยู่ ลองล้างคำค้นเพื่อดูทั้งหมด' : undefined}
          action={
            <>
              {term && (
                <Button onClick={() => setText('')} data-testid="events-clear-search">
                  ล้างคำค้น
                </Button>
              )}
              {onlyNew && <Button onClick={clearNew}>แสดงกิจกรรมทั้งหมด</Button>}
            </>
          }
        />
      ) : (
        <>
          <ul className={EVENT_GRID} data-testid="event-grid">
            {visible.map((event) => (
              <li key={event.id}>
                <EventCard
                  event={event}
                  highlighted={newIds.includes(event.id) && !onlyNew}
                  selection={{ selected: picked.has(event.id), anySelected: selected.length > 0, onToggle: () => toggle(event.id) }}
                />
              </li>
            ))}
          </ul>
          <EventSelectionBar
            selected={selected}
            visibleCount={visible.length}
            missingCount={missing.length}
            onSelectVisible={() => setPicked(new Set(visible.map((event) => event.id)))}
            onSelectMissing={() => setPicked(new Set([...selected, ...missing].map((event) => event.id)))}
            onSelect={(ids) => setPicked(new Set(ids))}
          />
        </>
      )}
    </Page>
  );
}

/** กิจกรรมที่นำออกจากคลัง: เปิดดูไม่ได้ (ไม่อยู่ในคลัง) — บอกว่าเป็นงานไหน อยู่โฟลเดอร์ไหน แล้วนำกลับได้ */
function RemovedEventRow({ event }: { event: EventSummary }) {
  const qc = useQueryClient();
  const restore = useMutation({ mutationFn: () => restoreEvent(qc, event.id, event.title) });
  const date = formatThaiDate(event.eventDate);
  return (
    <li className="flex flex-wrap items-center gap-x-4 gap-y-3 rounded-card border border-line bg-surface p-3 shadow-card" data-testid="removed-event" data-event-id={event.id}>
      <div className="aspect-[3/2] w-[120px] shrink-0 overflow-hidden rounded-lg bg-sunken">
        {event.coverPhotoId ? (
          <img src={assetUrl('thumb', event.coverPhotoId)} alt="" loading="lazy" className="size-full object-cover opacity-80" />
        ) : (
          <div className="flex size-full items-center justify-center text-faint">
            <ImageIcon className="size-6" aria-hidden />
          </div>
        )}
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
          <span>{event.sourceAvailable ? 'โฟลเดอร์ยังอยู่ในเครื่อง' : 'ไม่พบโฟลเดอร์ในเครื่อง'}</span>
        </p>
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
