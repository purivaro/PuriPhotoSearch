import { useDeferredValue } from 'react';
import { CircleCheck, FolderMinus, FolderPlus, Search, SearchX, SlidersHorizontal } from 'lucide-react';
import { useStartImport } from '@/app/navigation';
import { Page, PageHeader, useDocumentTitle } from '@/app/PageLayout';
import { useTextParam, useViewParams } from '@/app/useViewParams';
import { Button } from '@/components/ui/Button';
import { EmptyState, ErrorState, LoadingBlock } from '@/components/ui/Feedback';
import { Tabs, TextInput } from '@/components/ui/Form';
import { formatCount } from '@/lib/format';
import { useEditJobs } from '@/lib/queries';
import { EVENT_GRID, EventCard } from './EventCard';
import { sortEvents } from './eventSort';
import { RemovedEventList } from './RemovedEvents';

type JobTab = 'doing' | 'done' | 'removed';

const VIEW = { kept: ['show'], session: ['q'] } as const;

/** มีงานไม่กี่งานก็เห็นครบในจอเดียว ช่องค้นหายังไม่ช่วยอะไร */
const SEARCH_FROM = 9;

/** งานแต่งภาพ (DECISIONS ข้อ 102): โฟลเดอร์ที่เปิดมาคัดและแต่ง ไม่นับเป็นกิจกรรม แต่งเสร็จแล้วส่งออกไปเป็นกิจกรรม */
export function EditJobsPage() {
  useDocumentTitle('งานแต่งภาพ');
  const startImport = useStartImport();
  const [params, patch] = useViewParams('edit-jobs', VIEW);
  const [text, setText] = useTextParam(params.get('q') ?? '', (q) => patch({ q }));
  const term = useDeferredValue(text.trim().toLowerCase());
  const jobs = useEditJobs();
  const removed = useEditJobs(true);

  const all = jobs.data ?? [];
  const removedCount = removed.data?.length ?? 0;
  const counts = { doing: all.filter((job) => !job.finishedAt).length, done: all.filter((job) => job.finishedAt).length };
  const wanted = params.get('show');
  // แท็บ "ที่นำออก" มีเฉพาะเมื่อมีของ: นำกลับหมดแล้วกลับไปแท็บแรก
  const tab: JobTab = wanted === 'done' ? 'done' : wanted === 'removed' && (removed.isPending || removedCount > 0) ? 'removed' : 'doing';
  const inTab = all.filter((job) => Boolean(job.finishedAt) === (tab === 'done'));
  const shown = sortEvents(
    inTab.filter((job) => job.title.toLowerCase().includes(term)),
    'added',
  );

  const open = (
    <Button variant="primary" icon={<FolderPlus className="size-[18px]" aria-hidden />} onClick={() => void startImport({ kind: 'edit' })} data-testid="edit-jobs-open">
      เปิดโฟลเดอร์
    </Button>
  );

  return (
    <Page>
      <PageHeader title="งานแต่งภาพ" subtitle="เปิดโฟลเดอร์มาคัดและแต่ง ยังไม่นับเป็นกิจกรรม" hideAddFolder actions={open} />
      {jobs.isPending ? (
        <LoadingBlock label="กำลังโหลดงานแต่งภาพ…" />
      ) : jobs.isError ? (
        <ErrorState error={jobs.error} title="โหลดงานแต่งภาพไม่สำเร็จ" onRetry={() => void jobs.refetch()} />
      ) : (
        <>
          <div className="mb-5 flex flex-wrap items-center gap-3">
            <Tabs<JobTab>
              label="สถานะของงานแต่งภาพ"
              variant="pill"
              testId="edit-jobs-tab"
              value={tab}
              onChange={(value) => patch({ show: value === 'doing' ? null : value })}
              items={[
                { value: 'doing', label: `กำลังทำ${counts.doing > 0 ? ` (${formatCount(counts.doing)})` : ''}` },
                { value: 'done', label: `เสร็จแล้ว${counts.done > 0 ? ` (${formatCount(counts.done)})` : ''}` },
                ...(removedCount > 0 ? [{ value: 'removed' as const, label: `ที่นำออก (${formatCount(removedCount)})` }] : []),
              ]}
            />
            {tab !== 'removed' && (inTab.length >= SEARCH_FROM || text) && (
              <div className="relative min-w-[220px] flex-1 sm:max-w-[320px]">
                <Search className="pointer-events-none absolute top-1/2 left-3 size-[18px] -translate-y-1/2 text-muted" aria-hidden />
                <TextInput data-page-search type="search" aria-label="ค้นชื่องานแต่งภาพ" value={text} onChange={(event) => setText(event.target.value)} placeholder="ค้นชื่องาน" className="pl-10" data-testid="edit-jobs-search" />
              </div>
            )}
          </div>

          {tab === 'removed' ? (
            removed.data ? (
              <RemovedEventList events={removed.data} kind="edit" />
            ) : removed.isError ? (
              <ErrorState error={removed.error} title="โหลดรายการที่นำออกไม่สำเร็จ" onRetry={() => void removed.refetch()} />
            ) : (
              <LoadingBlock label="กำลังโหลดรายการที่นำออก…" />
            )
          ) : shown.length > 0 ? (
            <ul className={EVENT_GRID} data-testid="edit-job-grid">
              {shown.map((job) => (
                <li key={job.id}>
                  <EventCard event={job} />
                </li>
              ))}
            </ul>
          ) : term && inTab.length > 0 ? (
            <EmptyState
              icon={<SearchX aria-hidden />}
              title={`ไม่พบงานที่ชื่อตรงกับ “${text.trim()}”`}
              action={<Button onClick={() => setText('')}>ล้างคำค้น</Button>}
            />
          ) : tab === 'done' ? (
            <EmptyState icon={<CircleCheck aria-hidden />} title="ยังไม่มีงานที่เสร็จ" />
          ) : counts.done > 0 ? (
            <EmptyState icon={<CircleCheck aria-hidden />} title="ไม่มีงานค้าง" action={open} />
          ) : removedCount > 0 ? (
            <EmptyState icon={<FolderMinus aria-hidden />} title="ไม่มีงานแต่งภาพในคลัง" action={open} />
          ) : (
            <EmptyState
              icon={<SlidersHorizontal aria-hidden />}
              title="ยังไม่มีงานแต่งภาพ"
              description="เปิดโฟลเดอร์ RAW มาคัดและแต่งที่นี่ รูปในนี้ไม่ขึ้นในกิจกรรม บุคคล และผลค้นหา"
              action={open}
            />
          )}
        </>
      )}
    </Page>
  );
}
