import { useDeferredValue, useEffect, useMemo, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useSearchParams } from 'react-router';
import { ArchiveRestore, ArrowLeft, Calendar, Check, CloudOff, FolderMinus, FolderPlus, Image as ImageIcon, ImageOff, Search, SearchX, Sparkles, X } from 'lucide-react';
import { AddFolderButton, Page, PageHeader, useDocumentTitle } from '@/app/PageLayout';
import { Button } from '@/components/ui/Button';
import { DateField } from '@/components/ui/DateField';
import { inRange, monthRange, todayIso, yearRange, type DateRange } from '@/components/ui/dateLogic';
import { EmptyState, ErrorState, InlineNotice, LoadingBlock } from '@/components/ui/Feedback';
import { Select, TextInput } from '@/components/ui/Form';
import { cn } from '@/lib/cn';
import { formatCount, formatInstant, formatThaiDate } from '@/lib/format';
import type { EventSummary, Id } from '@/lib/ipc/types';
import { useEventTags, useEvents, useRemovedEvents } from '@/lib/queries';
import { EventSelectionBar, RestoreSelectionBar } from './BulkRemove';
import { EVENT_GRID, EventCard, EventCover } from './EventCard';
import { TagFilterRow } from './EventTags';
import { hasMissingPhotos, restoreEvent } from './RemoveFromLibrary';
import { filterByTags } from './tagLogic';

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
  useDocumentTitle('กิจกรรม');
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
  // กรองตามช่วงวันกิจกรรม (อยู่ใน URL — ย้อนกลับมาหน้านี้แล้วยังอยู่): กิจกรรมที่ยังไม่ระบุวันที่ไม่อยู่ในช่วงใดเลย จึงซ่อนไว้จนกว่าจะสั่งให้แสดง
  const from = params.get('from') ?? '';
  const to = params.get('to') ?? '';
  const dateActive = Boolean(from || to);
  const showUndated = params.get('nodate') === '1';
  const setDates = (next: { from?: string; to?: string; nodate?: boolean }) => {
    const merged = { from, to, nodate: showUndated, ...next };
    const out = new URLSearchParams(params);
    for (const key of ['from', 'to'] as const) {
      if (merged[key]) out.set(key, merged[key]);
      else out.delete(key);
    }
    if (merged.nodate && (merged.from || merged.to)) out.set('nodate', '1');
    else out.delete('nodate');
    setParams(out, { replace: true });
  };
  // กรองตามป้าย (อยู่ใน URL เช่นกัน): เลือกหลายป้าย = กิจกรรมที่ติดป้ายใดป้ายหนึ่ง · ป้ายที่ถูกลบไปแล้ว (ลิงก์เก่า) ไม่นับเป็นตัวกรอง
  const knownTags = useEventTags().data;
  const tagParam = params.get('tags') ?? '';
  const tagIds = useMemo(() => {
    const ids = tagParam.split(',').filter(Boolean);
    return knownTags ? ids.filter((id) => knownTags.some((tag) => tag.id === id)) : ids;
  }, [tagParam, knownTags]);
  const untaggedOn = params.get('notag') === '1';
  const tagActive = tagIds.length > 0 || untaggedOn;
  const setTagFilter = (next: { tags?: Id[]; notag?: boolean }) => {
    const merged = { tags: tagIds, notag: untaggedOn, ...next };
    const out = new URLSearchParams(params);
    if (merged.tags.length > 0) out.set('tags', merged.tags.join(','));
    else out.delete('tags');
    if (merged.notag) out.set('notag', '1');
    else out.delete('notag');
    setParams(out, { replace: true });
  };
  const { visible, undated } = useMemo(() => {
    const scoped = filterByTags(onlyNew ? sorted.filter((event) => newIds.includes(event.id)) : sorted, tagIds, untaggedOn);
    if (!dateActive) return { visible: scoped, undated: 0 };
    return {
      visible: scoped.filter((event) => (event.eventDate ? inRange(event.eventDate, from, to) : showUndated)),
      undated: scoped.filter((event) => !event.eventDate).length,
    };
  }, [sorted, onlyNew, newIds, tagIds, untaggedOn, dateActive, from, to, showUndated]);

  // เลือกหลายกิจกรรมเพื่อนำออกพร้อมกัน (DECISIONS ข้อ 62) — นับเฉพาะกิจกรรมที่แสดงอยู่: ค้นหรือเปลี่ยนมุมมองแล้วการ์ดที่มองไม่เห็นไม่ถูกแตะ
  const [picked, setPicked] = useState<ReadonlySet<Id>>(new Set());
  const selected = visible.filter((event) => picked.has(event.id));
  // โฟลเดอร์เปิดไม่ได้: ไดรฟ์ไม่ได้ต่อ (ไม่ต้องทำอะไร) แยกจากโฟลเดอร์ที่ไม่อยู่ที่เดิมแล้ว (กิจกรรมที่ผู้ใช้นำกลับมาเก็บไว้เอง — DECISIONS ข้อ 68)
  const offline = visible.filter((event) => !event.sourceAvailable && event.sourceOffline);
  const missing = visible.filter((event) => !event.sourceAvailable && !event.sourceOffline);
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

  // คำบอกตัวกรองที่ทำให้รายการว่าง (หน้าว่าง) และสิ่งที่ล้างได้
  const filterWords = [tagActive && (tagIds.length > 0 ? 'ที่ติดป้ายที่เลือก' : 'ที่ยังไม่มีป้าย'), dateActive && 'ในช่วงวันที่นี้'].filter((word) => word !== false);
  const clearWords = [term && 'คำค้น', tagActive && 'ป้ายที่เลือก', dateActive && 'ช่วงวันที่'].filter((word) => Boolean(word));

  const clearNew = () => {
    const next = new URLSearchParams(params);
    next.delete('new');
    next.delete('all');
    setParams(next, { replace: true });
  };

  if (showRemoved) {
    return (
      <Page>
        <PageHeader
          title="กิจกรรมที่นำออก"
          subtitle="นำออกเอง หรือแอปนำออกให้เมื่อโฟลเดอร์ถูกลบ · ไม่มีไฟล์ใดถูกลบ ชื่อบุคคลยังอยู่"
        />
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
          <RemovedEventList events={removed.data} />
        )}
      </Page>
    );
  }

  return (
    <Page>
      <PageHeader title="กิจกรรม" subtitle="หนึ่งโฟลเดอร์งานเป็นหนึ่งกิจกรรม รูปต้นฉบับอยู่ในโฟลเดอร์เดิม" />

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
      {!libraryEmpty && (
        <DateRangeFilter
          from={from}
          to={to}
          undated={undated}
          showUndated={showUndated}
          onChange={setDates}
        />
      )}
      {!libraryEmpty && <TagFilterRow selected={tagIds} untagged={untaggedOn} onChange={setTagFilter} />}
      {offline.length > 0 && selected.length === 0 && (
        <InlineNotice tone="warn" icon={<CloudOff aria-hidden />} className="mb-4">
          <span data-testid="events-offline-notice">
            <span className="font-semibold">{formatCount(offline.length)} กิจกรรมอยู่ในไดรฟ์ที่ไม่ได้ต่ออยู่</span> — ไม่ต้องทำอะไร ต่อไดรฟ์แล้วใช้ได้ตามเดิม ·
            ระหว่างนี้ยังดูภาพย่อและค้นหาได้ ส่วนใบหน้าของกิจกรรมเหล่านี้ไม่ขึ้นในหน้าตรวจสอบใบหน้า
          </span>
        </InlineNotice>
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
            <span className="font-semibold">ไม่พบโฟลเดอร์ของ {formatCount(missing.length)} กิจกรรม</span> — โฟลเดอร์ถูกลบหรือย้ายไปแล้ว · เลือกแล้วนำออกจากคลังพร้อมกันได้
            หรือเปิดกิจกรรมเพื่อระบุตำแหน่งใหม่ของโฟลเดอร์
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
          title={
            term
              ? `ไม่พบกิจกรรมที่ชื่อตรงกับ “${term}”${filterWords.length > 0 ? ` ${filterWords.join(' ')}` : ''}`
              : filterWords.length > 0
                ? `ไม่มีกิจกรรม${filterWords.join(' ')}`
                : 'ไม่มีกิจกรรมในมุมมองนี้'
          }
          description={
            clearWords.length > 0
              ? `คลังยังมีกิจกรรมอื่นอยู่ ลองล้าง${clearWords.length > 1 ? `${clearWords.slice(0, -1).join(' ')} หรือ` : ''}${clearWords[clearWords.length - 1]}เพื่อดูทั้งหมด${
                  dateActive && undated > 0 && !showUndated ? ` · มี ${formatCount(undated)} กิจกรรมที่ยังไม่ระบุวันที่ซ่อนอยู่` : ''
                }`
              : undefined
          }
          action={
            <>
              {term && (
                <Button onClick={() => setText('')} data-testid="events-clear-search">
                  ล้างคำค้น
                </Button>
              )}
              {tagActive && (
                <Button onClick={() => setTagFilter({ tags: [], notag: false })} data-testid="events-empty-clear-tags">
                  ล้างป้าย
                </Button>
              )}
              {dateActive && (
                <Button onClick={() => setDates({ from: '', to: '' })} data-testid="events-empty-clear-dates">
                  ล้างช่วงวันที่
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

/** กรองรายการกิจกรรมตามช่วงวันกิจกรรม: พิมพ์หรือเลือกจากปฏิทิน หรือกดช่วงสำเร็จรูป */
function DateRangeFilter({
  from,
  to,
  undated,
  showUndated,
  onChange,
}: {
  from: string;
  to: string;
  /** กิจกรรมที่ยังไม่ระบุวันที่ (ในมุมมองนี้) — บอกจำนวนเมื่อกำลังกรอง */
  undated: number;
  showUndated: boolean;
  onChange: (next: { from?: string; to?: string; nodate?: boolean }) => void;
}) {
  const active = Boolean(from || to);
  const today = todayIso();
  const presets: { key: string; label: string; range: DateRange }[] = [
    { key: 'month', label: 'เดือนนี้', range: monthRange(today) },
    { key: 'last-month', label: 'เดือนที่แล้ว', range: monthRange(today, -1) },
    { key: 'year', label: `ปี ${Number(today.slice(0, 4)) + 543}`, range: yearRange(today) },
    { key: 'last-year', label: `ปี ${Number(today.slice(0, 4)) + 542}`, range: yearRange(today, -1) },
  ];
  return (
    <div className="mb-4 flex flex-wrap items-center gap-x-2.5 gap-y-2" data-testid="events-date-filter">
      <span className="text-sm text-muted">วันกิจกรรม</span>
      <DateField aria-label="วันกิจกรรมตั้งแต่" placeholder="ตั้งแต่วันที่" value={from} max={to || undefined} onChange={(value) => onChange({ from: value })} testId="events-date-from" />
      <span className="text-muted" aria-hidden>
        –
      </span>
      <DateField aria-label="วันกิจกรรมถึง" placeholder="ถึงวันที่" value={to} min={from || undefined} onChange={(value) => onChange({ to: value })} testId="events-date-to" />
      <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="ช่วงสำเร็จรูป">
        {presets.map((preset) => {
          const on = from === preset.range.from && to === preset.range.to;
          return (
            <button
              key={preset.key}
              type="button"
              aria-pressed={on}
              data-testid="events-date-preset"
              data-preset={preset.key}
              onClick={() => onChange(on ? { from: '', to: '' } : preset.range)}
              className={cn(
                'h-8 rounded-full border px-3 text-[13px] font-semibold transition-colors',
                on ? 'border-brand-line bg-brand-soft text-action' : 'border-line bg-surface text-muted hover:border-line-strong hover:text-ink',
              )}
            >
              {preset.label}
            </button>
          );
        })}
      </div>
      {active && (
        <Button size="sm" variant="ghost" icon={<X className="size-4" aria-hidden />} onClick={() => onChange({ from: '', to: '' })} data-testid="events-date-clear">
          ล้างช่วงวันที่
        </Button>
      )}
      {active && undated > 0 && (
        <p className="basis-full text-[13px] text-muted" data-testid="events-undated-note">
          {showUndated ? `รวม ${formatCount(undated)} กิจกรรมที่ยังไม่ระบุวันที่ไว้ด้วย` : `ซ่อน ${formatCount(undated)} กิจกรรมที่ยังไม่ระบุวันที่`} ·{' '}
          <button type="button" className="font-semibold text-action hover:underline" onClick={() => onChange({ nodate: !showUndated })} data-testid="events-undated-toggle">
            {showUndated ? 'ซ่อน' : 'แสดงด้วย'}
          </button>
        </p>
      )}
    </div>
  );
}

/** รายการกิจกรรมที่นำออก: นำกลับทีละกิจกรรมจากปุ่มในแถว หรือเลือกหลายกิจกรรม/ทั้งหมดแล้วนำกลับครั้งเดียว (DECISIONS ข้อ 68) */
function RemovedEventList({ events }: { events: EventSummary[] }) {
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
          {formatCount(sorted.length)} กิจกรรม · เลือกหลายกิจกรรมแล้วนำกลับพร้อมกันได้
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
      <RestoreSelectionBar selected={selected} totalCount={sorted.length} onSelectAll={selectAll} onClear={clear} />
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
        aria-label={`เลือกกิจกรรม ${event.title}`}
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
            ย้ายโฟลเดอร์ไปที่อื่น: นำกลับเข้าคลัง แล้วเปิดกิจกรรมเพื่อระบุตำแหน่งใหม่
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
