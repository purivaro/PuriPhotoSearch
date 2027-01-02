import { useEffect, useState } from 'react';
import { keepPreviousData, useQuery } from '@tanstack/react-query';
import { CircleAlert, CircleCheck, Info } from 'lucide-react';
import { useNavigate } from 'react-router';
import { useFolderChooser } from '@/app/FolderChooser';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { ErrorState, InlineNotice, LoadingBlock } from '@/components/ui/Feedback';
import { Field, Segmented, TextInput } from '@/components/ui/Form';
import { useEventRootDialog } from '@/features/events/EventRootDialog';
import { errorMessage, formatCount, formatThaiDate } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { Commands, EventExportPlan, EventExportSuggestion, Id } from '@/lib/ipc/types';
import { useEventRoot } from '@/lib/queries';
import { useSettings } from '@/stores/settings';
import { eventExportForm, withDraft, type EventExportDraft } from './eventExportChoice';
import { NamingPicker } from './OutputPickers';
import { PlanNotices, PlanSamples, PlanTotal, isWaiting } from './PlanParts';
import { ResizePicker } from './ResizePicker';
import { toNaming } from './outputChoice';
import { toResize } from './resizeChoice';
import { useExportRun } from './useExportRun';

type PreviewArgs = Commands['preview_event_export'][0];

/**
 * ส่งออกงานแต่งภาพเป็นกิจกรรม (DECISIONS ข้อ 104): โฟลเดอร์ใหม่ในโฟลเดอร์ปี แล้วขึ้นเป็นกิจกรรมเอง
 * เปิดมามีปลายทางและชื่อพร้อมกดส่งออก · วางเฉพาะตอนเปิด (`{open && …}`)
 */
export function EventExportDialog({ jobId, onClose }: { jobId: Id; onClose: () => void }) {
  const suggestion = useQuery({
    // ขึ้นต้นด้วย 'events' จึงโหลดใหม่เองเมื่อผูกโฟลเดอร์กิจกรรมหรือคัดรูปเพิ่ม
    queryKey: ['events', 'export-suggestion', jobId],
    queryFn: () => call('suggest_event_export', { jobId }),
    gcTime: 0,
  });
  if (suggestion.data) return <ExportForm jobId={jobId} suggestion={suggestion.data} onClose={onClose} />;
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()} title="ส่งออกเป็นกิจกรรม" size="lg" footer={<Button onClick={onClose}>ยกเลิก</Button>}>
      {suggestion.isError ? <ErrorState compact error={suggestion.error} onRetry={() => void suggestion.refetch()} /> : <LoadingBlock className="py-10" />}
    </Dialog>
  );
}

