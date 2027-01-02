import { useEffect, useMemo, useRef, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Link, Navigate, useParams } from 'react-router';
import { toast } from 'sonner';
import { Check, CircleCheck, CloudOff, Copy, FolderMinus, FolderOpen, FolderSearch, Image as ImageIcon, ImageMinus, ImageOff, Pin, RefreshCw, ScanFace, Search, SlidersHorizontal, Sparkles, TriangleAlert, Upload, UserRoundSearch } from 'lucide-react';
import { Page, PageHeader, useDocumentTitle } from '@/app/PageLayout';
import { useTextParam, useViewParams } from '@/app/useViewParams';
import { Button, IconButton } from '@/components/ui/Button';
import { DateField } from '@/components/ui/DateField';
import { EmptyState, ErrorState, InlineNotice, LoadingBlock, StatusBadge } from '@/components/ui/Feedback';
import { Field, Select, Tabs, TextArea, TextInput } from '@/components/ui/Form';
import { HelpLink } from '@/components/ui/HelpLink';
import { EventExportDialog } from '@/features/export/EventExportDialog';
import { ExportDialog } from '@/features/export/ExportDialog';
import { JobCard, JobStrip } from '@/features/jobs/JobCard';
import { FaceAvatar } from '@/features/people/FaceAvatar';
import { PeopleExportBar } from '@/features/people/PeopleExportBar';
import { ThumbSizeSlider } from '@/features/photos/ThumbSizeSlider';
import { EditFilterSelect, EditProgress, progressPhrase } from '@/features/photos/EditProgress';
import { FlagFilterSelect, FlagSummary } from '@/features/photos/PhotoFlags';
import { AutoEditButton } from '@/features/photos/AutoEdit';
import { CullDialog } from '@/features/photos/CullDialog';
import { PhotoResults } from '@/features/photos/PhotoResults';
import { parseEditFilter, parseFaceFilter, parseFlagFilter, parseSort } from '@/features/search/searchParams';
import { cn } from '@/lib/cn';
import { errorMessage, formatCount, formatInstant, formatThaiDate, isErrorCode, middleEllipsis, newRequestId } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { EditFilter, EventDetail, EventKind, FlagFilter, Id, SearchParams } from '@/lib/ipc/types';
import { isJobActive, PHOTO_PAGE_SIZE, qk, useActiveJobs, useCapabilities, useEvent, type PhotoQuery } from '@/lib/queries';
import { FILE_MANAGER } from '@/lib/platform';
import { useFolderChooser } from '@/app/FolderChooser';
import { CoverPickerDialog } from './CoverPicker';
import { EventCover } from './EventCard';
import { eventPath, KIND } from './eventKind';
import { EventPersonSelect, useEventPeopleSearch } from './EventPersonSelect';
import { EventTagsButton, TagPill } from './EventTags';
import { RelinkDialog } from './RelinkDialog';
import { EventMoreMenu, RemoveFromLibrary } from './RemoveFromLibrary';

type EventTab = 'photos' | 'people' | 'info' | 'history';

const VIEW = { always: ['sort'], kept: ['person', 'face', 'ed', 'fl'], session: ['tab', 'pq'] } as const;

/** S13 — รายละเอียดกิจกรรม: รูปและคนในงานเดียว พร้อมความเชื่อมโยงกับโฟลเดอร์จริง */
export function EventDetailPage({ kind }: { kind: EventKind }) {
  const { eventId = '' } = useParams();
  const { noun, list } = KIND[kind];
  const [params, patchParams] = useViewParams(`event:${eventId}`, VIEW);
  const event = useEvent(eventId);
  const activeJobs = useActiveJobs();
  const capabilities = useCapabilities();
  const qc = useQueryClient();
  useDocumentTitle(event.data?.title);

  const tab = (params.get('tab') as EventTab | null) ?? 'photos';
  // แต่งตามคน (DECISIONS ข้อ 32): เลือกคนในงาน → เปิดรูปแรกของเขาที่ยังไม่แต่งในหน้าแต่งภาพ (ค่า = คนที่จะแต่ง)
  const [autoEdit, setAutoEdit] = useState<string | null>(null);
  const [pickingCover, setPickingCover] = useState(false);
  const [exporting, setExporting] = useState(false);

  const reveal = useMutation({
    mutationFn: () => call('reveal_event_folder', { eventId }),
    onError: (error) => toast.error(errorMessage(error)),
  });
  // หนึ่ง requestId ต่อการกดหนึ่งครั้ง: กดซ้ำระหว่างรอไม่สร้างงานสำเนา
  const choose = useFolderChooser();
  const relinkPreview = useMutation({
    mutationFn: (newFolder: string) => call('preview_relink', { eventId, newFolder }),
    onError: (error) => toast.error(errorMessage(error)),
  });
  const chooseNewFolder = async () => {
    const folder = await choose({ title: 'เลือกโฟลเดอร์ของกิจกรรมนี้ที่ตำแหน่งใหม่', hint: 'โฟลเดอร์ที่มีรูปของกิจกรรมนี้อยู่ตอนนี้ แอปจะตรวจให้ดูก่อนเปลี่ยนตำแหน่ง' });
    if (folder) relinkPreview.mutate(folder);
  };
  const rescanRequest = useRef<string | null>(null);
  const rescan = useMutation({
    mutationFn: () => {
      rescanRequest.current ??= newRequestId();
      return call('rescan_event', { eventId, requestId: rescanRequest.current });
    },
    onSuccess: () => {
      rescanRequest.current = null;
      void qc.invalidateQueries({ queryKey: ['jobs'] });
      void qc.invalidateQueries({ queryKey: ['events'] });
      toast.success('เริ่มตรวจรูปใหม่แล้ว จะเพิ่มเฉพาะรูปที่ยังไม่มีในคลัง ชื่อบุคคลที่ยืนยันไว้ไม่เปลี่ยน');
    },
    onError: (error) => toast.error(errorMessage(error)),
  });

  const analyze = useMutation({
    mutationFn: () => call('analyze_faces', { eventId }),
    onSuccess: (result) => {
      void qc.invalidateQueries({ queryKey: ['jobs'] });
      void qc.invalidateQueries({ queryKey: ['events'] });
      toast.success(
        result.jobIds.length > 0 ? 'เริ่มสแกนใบหน้าเบื้องหลังแล้ว รูปที่แต่งไว้ใช้ภาพที่แต่ง · ชื่อที่ยืนยันไว้ไม่เปลี่ยน' : 'ไม่มีรูปที่ต้องสแกนเพิ่มในงานนี้',
      );
    },
    onError: (error) => toast.error(errorMessage(error)),
  });

  if (event.isPending) {
    return (
      <Page>
        <PageHeader breadcrumb={[{ label: noun, to: list }, { label: 'กำลังโหลด…' }]} />
        <LoadingBlock label={`กำลังโหลด${noun}…`} />
      </Page>
    );
  }
  if (event.isError) {
    return (
      <Page>
        <PageHeader breadcrumb={[{ label: noun, to: list }, { label: `เปิด${noun}ไม่ได้` }]} />
        <ErrorState
          error={event.error}
          title={isErrorCode(event.error, 'NOT_FOUND') ? `ไม่พบ${noun}นี้ในคลัง` : `โหลด${noun}ไม่สำเร็จ`}
          onRetry={() => void event.refetch()}
          extraAction={
            <Link to={list} className="inline-flex h-8 items-center rounded-lg border border-line-strong bg-surface px-3 text-[13px] font-semibold text-ink hover:bg-sunken">
              กลับไปรายการ{noun}
            </Link>
          }
        />
      </Page>
    );
  }

  const data = event.data;
  // ย้ายไปอีกเมนูแล้ว หรือลิงก์เดิมชี้มาที่เมนูเก่า: ไปที่อยู่ของมันโดยคงแท็บและตัวกรองไว้
  if (data.kind !== kind) return <Navigate to={{ pathname: eventPath(data), search: params.size > 0 ? `?${params}` : '' }} replace />;
  const job = (activeJobs.data ?? []).find((j) => j.eventId === data.id && (isJobActive(j) || j.state === 'paused')) ?? data.jobs.find((j) => isJobActive(j) || j.state === 'paused');
  const date = formatThaiDate(data.eventDate);
  const faceReady = capabilities.data?.faceAnalysis.available ?? false;
  const facesComplete = data.faceAnalyzedCount >= data.photoCount;

  return (
    <RemoveFromLibrary event={data}>
      {(removal) => (
    <Page>
      <PageHeader breadcrumb={[{ label: noun, to: list }, { label: data.title }]} hideAddFolder={kind === 'edit'} />

      <div className="mb-4 flex flex-wrap items-start gap-5">
        <div className="relative aspect-[16/10] w-[250px] shrink-0 overflow-hidden rounded-card bg-sunken">
          <EventCover photoId={data.coverPhotoId} version={data.coverVersion} focus={data.coverFocus} boxAspect={16 / 10} />
          {data.photoCount > 0 && (
            <button
              type="button"
              onClick={() => setPickingCover(true)}
              className="absolute right-2 bottom-2 inline-flex h-7 items-center gap-1.5 rounded-md bg-black/65 px-2 text-[12.5px] font-semibold text-white backdrop-blur-sm hover:bg-black/80 focus-visible:ring-2 focus-visible:ring-white focus-visible:outline-none"
              data-testid="event-cover-change"
            >
              <ImageIcon className="size-3.5" aria-hidden /> เปลี่ยนปก
            </button>
          )}
        </div>
        <CoverPickerDialog event={data} open={pickingCover} onOpenChange={setPickingCover} />
        <div className="min-w-[260px] flex-1">
          <h1 className="text-[30px] leading-tight font-extrabold tracking-tight text-ink" data-testid="event-title">
            {data.title}
          </h1>
          <p className="mt-1 text-[16px] text-muted">
            {date ?? 'ยังไม่ระบุวันที่'} · <span data-testid="event-photo-count">{formatCount(data.photoCount)} รูป</span>
          </p>
          <div className="mt-2.5 flex items-center gap-x-3 [&>*:not(:last-child)]:shrink-0">
            {data.sourceAvailable ? (
              <StatusBadge tone="ok" icon={<FolderOpen aria-hidden />}>
                ต้นทางพร้อมใช้
              </StatusBadge>
            ) : (
              <StatusBadge tone="warn" icon={<CloudOff aria-hidden />}>
                {data.sourceOffline ? 'ไดรฟ์ไม่ได้ต่อ' : 'ไม่พบโฟลเดอร์'}
              </StatusBadge>
            )}
            <span className="h-4 w-px bg-line-strong" aria-hidden />
            <span className="min-w-0 truncate text-sm text-muted" title={data.folderPath}>
              {middleEllipsis(data.folderPath, 64)}
            </span>
          </div>
          {kind === 'event' && (
            <div className="mt-2.5 flex flex-wrap items-center gap-1.5" data-testid="event-detail-tags">
              {data.tags.map((tag) => (
                <TagPill key={tag.id} tag={tag} className="max-w-[240px]" />
              ))}
              <EventTagsButton events={[data]}>{data.tags.length > 0 ? 'ป้าย' : 'ติดป้าย'}</EventTagsButton>
            </div>
          )}
          {data.finishedAt && <FinishedLine event={data} finishedAt={data.finishedAt} />}
          {faceReady && data.photoCount > 0 && data.faceAnalyzedCount === 0 && !job ? (
            // แต่งก่อน สแกนทีหลัง (หลวงพี่เลือก 21 พ.ย. 2569): ยังไม่ได้สแกนทั้งงาน — สแกนจากภาพที่แต่งในคลัง ไม่สร้างไฟล์ใหม่
            <div className="mt-3 flex max-w-[640px] flex-wrap items-center gap-x-4 gap-y-2 rounded-xl border border-brand-line bg-brand-soft/70 px-4 py-3" data-testid="event-scan-prompt">
              <ScanFace className="size-5 shrink-0 text-action" aria-hidden />
              <p className="min-w-0 flex-1 text-sm text-ink">
                <span className="font-semibold">ยังไม่ได้สแกนใบหน้าของงานนี้</span>
                <span className="block text-[13px] text-muted">แต่งรูปเสร็จแล้วกดสแกน — แอปหาใบหน้าจากภาพที่แต่งแล้ว ไฟล์ต้นฉบับไม่ถูกแตะ</span>
              </p>
              <Button
                variant="primary"
                size="sm"
                icon={<ScanFace className="size-4" aria-hidden />}
                busy={analyze.isPending}
                disabled={!data.sourceAvailable}
                onClick={() => analyze.mutate()}
                data-testid="event-analyze-faces"
              >
                สแกนใบหน้า {formatCount(data.photoCount)} รูป
              </Button>
            </div>
          ) : (
            faceReady &&
            data.photoCount > 0 && (
              <div className="mt-2.5 flex flex-wrap items-center gap-x-3 gap-y-1.5 text-sm">
                <span className="inline-flex items-center gap-1.5 text-muted" data-testid="event-face-progress">
                  <ScanFace className="size-4" aria-hidden />
                  {facesComplete ? 'สแกนใบหน้าครบแล้ว' : `สแกนใบหน้าแล้ว ${formatCount(data.faceAnalyzedCount)}/${formatCount(data.photoCount)}`}
                </span>
                {!facesComplete && !job && (
                  <Button size="sm" busy={analyze.isPending} disabled={!data.sourceAvailable} onClick={() => analyze.mutate()} data-testid="event-analyze-faces">
                    สแกนใบหน้าที่เหลือ
                  </Button>
                )}
                <Link to={`/review?event=${data.id}`} className="font-semibold text-action hover:underline" data-testid="event-review-link">
                  ตรวจสอบใบหน้าของงานนี้
                </Link>
              </div>
            )
          )}
        </div>
        <div className="flex shrink-0 items-center gap-2.5 self-center">
          <Button icon={<FolderOpen className="size-[18px]" aria-hidden />} onClick={() => reveal.mutate()} disabled={!data.sourceAvailable} busy={reveal.isPending} data-testid="event-reveal">
            เปิดใน {FILE_MANAGER}
          </Button>
          <Button
            variant={kind === 'edit' ? 'secondary' : 'primary'}
            icon={<RefreshCw className="size-[18px]" aria-hidden />}
            onClick={() => rescan.mutate()}
            busy={rescan.isPending}
            disabled={!data.sourceAvailable || Boolean(job)}
            title={job ? `กำลังทำงานเบื้องหลังของ${noun}นี้อยู่` : undefined}
            data-testid="event-rescan"
          >
            ตรวจรูปใหม่
          </Button>
          {kind === 'edit' && (
            <Button
              variant="primary"
              icon={<Upload className="size-[18px]" aria-hidden />}
              onClick={() => setExporting(true)}
              // ยังอ่านรูปไม่ครบ หรือกำลังส่งออกอยู่: รอให้เสร็จก่อน
              disabled={!data.sourceAvailable || data.photoCount === 0 || job?.kind === 'export' || (job?.kind === 'catalog' && job.stage === 'discovery')}
              data-testid="event-export-open"
            >
              ส่งออกเป็นกิจกรรม
            </Button>
          )}
          <EventMoreMenu event={data} onRemoveEvent={removal.askRemoveEvent} onRemoveMissing={removal.askRemoveMissing} />
        </div>
      </div>

      {!data.sourceAvailable && (
        <InlineNotice
          tone="warn"
          icon={<CloudOff aria-hidden />}
          className="mb-4"
          action={
            <div className="flex flex-wrap items-center gap-3">
              <Button size="sm" icon={<FolderSearch className="size-4" aria-hidden />} busy={relinkPreview.isPending} onClick={() => void chooseNewFolder()} data-testid="event-relink">
                ระบุตำแหน่งใหม่…
              </Button>
              <Button size="sm" icon={<FolderMinus className="size-4" aria-hidden />} onClick={removal.askRemoveEvent} data-testid="event-remove-deleted">
                นำออกจากคลัง…
              </Button>
              <HelpLink topic="folder-missing" />
            </div>
          }
        >
          <span data-testid="event-source-notice" data-offline={data.sourceOffline || undefined}>
            {data.sourceOffline
              ? 'ไดรฟ์ของโฟลเดอร์นี้ไม่ได้ต่ออยู่ (หรือแอปเปิดโฟลเดอร์ไม่ได้) ต่อไดรฟ์แล้วใช้ได้ตามเดิมโดยไม่ต้องทำอะไร ถ้าย้ายโฟลเดอร์ไปที่อื่นแล้ว ให้ระบุตำแหน่งใหม่'
              : 'ไม่พบโฟลเดอร์นี้ที่ตำแหน่งเดิม (ถูกลบ ย้าย หรือเปลี่ยนชื่อ) ถ้าย้ายหรือเปลี่ยนชื่อ ให้ระบุตำแหน่งใหม่ ถ้าลบไปแล้ว นำกิจกรรมนี้ออกจากคลังได้ (ชื่อบุคคลถูกเก็บไว้ นำกลับได้)'}{' '}
            ระหว่างนี้ยังดูภาพย่อ ค้นหา และดูชื่อบุคคลได้ตามเดิม แต่เปิดต้นฉบับ ส่งออก และตรวจรูปใหม่ไม่ได้ และใบหน้าของกิจกรรมนี้ไม่ขึ้นในหน้าตรวจสอบใบหน้า
          </span>
        </InlineNotice>
      )}
      {data.sourceAvailable && data.unavailablePhotoCount > 0 && (
        <InlineNotice
          tone="warn"
          icon={<ImageOff aria-hidden />}
          className="mb-4"
          action={
            <Button size="sm" icon={<ImageMinus className="size-4" aria-hidden />} onClick={removal.askRemoveMissing} data-testid="event-missing-remove">
              นำรูปที่ไม่พบไฟล์ออก…
            </Button>
          }
        >
          <span data-testid="event-missing-notice">
            การตรวจครั้งล่าสุดไม่พบไฟล์ของ {formatCount(data.unavailablePhotoCount)} รูปในโฟลเดอร์นี้ ถ้าย้ายไฟล์กลับมาแล้ว กด “ตรวจรูปใหม่” · ถ้าลบไปแล้ว นำรูปเหล่านี้ออกจากคลังได้
            (ชื่อบุคคลถูกเก็บไว้)
          </span>
        </InlineNotice>
      )}
      {exporting && <EventExportDialog jobId={data.id} onClose={() => setExporting(false)} />}
      <RelinkDialog preview={relinkPreview.data ?? null} onClose={() => relinkPreview.reset()} />

      {job && (
        <div className="mb-4">
          <JobStrip job={job} />
        </div>
      )}

      <Tabs<EventTab>
        label={`ส่วนของ${noun}`}
        testId="event-tab"
        value={tab}
        onChange={(value) => patchParams({ tab: value === 'photos' ? null : value })}
        items={[
          { value: 'photos', label: 'รูปภาพ' },
          { value: 'people', label: `บุคคลที่พบ${data.people.length ? ` (${formatCount(data.people.length)})` : ''}` },
          { value: 'info', label: kind === 'event' ? 'ข้อมูลกิจกรรม' : 'ข้อมูลงาน' },
          { value: 'history', label: 'ประวัติการประมวลผล' },
        ]}
        className="mb-4"
      />

      {tab === 'photos' && (
        <PhotosTab
          event={data}
          personId={params.get('person')}
          faceFilter={parseFaceFilter(params.get('face'))}
          editFilter={parseEditFilter(params.get('ed'))}
          flagFilter={parseFlagFilter(params.get('fl'))}
          sort={parseSort(params.get('sort'), 'taken_asc')}
          onChange={({ person, face, ed, fl, sort }) =>
            patchParams({ person, face: face === 'any' ? null : face, ed: ed === 'any' ? null : ed, fl: fl === 'any' ? null : fl, sort: sort === 'taken_asc' ? null : sort })
          }
          scanning={Boolean(job)}
          // เริ่มเมื่อ URL เปลี่ยนเป็นคนนั้น + "ยังไม่แต่ง" แล้วจริง (react-router เปลี่ยน URL แบบ transition ช้ากว่า state นี้)
          autoEdit={autoEdit !== null && autoEdit === params.get('person') && params.get('ed') === 'unedited'}
          onAutoEditHandled={(opened) => {
            setAutoEdit(null);
            if (!opened) toast.success('รูปของคนนี้ในงานนี้แต่งครบแล้ว');
          }}
        />
      )}
      {tab === 'people' && (
        <PeopleTab
          event={data}
          search={params.get('pq') ?? ''}
          onSearch={(pq) => patchParams({ pq })}
          onShowPhotos={(id) => patchParams({ tab: null, person: id, face: null, ed: null, fl: null })}
          onEditPhotos={(id) => {
            patchParams({ tab: null, person: id, face: null, ed: 'unedited', fl: null });
            setAutoEdit(id);
          }}
        />
      )}
      {tab === 'info' && <InfoTab key={data.recordVersion} event={data} />}
      {tab === 'history' && <HistoryTab event={data} />}
    </Page>
      )}
    </RemoveFromLibrary>
  );
}