function ExportForm({ jobId, suggestion, onClose }: { jobId: Id; suggestion: EventExportSuggestion; onClose: () => void }) {
  const choose = useFolderChooser();
  const navigate = useNavigate();
  const settings = useSettings((s) => s.eventExport);
  const setSettings = useSettings((s) => s.setEventExport);
  const edit = (patch: EventExportDraft) => setSettings(withDraft(settings, jobId, patch));
  const { photos, yearFolder, folderName } = eventExportForm(suggestion, settings.drafts[jobId]);
  const root = useEventRoot();
  const bind = useEventRootDialog({ onSaved: () => edit({ yearFolder: undefined }) });

  const resize = toResize(settings.resize);
  const naming = toNaming(settings.naming, photos === 'picked' ? suggestion.picked : suggestion.notRejected);
  const nameError = folderName.trim() ? null : 'ใส่ชื่อโฟลเดอร์';
  const request: PreviewArgs | null =
    yearFolder && !nameError && 'resize' in resize && 'naming' in naming ? { jobId, photos, yearFolder, folderName: folderName.trim(), resize: resize.resize, naming: naming.naming } : null;
  // ตรวจแผนเมื่อหยุดพิมพ์สักครู่ · ครั้งแรกตรวจทันที
  const key = request ? JSON.stringify(request) : '';
  const [settled, setSettled] = useState(key);
  useEffect(() => {
    const timer = window.setTimeout(() => setSettled(key), 300);
    return () => window.clearTimeout(timer);
  }, [key]);

  const [started, setStarted] = useState(false);
  const preview = useQuery({
    queryKey: ['event-export-plan', settled],
    queryFn: () => call('preview_event_export', JSON.parse(settled) as PreviewArgs),
    enabled: settled !== '' && !started,
    placeholderData: keepPreviousData,
    staleTime: Infinity,
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
  });
  const plan = settled === '' ? null : (preview.data ?? null);
  const run = useExportRun({
    open: true,
    plan,
    onClose,
    onStarted: () => {
      setStarted(true);
      // ครั้งต่อไปแอปเสนอโฟลเดอร์ของกิจกรรมที่ได้ให้เอง
      setSettings(withDraft(useSettings.getState().eventExport, jobId, null));
    },
  });

  if (run.view) {
    return (
      <Dialog open onOpenChange={(open) => !open && onClose()} title="ส่งออกเป็นกิจกรรม" size="lg" footer={run.view.footer}>
        {run.view.body}
      </Dialog>
    );
  }

  // แผนที่แสดงยังไม่ตรงกับที่เลือกล่าสุด: ยังไม่ให้เริ่ม
  const outdated = key !== settled || preview.isFetching;
  const event = plan?.event ?? null;
  // ส่งออกครบอยู่แล้ว: ไม่ใช่ข้อผิดพลาด
  const complete = plan !== null && plan.plannedOutputCount === 0 && (event?.alreadyExported ?? 0) > 0;
  const pickFolder = async () => {
    const picked = await choose({ title: 'เลือกที่วางโฟลเดอร์กิจกรรม', hint: 'แอปจะสร้างโฟลเดอร์ของกิจกรรมไว้ข้างในโฟลเดอร์ที่เลือก เช่น Photos/2570' });
    if (picked) edit({ yearFolder: picked });
  };

  return (
    <Dialog
      open
      onOpenChange={(open) => !open && onClose()}
      dismissible={!run.start.isPending}
      title="ส่งออกเป็นกิจกรรม"
      size="lg"
      footer={
        <>
          {plan && <PlanTotal plan={plan} outdated={outdated} />}
          <Button onClick={onClose}>ยกเลิก</Button>
          <Button
            variant="primary"
            disabled={!plan || !plan.canStart || plan.plannedOutputCount === 0 || outdated || isWaiting(plan)}
            busy={run.start.isPending}
            onClick={() => plan && run.start.mutate(plan.planId)}
            data-testid="event-export-confirm"
          >
            {plan && plan.plannedOutputCount > 0 ? `ส่งออก ${formatCount(plan.plannedOutputCount)} รูป` : 'ส่งออก'}
          </Button>
        </>
      }
    >
      <div className="space-y-4" data-testid="event-export" aria-busy={outdated || undefined}>
        <div className="space-y-3 rounded-xl border border-line px-4 py-3">
          <div className="flex items-start gap-3">
            <div className="min-w-0 flex-1">
              <p className="text-[13px] font-semibold text-muted">วางไว้ใน</p>
              <p className="text-sm break-words text-ink select-text" data-selectable data-testid="event-export-year">
                {yearFolder ?? 'ยังไม่ได้เลือก'}
              </p>
            </div>
            <Button size="sm" onClick={() => void pickFolder()} data-testid="event-export-change">
              {yearFolder ? 'เปลี่ยน' : 'เลือกโฟลเดอร์'}
            </Button>
          </div>
          {root.data === null && (
            <p className="flex flex-wrap items-center gap-x-2 text-[13px] text-muted">
              ผูกโฟลเดอร์กิจกรรมไว้ แอปจะเลือกโฟลเดอร์ปีให้เอง
              <button type="button" onClick={bind.pick} className="font-semibold text-action hover:underline" data-testid="event-export-bind">
                ผูกโฟลเดอร์…
              </button>
            </p>
          )}
          {root.data && !root.data.available && <p className="text-[13px] text-warn">เปิดโฟลเดอร์กิจกรรมไม่ได้ตอนนี้: {root.data.path}</p>}
          <Field label="ชื่อโฟลเดอร์" error={nameError} hint={event && <EventLine event={event} />}>
            {(props) => <TextInput {...props} value={folderName} onChange={(e) => edit({ folderName: e.target.value })} maxLength={120} invalid={Boolean(nameError)} data-testid="event-export-name" />}
          </Field>
        </div>

        <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 rounded-xl border border-line px-4 py-3">
          <span className="text-sm font-semibold text-ink">รูป</span>
          {suggestion.picked > 0 ? (
            <Segmented
              label="รูปที่จะส่งออก"
              value={photos}
              onChange={(value) => edit({ photos: value })}
              options={[
                { value: 'picked', label: `ที่คัดไว้ ${formatCount(suggestion.picked)}` },
                { value: 'not_rejected', label: `ทุกรูปที่ไม่ได้คัดออก ${formatCount(suggestion.notRejected)}` },
              ]}
              testId="event-export-photos"
            />
          ) : (
            <span className="text-sm text-ink" data-testid="event-export-photos">
              {formatCount(suggestion.notRejected)} รูป{suggestion.notRejected < suggestion.total && ` (ไม่รวมที่คัดออก ${formatCount(suggestion.total - suggestion.notRejected)})`}
            </span>
          )}
          {event && !complete && (event.alreadyExported > 0 || event.changedSince > 0) && (
            <p className={`w-full text-[13px] text-muted ${outdated ? 'opacity-50' : ''}`} data-testid="event-export-before">
              {[
                event.alreadyExported > 0 && `ส่งออกไปแล้ว ${formatCount(event.alreadyExported)} รูป ไม่ทำซ้ำ`,
                event.changedSince > 0 && `แต่งเพิ่มหลังส่งออก ${formatCount(event.changedSince)} รูป ได้ไฟล์ใหม่ ไฟล์เดิมยังอยู่`,
              ]
                .filter(Boolean)
                .join(' · ')}
            </p>
          )}
        </div>

        <NamingPicker value={settings.naming} onChange={(value) => setSettings({ ...settings, naming: value })} error={'error' in naming ? naming.error : null}>
          {plan && <PlanSamples plan={plan} outdated={outdated} />}
        </NamingPicker>
        <ResizePicker
          value={settings.resize}
          onChange={(value) => setSettings({ ...settings, resize: value })}
          error={'error' in resize ? resize.error : null}
          className="rounded-xl border border-line px-4 py-3"
        />

        {preview.isError && settled !== '' && (
          <InlineNotice tone="danger" icon={<CircleAlert aria-hidden />}>
            {errorMessage(preview.error)}
          </InlineNotice>
        )}
        {plan && <PlanNotices plan={plan} onRecheck={() => void preview.refetch()} />}
        {complete ? (
          <InlineNotice
            tone="ok"
            icon={<CircleCheck aria-hidden />}
            action={
              event?.existing && (
                <Button
                  size="sm"
                  onClick={() => {
                    onClose();
                    void navigate(`/events/${event.existing?.id}`);
                  }}
                >
                  เปิดกิจกรรม
                </Button>
              )
            }
          >
            <span data-testid="event-export-complete">ส่งออกไปที่โฟลเดอร์นี้ครบแล้ว</span>
            <span className="block text-muted">อยากได้ขนาดอื่นอีกชุด ให้เปลี่ยนชื่อโฟลเดอร์</span>
          </InlineNotice>
        ) : (
          plan &&
          !plan.canStart && (
            <InlineNotice tone="danger" icon={<CircleAlert aria-hidden />}>
              {plan.blockedReason ?? 'ยังเริ่มส่งออกไม่ได้ กรุณาเลือกปลายทางอื่น'}
            </InlineNotice>
          )
        )}
        {run.startError(() => void preview.refetch())}
        <p className="flex items-center gap-1.5 text-[13px] text-muted">
          <Info className="size-4 shrink-0" aria-hidden />
          ไฟล์ของงานแต่งภาพอยู่ที่เดิม ไม่ถูกย้ายหรือลบ
        </p>
      </div>
      {bind.dialog}
    </Dialog>
  );
}

/** ชื่อและวันที่ของกิจกรรมที่จะได้ */
function EventLine({ event }: { event: EventExportPlan }) {
  return (
    <span data-testid="event-export-event">
      {event.existing ? 'เพิ่มรูปลงในกิจกรรม' : 'กิจกรรมใหม่'} “{event.title}” · {formatThaiDate(event.date) ?? 'ไม่ระบุวันที่'}
    </span>
  );
}