function FinishedLine({ event, finishedAt }: { event: EventDetail; finishedAt: string }) {
  return (
    <p className="mt-2.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted" data-testid="job-finished">
      <span className="inline-flex items-center gap-1.5">
        <CircleCheck className="size-4 text-ok" aria-hidden /> เสร็จเมื่อ {formatInstant(finishedAt)}
      </span>
      {event.outputEventId && (
        <Link to={`/events/${event.outputEventId}`} className="font-semibold text-action hover:underline" data-testid="job-output-event">
          เปิดกิจกรรมที่ส่งออกไว้
        </Link>
      )}
    </p>
  );
}

function PhotosTab({
  event,
  personId,
  faceFilter,
  editFilter,
  flagFilter,
  sort,
  onChange,
  scanning,
  autoEdit,
  onAutoEditHandled,
}: {
  event: EventDetail;
  personId: string | null;
  faceFilter: SearchParams['faceFilter'];
  editFilter: EditFilter;
  flagFilter: FlagFilter;
  sort: SearchParams['sort'];
  onChange: (patch: { person?: string | null; face?: SearchParams['faceFilter']; ed?: EditFilter; fl?: FlagFilter; sort?: SearchParams['sort'] }) => void;
  scanning: boolean;
  autoEdit: boolean;
  onAutoEditHandled: (opened: boolean) => void;
}) {
  const onPersonChange = (person: string | null) => onChange({ person });
  const [cullOpen, setCullOpen] = useState(false);
  // คน filter ที่มาจากหน้าบุคคลอาจยังไม่อยู่ในรายชื่อของงาน (เช่นถูกเอาออกแล้ว) ก็ยังแสดง chip ให้ล้างได้
  const selectedPerson = event.people.find((p) => p.person.id === personId)?.person ?? null;
  const query = useMemo<PhotoQuery>(
    () => ({
      eventIds: [event.id],
      personIds: personId ? [personId] : [],
      personMode: 'all',
      faceFilter,
      sort,
      limit: PHOTO_PAGE_SIZE,
      // คนในงานนับรูปที่ AI จัดให้ด้วย (ตรงกับตัวเลขบนชิป) · ป้ายชื่อบนรูปบอกคนที่ AI จัดให้ด้วยรูปประกาย
      includeSuggested: true,
      editFilter,
      flagFilter,
    }),
    [event.id, personId, faceFilter, sort, editFilter, flagFilter],
  );
  const filtered = Boolean(personId) || faceFilter !== 'any' || editFilter !== 'any' || flagFilter !== 'any';
  const clearFilters = () => onChange({ person: null, face: 'any', ed: 'any', fl: 'any' });
  // ป้ายคนเป็นทางลัดของคนแรก ๆ (ปักหมุด/รูปมากขึ้นก่อน) ไม่เกินราวหนึ่งบรรทัด — ทุกคนในงานหาได้จากช่องค้นหาบุคคล
  const shownPeople = event.people.slice(0, PERSON_CHIP_LIMIT);
  const morePeople = event.people.length - shownPeople.length;

  return (
    <div>
      <div className="mb-3.5 space-y-2.5">
        {/* แถวบุคคล: ทุกคน · ช่องค้นหาบุคคลของงานนี้ · ป้ายทางลัด — ตัวกรองอยู่แถวของตัวเองข้างล่าง ไม่แทรกกลางรายชื่อ */}
        <div className="flex flex-wrap items-center gap-2" role="group" aria-label="กรองตามบุคคลในงานนี้" data-testid="event-person-chips">
          <PersonChip active={!personId} onClick={() => onPersonChange(null)} label="ทุกคน" testId="event-person-all" />
          {event.people.length > 0 && <EventPersonSelect people={event.people} personId={personId} onChange={onPersonChange} />}
          {shownPeople.map((item) => (
            <PersonChip
              key={item.person.id}
              active={personId === item.person.id}
              onClick={() => onPersonChange(personId === item.person.id ? null : item.person.id)}
              label={item.person.displayName}
              count={item.photoCount}
              asset={item.person.coverAsset}
              pinned={item.pinned}
              testId="event-person-chip"
            />
          ))}
          {personId && !selectedPerson && <PersonChip active onClick={() => onPersonChange(null)} label="บุคคลที่เลือกไว้ (กดเพื่อล้าง)" testId="event-person-chip" />}
          {morePeople > 0 && (
            <span className="px-1 text-[13px] whitespace-nowrap text-muted" title="คนที่เหลืออยู่ในช่องค้นหาบุคคล" data-testid="event-person-more">
              +{formatCount(morePeople)} คน
            </span>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2" data-testid="event-photo-filters">
          <Select value={faceFilter} onChange={(e) => onChange({ face: e.target.value as SearchParams['faceFilter'] })} aria-label="กรองตามสถานะใบหน้า">
            <option value="any">ทุกสถานะใบหน้า</option>
            <option value="has_faces">มีใบหน้าที่ระบุไว้</option>
            <option value="no_person">ยังไม่มีชื่อบุคคล</option>
          </Select>
          <EditFilterSelect value={editFilter} onChange={(ed) => onChange({ ed })} />
          <FlagFilterSelect value={flagFilter} onChange={(fl) => onChange({ fl })} />
          {/* ตัวกรองจำไว้ข้ามการเข้าออก จึงต้องล้างได้ในที่เดียว ไม่ต้องไล่คืนทีละช่อง */}
          {filtered && (
            <Button variant="ghost" onClick={clearFilters} data-testid="event-clear-filters">
              ล้างตัวกรอง
            </Button>
          )}
          <Button icon={<Sparkles className="size-4" aria-hidden />} onClick={() => setCullOpen(true)} data-testid="event-cull-open">
            AI ช่วยคัด
          </Button>
          <CullDialog eventId={event.id} open={cullOpen} onOpenChange={setCullOpen} onShowPicked={() => onChange({ fl: 'picked' })} />
          <AutoEditButton key={event.id} eventId={event.id} />
          {/* การเรียงและขนาดภาพเป็นเรื่องการแสดงผล ไม่ใช่ตัวกรอง: ชิดขวาของแถว */}
          <div className="ml-auto flex flex-wrap items-center gap-2">
            <Select value={sort} onChange={(e) => onChange({ sort: e.target.value as SearchParams['sort'] })} aria-label="เรียงรูปตาม">
              <option value="taken_asc">วันถ่าย เก่า → ใหม่</option>
              <option value="taken_desc">วันถ่าย ใหม่ → เก่า</option>
              <option value="filename">ชื่อไฟล์</option>
              <option value="added_desc">เพิ่มล่าสุด</option>
            </Select>
            <ThumbSizeSlider />
          </div>
        </div>
      </div>
      <PhotoResults
        sizeControl={false}
        exportVariant={event.kind === 'edit' ? 'secondary' : 'primary'}
        query={query}
        label={`รูปใน${KIND[event.kind].noun} ${event.title}`}
        originLabel={`กลับไป${KIND[event.kind].noun}`}
        selectionKey={`${event.id}|${personId ?? ''}|${faceFilter}|${editFilter}|${flagFilter}`}
        autoEdit={autoEdit}
        onAutoEditHandled={onAutoEditHandled}
        summary={(meta) =>
          meta.total > 0 || (meta.coverage?.eligiblePhotos ?? 0) > 0 ? (
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
              {filtered && (
                <p className="text-sm text-muted" aria-live="polite">
                  พบ {formatCount(meta.total)} รูป{progressPhrase(editFilter, flagFilter)}จาก {formatCount(event.photoCount)} รูปในงานนี้
                  {selectedPerson ? ` ที่มี ${selectedPerson.displayName} (รวมที่ AI จัดให้)` : ''}
                </p>
              )}
              <EditProgress meta={meta} />
              <FlagSummary coverage={meta.coverage} />
            </div>
          ) : null
        }
        empty={
          editFilter === 'unedited' && faceFilter === 'any' ? (
            <EmptyState
              icon={<CircleCheck aria-hidden />}
              title={`แต่งรูป${flagFilter === 'any' ? '' : progressPhrase('any', flagFilter)}${selectedPerson ? `ของ ${selectedPerson.displayName} ` : ''}ในงานนี้ครบแล้ว`}
              description={`ไม่มีรูป${progressPhrase(editFilter, flagFilter)} — รูปที่แต่งแล้วมีป้าย “แต่งแล้ว” กำกับ`}
              action={<Button onClick={() => onChange({ ed: 'any', fl: 'any' })}>ดูทุกรูป</Button>}
            />
          ) : filtered ? (
            <EmptyState
              icon={<UserRoundSearch aria-hidden />}
              title="ไม่มีรูปที่ตรงกับตัวกรองนี้ในงานนี้"
              description="ลองล้างตัวกรองเพื่อดูรูปทั้งหมด"
              action={<Button onClick={clearFilters}>ล้างตัวกรอง</Button>}
            />
          ) : scanning ? (
            <LoadingBlock label="กำลังตรวจรายการไฟล์ในโฟลเดอร์ รูปจะปรากฏที่นี่เมื่อพบ…" />
          ) : (
            <EmptyState icon={<ImageOff aria-hidden />} title="โฟลเดอร์นี้ยังไม่มีรูป" description="เมื่อมีรูปเพิ่มในโฟลเดอร์ กด “ตรวจรูปใหม่” เพื่อนำเข้ามา" />
          )
        }
      />
    </div>
  );
}

/** จำนวนป้ายคนทางลัด (ราวหนึ่งบรรทัด) — คนที่เหลืออยู่ในช่องค้นหาบุคคล */
const PERSON_CHIP_LIMIT = 6;

function PersonChip({
  active,
  onClick,
  label,
  count,
  asset,
  pinned,
  testId,
}: {
  active: boolean;
  onClick: () => void;
  label: string;
  count?: number;
  asset?: string | null;
  pinned?: boolean;
  testId: string;
}) {
  return (
    <button
      type="button"
      aria-pressed={active}
      onClick={onClick}
      data-testid={testId}
      className={cn(
        'inline-flex h-10 max-w-[220px] items-center gap-2 rounded-control border text-sm font-semibold transition-colors',
        asset !== undefined ? 'pr-3.5 pl-1.5' : 'px-4',
        active ? 'border-brand-line bg-brand-soft text-action' : 'border-line-strong bg-surface text-ink hover:bg-sunken',
      )}
    >
      {asset !== undefined && <FaceAvatar asset={asset} name={label} decorative className="size-7 text-xs" />}
      {pinned && <Pin className="size-3.5 shrink-0 text-action" fill="currentColor" aria-label="ปักหมุดไว้" />}
      <span className="truncate">{label}</span>
      {count !== undefined && <span className="shrink-0 text-[12.5px] font-normal text-muted">{formatCount(count)}</span>}
    </button>
  );
}

function PeopleTab({
  event,
  search,
  onSearch,
  onShowPhotos,
  onEditPhotos,
}: {
  event: EventDetail;
  search: string;
  onSearch: (text: string) => void;
  onShowPhotos: (personId: string) => void;
  onEditPhotos: (personId: string) => void;
}) {
  const capabilities = useCapabilities();
  const [text, setText] = useTextParam(search, onSearch);
  const { term, options: shown, searching } = useEventPeopleSearch(event.people, text);
  // เลือกหลายคนเพื่อส่งออกแยกโฟลเดอร์ตามบุคคล: นับเฉพาะคนที่ยังแสดงอยู่ตามคำค้น
  const [selectedIds, setSelectedIds] = useState<ReadonlySet<string>>(new Set());
  const [exporting, setExporting] = useState<{ personIds: string[]; count: number } | null>(null);
  const selected = shown.filter((item) => selectedIds.has(item.person.id));
  const selectedPhotos = selected.reduce((sum, item) => sum + item.photoCount, 0);
  const toggle = (id: string) =>
    setSelectedIds((current) => {
      const next = new Set(current);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  const selectShown = () => setSelectedIds(new Set(shown.map((item) => item.person.id)));

  if (event.people.length === 0) {
    return (
      <EmptyState
        icon={<UserRoundSearch aria-hidden />}
        title="ยังไม่พบบุคคลในงานนี้"
        description={
          capabilities.data?.faceAnalysis.available
            ? 'ตั้งชื่อใบหน้าของงานนี้ได้จากหน้าตรวจสอบใบหน้า หรือคลิกกรอบใบหน้าในตัวดูภาพ รายชื่อจะปรากฏที่นี่'
            : 'เปิดรูปในแท็บรูปภาพ แล้วกด “เพิ่มกรอบใบหน้า” เพื่อบอกว่าเป็นใคร รายชื่อจะปรากฏที่นี่'
        }
      />
    );
  }
  return (
    <div>
      <p className="mb-3 text-sm text-muted">
        คนในงานนี้ ทั้งที่ยืนยันแล้วและที่ AI จัดให้ (ยังไม่มีคนตรวจ) · คนที่ปักหมุดไว้ขึ้นก่อน · จำนวนรูปนับแบบไม่ซ้ำ · “ส่งออก” = สำเนารูปของคนนั้นในงานนี้ ลงโฟลเดอร์ชื่อคนนั้น
      </p>
      <div className="mb-3 flex flex-wrap items-center gap-2.5">
        <div className="relative min-w-[220px] flex-1 sm:max-w-[320px]">
          <Search className="pointer-events-none absolute top-1/2 left-3 size-[18px] -translate-y-1/2 text-muted" aria-hidden />
          <TextInput type="search" aria-label="ค้นชื่อบุคคลในงานนี้" value={text} onChange={(e) => setText(e.target.value)} placeholder="ค้นชื่อบุคคลในงานนี้" className="pl-10" data-testid="event-people-search" />
        </div>
        <p className="text-sm text-muted" aria-live="polite">
          {term ? `พบ ${formatCount(shown.length)} จาก ${formatCount(event.people.length)} คน` : `${formatCount(event.people.length)} คน`}
        </p>
        {shown.length > 0 && selected.length < shown.length && (
          <Button size="sm" variant="ghost" className="ml-auto" onClick={selectShown} data-testid="event-people-select-all">
            เลือกทั้งหมด ({formatCount(shown.length)})
          </Button>
        )}
      </div>
      {shown.length === 0 ? (
        <EmptyState
          icon={<UserRoundSearch aria-hidden />}
          title={searching ? 'กำลังค้นหา…' : `ไม่พบ “${term}” ในงานนี้`}
          action={<Button onClick={() => setText('')}>ล้างคำค้น</Button>}
        />
      ) : (
        <ul className="grid grid-cols-[repeat(auto-fill,minmax(320px,1fr))] gap-3">
          {shown.map((item) => {
            const confirmed = item.photoCount - item.aiPhotoCount;
            const checked = selectedIds.has(item.person.id);
            return (
              <li
                key={item.person.id}
                className={cn('rounded-card border bg-surface p-3 shadow-card', checked ? 'border-brand ring-2 ring-brand' : 'border-line')}
                data-testid="event-person-row"
                data-person-id={item.person.id}
              >
                <div className="flex items-center gap-3">
                  <button
                    type="button"
                    role="checkbox"
                    aria-checked={checked}
                    aria-label={`เลือก ${item.person.displayName}`}
                    onClick={() => toggle(item.person.id)}
                    data-testid="event-person-select-box"
                    className={cn(
                      'flex size-6 shrink-0 items-center justify-center rounded-md border-2 transition-colors',
                      checked ? 'border-action bg-action text-on-action' : 'border-line-strong bg-surface text-transparent hover:border-action',
                    )}
                  >
                    <Check className="size-4" strokeWidth={3} aria-hidden />
                  </button>
                  <FaceAvatar asset={item.person.coverAsset} name={item.person.displayName} shape="rounded" decorative className="size-14 text-xl" />
                  <div className="min-w-0 flex-1">
                    <Link to={`/people/${item.person.id}`} className="flex items-center gap-1.5 text-[15.5px] font-bold text-ink hover:text-action hover:underline">
                      {item.pinned && <Pin className="size-3.5 shrink-0 text-action" fill="currentColor" aria-label="ปักหมุดไว้" />}
                      <span className="truncate">{item.person.displayName}</span>
                    </Link>
                    <p className="flex flex-wrap items-center gap-x-2 text-[13px] text-muted">
                      <span className="font-semibold text-ink">{formatCount(item.photoCount)} รูป</span>
                      {confirmed > 0 && (
                        <span className="inline-flex items-center gap-1">
                          <CircleCheck className="size-3.5 text-ok" aria-hidden />
                          ยืนยัน {formatCount(confirmed)}
                        </span>
                      )}
                      {item.aiPhotoCount > 0 && (
                        <span className="inline-flex items-center gap-1">
                          <Sparkles className="size-3.5 text-brand" aria-hidden />
                          AI จัดให้ {formatCount(item.aiPhotoCount)}
                        </span>
                      )}
                    </p>
                    <p className="text-[12.5px] text-muted" data-testid="event-person-unedited">
                      {item.uneditedPhotoCount > 0 ? `ยังไม่แต่ง ${formatCount(item.uneditedPhotoCount)} รูป` : 'แต่งครบทุกรูปแล้ว'}
                    </p>
                  </div>
                </div>
                <div className="mt-2.5 flex flex-wrap gap-1.5 pl-9">
                  <Button size="sm" onClick={() => onShowPhotos(item.person.id)} title="ดูรูปของคนนี้ในงานนี้">
                    ดูรูป
                  </Button>
                  <Button
                    size="sm"
                    icon={<SlidersHorizontal className="size-4" aria-hidden />}
                    disabled={item.uneditedPhotoCount === 0}
                    onClick={() => onEditPhotos(item.person.id)}
                    title="แต่งรูปของคนนี้ที่ยังไม่แต่ง ทีละรูป"
                    data-testid="event-person-edit"
                  >
                    แต่งรูป
                  </Button>
                  <Button
                    size="sm"
                    icon={<Upload className="size-4" aria-hidden />}
                    onClick={() => setExporting({ personIds: [item.person.id], count: item.photoCount })}
                    title={`ส่งออกสำเนารูปของ ${item.person.displayName} ในงานนี้`}
                    data-testid="event-person-export"
                  >
                    ส่งออก
                  </Button>
                </div>
              </li>
            );
          })}
        </ul>
      )}
      <PeopleExportBar
        count={selected.length}
        photoCount={selectedPhotos}
        visibleCount={shown.length}
        scope="ในงานนี้"
        onSelectVisible={selectShown}
        onClear={() => setSelectedIds(new Set())}
        onExport={() => setExporting({ personIds: selected.map((item) => item.person.id), count: selectedPhotos })}
      />
      {exporting && (
        <ExportDialog open onOpenChange={(open) => !open && setExporting(null)} people={{ personIds: exporting.personIds, eventId: event.id }} count={exporting.count} />
      )}
    </div>
  );
}

/** ข้อมูลกิจกรรมที่แก้ค้างไว้ยังไม่ได้บันทึก (จำจนปิดแอป) · ใช้ได้เฉพาะกับข้อมูลรุ่นที่แก้จากมัน */
const infoDrafts = new Map<Id, { version: number; title: string; eventDate: string; notes: string }>();

function InfoTab({ event }: { event: EventDetail }) {
  const { noun } = KIND[event.kind];
  const qc = useQueryClient();
  const stored = infoDrafts.get(event.id);
  const draft = stored?.version === event.recordVersion ? stored : undefined;
  const [title, setTitle] = useState(draft?.title ?? event.title);
  const [eventDate, setEventDate] = useState(draft?.eventDate ?? event.eventDate ?? '');
  const [notes, setNotes] = useState(draft?.notes ?? event.notes);
  const [touched, setTouched] = useState(false);
  const dirty = title !== event.title || eventDate !== (event.eventDate ?? '') || notes !== event.notes;
  useEffect(() => {
    if (dirty) infoDrafts.set(event.id, { version: event.recordVersion, title, eventDate, notes });
    else infoDrafts.delete(event.id);
  }, [dirty, event.id, event.recordVersion, title, eventDate, notes]);
  const titleError = touched && !title.trim() ? `กรุณากรอกชื่อ${noun}` : null;

  const save = useMutation({
    mutationFn: () => call('update_event', { eventId: event.id, expectedVersion: event.recordVersion, title: title.trim(), eventDate: eventDate || null, notes: notes.trim() }),
    onSuccess: (updated) => {
      qc.setQueryData(qk.event(event.id), updated);
      void qc.invalidateQueries({ queryKey: ['events'] });
      void qc.invalidateQueries({ queryKey: ['photos'] });
      toast.success(`บันทึกข้อมูล${noun}แล้ว ชื่อโฟลเดอร์จริงไม่เปลี่ยน`);
    },
  });
  const conflict = isErrorCode(save.error, 'VERSION_CONFLICT');

  const copyPath = async () => {
    try {
      await navigator.clipboard.writeText(event.folderPath);
      toast.success('คัดลอกตำแหน่งโฟลเดอร์แล้ว');
    } catch {
      toast.error('คัดลอกไม่สำเร็จ เลือกข้อความแล้วคัดลอกเองได้');
    }
  };

  return (
    <form
      className="max-w-[680px] space-y-4 rounded-card border border-line bg-surface p-6 shadow-card"
      onSubmit={(e) => {
        e.preventDefault();
        setTouched(true);
        if (!title.trim() || !dirty || save.isPending) return;
        save.mutate();
      }}
    >
      <Field label={`ชื่อ${noun}`} error={titleError} hint="แก้เฉพาะชื่อที่แสดงในแอป ไม่เปลี่ยนชื่อโฟลเดอร์จริง">
        {(props) => <TextInput {...props} value={title} invalid={Boolean(titleError)} onChange={(e) => setTitle(e.target.value)} onBlur={() => setTouched(true)} data-testid="event-title-input" />}
      </Field>
      <Field
        label={event.kind === 'event' ? 'วันที่กิจกรรม' : 'วันที่ถ่ายงาน'}
        optional
        hint={
          eventDate
            ? `${event.dateSource === 'folder_name' && eventDate === event.eventDate ? 'เสนอจากชื่อโฟลเดอร์ · ' : ''}ไม่เปลี่ยนวันถ่ายในไฟล์รูป`
            : 'ยังไม่ระบุวันที่'
        }
      >
        {(props) => (
          <div className="flex items-center gap-2">
            <DateField {...props} value={eventDate} onChange={setEventDate} testId="event-date-input" />
            {eventDate && (
              <Button variant="ghost" size="sm" onClick={() => setEventDate('')}>
                ล้างวันที่
              </Button>
            )}
          </div>
        )}
      </Field>
      <Field label="หมายเหตุ" optional>
        {(props) => <TextArea {...props} value={notes} onChange={(e) => setNotes(e.target.value)} rows={3} />}
      </Field>
      <div>
        <p className="mb-1.5 text-sm font-semibold text-ink">โฟลเดอร์ต้นทาง</p>
        <div className="flex items-start gap-1.5 rounded-xl bg-sunken px-3 py-2">
          <p className="min-w-0 flex-1 text-[13px] break-all text-muted select-text" data-selectable>
            {event.folderPath}
          </p>
          <IconButton label="คัดลอกตำแหน่งโฟลเดอร์" size="sm" onClick={() => void copyPath()}>
            <Copy className="size-4" aria-hidden />
          </IconButton>
        </div>
      </div>

      {save.isError && (
        <InlineNotice
          tone={conflict ? 'warn' : 'danger'}
          icon={<TriangleAlert aria-hidden />}
          action={
            conflict ? (
              <Button size="sm" onClick={() => void qc.invalidateQueries({ queryKey: qk.event(event.id) })}>
                โหลดข้อมูลล่าสุด
              </Button>
            ) : undefined
          }
        >
          {conflict ? 'ข้อมูลนี้เปลี่ยนหลังจากที่เปิดหน้านี้ กรุณาตรวจข้อมูลล่าสุดก่อนบันทึก' : errorMessage(save.error)}
        </InlineNotice>
      )}

      <div className="flex items-center justify-end gap-2.5 border-t border-line pt-4">
        {dirty && <span className="mr-auto text-[13.5px] text-muted">มีการแก้ไขที่ยังไม่บันทึก</span>}
        <Button
          disabled={!dirty || save.isPending}
          onClick={() => {
            setTitle(event.title);
            setEventDate(event.eventDate ?? '');
            setNotes(event.notes);
            save.reset();
          }}
        >
          คืนค่าเดิม
        </Button>
        <Button type="submit" variant="primary" busy={save.isPending} disabled={!dirty} data-testid="event-save">
          บันทึกการแก้ไข
        </Button>
      </div>
    </form>
  );
}

function HistoryTab({ event }: { event: EventDetail }) {
  if (event.jobs.length === 0) {
    return <EmptyState title={`ยังไม่มีประวัติการประมวลผลของ${KIND[event.kind].noun}นี้`} description="เมื่อเพิ่มหรือตรวจรูปใหม่ ผลของแต่ละรอบจะถูกเก็บไว้ที่นี่" />;
  }
  return (
    <div>
      <p className="mb-3 text-sm text-muted">
        ข้อมูลรูปพร้อม {formatCount(event.thumbReadyCount)} จาก {formatCount(event.photoCount)} รูป
        {event.failedCount > 0 ? ` · อ่านไม่ได้ ${formatCount(event.failedCount)} รูป` : ''}
      </p>
      <ul className="space-y-3">
        {event.jobs.map((job) => (
          <JobCard key={job.id} job={job} />
        ))}
      </ul>
    </div>
  );
}
