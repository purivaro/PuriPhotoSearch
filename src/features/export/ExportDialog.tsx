import { useEffect, useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { CircleAlert, CircleCheck, FolderOpen, Info, TriangleAlert } from 'lucide-react';
import { useFolderChooser } from '@/app/FolderChooser';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { ErrorState, InlineNotice, LoadingBlock, ProgressBar } from '@/components/ui/Feedback';
import { jobStateLabel } from '@/features/jobs/jobText';
import { errorMessage, formatBytes, formatCount, isErrorCode, newRequestId } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { ExportFolder, ExportNaming, ExportPlan, ExportReport, ExportSizing, Id, JobSnapshot, SelectionSpec, WatermarkSpec } from '@/lib/ipc/types';
import { qk } from '@/lib/queries';
import { useSettings } from '@/stores/settings';
import { toast } from 'sonner';
import { ExportModels } from './ExportModels';
import { FolderPicker, NamingPicker } from './OutputPickers';
import { ResizePicker, type ResizeHints } from './ResizePicker';
import { toFolder, toNaming } from './outputChoice';
import { EXPORT_OPTIONS, toResize } from './resizeChoice';
import { WatermarkRow, useWatermarks } from './WatermarkDialog';
import { toWatermarkSpec } from './watermarkChoice';

/** ส่งออกแยกโฟลเดอร์ตามบุคคล: โฟลเดอร์ละคน ใส่ทุกรูปของคนนั้น — ทั้งคลัง หรือเฉพาะกิจกรรมเดียว */
export interface PeopleExport {
  personIds: Id[];
  /** เฉพาะรูปในกิจกรรมนี้ และครอบโฟลเดอร์บุคคลด้วยโฟลเดอร์ชื่อกิจกรรม */
  eventId?: Id;
}

interface ExportDialogBase {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** จำนวนรูปที่ผู้ใช้เห็นว่าเลือกไว้ (ยอดจริงใช้จากแผนของ Rust) */
  count: number;
  /** รูปที่ใช้แสดงตัวอย่างลายน้ำ (รูปแรกที่เลือก) */
  previewPhotoId?: Id | null;
  onFinished?: () => void;
}

/** ส่งออกรูปที่เลือก (`selection`) หรือส่งออกแยกตามบุคคล (`people`) อย่างใดอย่างหนึ่ง */
type ExportDialogProps = ExportDialogBase & ({ selection: SelectionSpec; people?: undefined } | { people: PeopleExport; selection?: undefined });

const FINISHED: JobSnapshot['state'][] = ['completed', 'completed_with_errors', 'cancelled', 'failed'];

/** คำอธิบายขนาดเมื่อใส่ลายน้ำ: ทุกสำเนาถูกบันทึกใหม่ ไม่มีการคัดลอกไฟล์เดิม */
const WATERMARK_HINTS: ResizeHints = {
  original: 'ขนาดภาพเท่าต้นฉบับ บันทึกใหม่เป็น JPEG เพื่อใส่ลายน้ำ',
  long_edge: 'ย่อเฉพาะรูปที่ใหญ่กว่านี้ รูปที่เล็กกว่าคงขนาดเดิม',
  max: 'แอปเลือกความละเอียดและคุณภาพที่ดีที่สุดที่ไฟล์ยังไม่เกินขนาดนี้ให้เอง',
};

interface ExportOptions {
  resize: ExportSizing;
  watermark: WatermarkSpec | null;
  folder: ExportFolder;
  naming: ExportNaming | null;
}

/** S18 — ส่งออกสำเนา: เลือกปลายทาง → ตรวจแผน → คัดลอก → รายงานรายไฟล์ (ต้นฉบับไม่ถูกย้ายหรือแก้) */
export function ExportDialog({ open, onOpenChange, selection, people, count, previewPhotoId = null, onFinished }: ExportDialogProps) {
  const qc = useQueryClient();
  const choose = useFolderChooser();
  const [plan, setPlan] = useState<ExportPlan | null>(null);
  /** ตัวเลือกที่แผนนี้คิดไว้ — ไม่ตรงกับที่เลือกอยู่ = ต้องตรวจแผนใหม่ */
  const [planKey, setPlanKey] = useState<string | null>(null);
  const [jobId, setJobId] = useState<Id | null>(null);
  const requestId = useRef(newRequestId());
  const triedStored = useRef(false);
  const choice = useSettings((s) => s.exportResize);
  const setChoice = useSettings((s) => s.setExportResize);
  const parsed = toResize(choice);
  const resize = 'resize' in parsed ? parsed.resize : null;
  const resizeError = 'error' in parsed ? parsed.error : null;
  const watermarkChoice = useSettings((s) => s.exportWatermark);
  const setWatermarkChoice = useSettings((s) => s.setExportWatermark);
  const watermarks = useWatermarks();
  const parsedWatermark = toWatermarkSpec(watermarkChoice, watermarks.data);
  // undefined = เปิดลายน้ำไว้แต่ยังเลือกไม่ครบ: ยังตรวจแผนไม่ได้
  const watermark = 'spec' in parsedWatermark ? parsedWatermark.spec : undefined;
  const watermarkError = 'error' in parsedWatermark ? parsedWatermark.error : null;
  const destination = useSettings((s) => s.exportDestination);
  const setDestination = useSettings((s) => s.setExportDestination);
  const folderChoice = useSettings((s) => s.exportFolder);
  const setFolderChoice = useSettings((s) => s.setExportFolder);
  const namingChoice = useSettings((s) => s.exportNaming);
  const setNamingChoice = useSettings((s) => s.setExportNaming);
  // แยกตามบุคคลมีโฟลเดอร์ละคนอยู่แล้ว ไม่มีตัวเลือกโฟลเดอร์
  const parsedFolder = people ? { folder: { mode: 'none' as const } } : toFolder(folderChoice, plan?.sourceFolders);
  const parsedNaming = toNaming(namingChoice, plan?.photoCount ?? count);
  const folderError = 'error' in parsedFolder ? parsedFolder.error : null;
  const namingError = 'error' in parsedNaming ? parsedNaming.error : null;
  const options: ExportOptions | null =
    resize && watermark !== undefined && 'folder' in parsedFolder && 'naming' in parsedNaming ? { resize, watermark, folder: parsedFolder.folder, naming: parsedNaming.naming } : null;
  // ชื่อโฟลเดอร์/ชื่อไฟล์ที่จำไว้ยังตั้งไม่ครบ: ตรวจแผนแบบไม่มีสองอย่างนี้ไปก่อน หน้าต่างจึงเปิดมาที่ช่องที่ต้องแก้ ไม่ค้างโดยไม่บอกเหตุ
  // (เริ่มส่งออกไม่ได้อยู่ดี เพราะแผนไม่ตรงกับ `options`)
  const drafted: ExportOptions | null = options ?? (resize && watermark !== undefined ? { resize, watermark, folder: { mode: 'none' }, naming: null } : null);
  const pickerOptions = watermarkChoice.enabled ? { options: EXPORT_OPTIONS, hints: WATERMARK_HINTS } : { options: EXPORT_OPTIONS };

  useEffect(() => {
    if (open) return;
    // ปิดแล้วเริ่มใหม่รอบหน้า (งานที่เริ่มไปแล้วทำต่อเบื้องหลัง)
    setPlan(null);
    setPlanKey(null);
    setJobId(null);
    triedStored.current = false;
    requestId.current = newRequestId();
  }, [open]);

  const preview = useMutation({
    mutationFn: ({ folder, ...args }: ExportOptions & { destination: string }) =>
      people ? call('preview_person_export', { personIds: people.personIds, eventId: people.eventId ?? null, ...args }) : call('preview_export', { selection, folder, ...args }),
    onSuccess: (result, { destination: _, ...used }) => {
      setPlan(result);
      setPlanKey(JSON.stringify(used));
      setDestination(result.destination);
    },
  });

  // เปลี่ยนตัวเลือกหลังเห็นแผนแล้ว: ตรวจแผนใหม่ (รอพิมพ์/เลื่อนเสร็จสักครู่) เพราะชื่อไฟล์ จำนวนที่ย่อ และขนาดรวมเปลี่ยนตาม
  const optionsKey = options ? JSON.stringify(options) : '';
  const planDestination = plan?.destination;
  const previewMutate = preview.mutate;
  useEffect(() => {
    if (!planDestination || !options || optionsKey === planKey || jobId) return;
    const timer = window.setTimeout(() => previewMutate({ destination: planDestination, ...options }), 300);
    return () => window.clearTimeout(timer);
    // ใช้ optionsKey แทน object ที่สร้างใหม่ทุก render จะได้ไม่ตรวจแผนซ้ำโดยค่าไม่เปลี่ยน
  }, [optionsKey, planDestination, planKey, jobId, previewMutate]);

  // เปิดครั้งถัดไป: ใช้ปลายทางเดิมเลย ไม่ต้องเลือกใหม่ทุกครั้ง (เปิดไม่ได้แล้ว = กลับไปให้เลือก พร้อมบอกเหตุ)
  useEffect(() => {
    if (!open || plan || jobId || triedStored.current || !destination || !drafted) return;
    triedStored.current = true;
    previewMutate({ destination, ...drafted });
  }, [open, plan, jobId, destination, Boolean(drafted), previewMutate]);

  const start = useMutation({
    mutationFn: (planId: Id) => call('start_export', { planId, requestId: requestId.current }),
    onSuccess: (job) => {
      setJobId(job.id);
      void qc.invalidateQueries({ queryKey: ['jobs'] });
    },
  });

  const job = useQuery({
    queryKey: qk.job(jobId ?? ''),
    queryFn: () => call('get_job', { jobId: jobId as Id }),
    enabled: Boolean(jobId),
    refetchInterval: (query) => (query.state.data && FINISHED.includes(query.state.data.state) ? false : 700),
  });
  const finished = Boolean(job.data && FINISHED.includes(job.data.state));

  const report = useQuery({
    queryKey: ['export-report', jobId],
    queryFn: () => call('get_export_report', { jobId: jobId as Id }),
    enabled: Boolean(jobId) && finished,
  });

  const notified = useRef<Id | null>(null);
  useEffect(() => {
    if (finished && jobId && notified.current !== jobId) {
      notified.current = jobId;
      onFinished?.();
    }
  }, [finished, jobId, onFinished]);

  const cancel = useMutation({ mutationFn: () => call('cancel_job', { jobId: jobId as Id }), onSuccess: () => void job.refetch() });

  const pickDestination = async () => {
    const picked = await choose({
      title: 'เลือกโฟลเดอร์ปลายทาง',
      hint: 'สำเนาจะถูกคัดลอกไปไว้ที่นี่ เลือกโฟลเดอร์ที่อยู่นอกโฟลเดอร์กิจกรรมในคลัง',
    });
    if (!picked || !drafted) return;
    start.reset();
    preview.mutate({ destination: picked, ...drafted });
  };
  // สร้างไฟล์ใหม่ (ย่อหรือใส่ลายน้ำ) แทนการคัดลอกไฟล์เดิม
  const converting = plan ? plan.copiedCount < plan.plannedOutputCount : true;

  const stale = isErrorCode(start.error, 'PREVIEW_STALE');
  let body: React.ReactNode;
  let footer: React.ReactNode;

  if (jobId) {
    const snapshot = job.data;
    if (!snapshot) {
      body = job.isError ? <ErrorState compact error={job.error} onRetry={() => void job.refetch()} /> : <LoadingBlock label="กำลังเริ่มส่งออก…" className="py-10" />;
      footer = <Button onClick={() => onOpenChange(false)}>ปิด</Button>;
    } else if (!finished) {
      const processed = snapshot.counts.done + snapshot.counts.failed + snapshot.counts.skipped;
      body = (
        <div className="space-y-3 py-2" data-testid="export-progress">
          <p className="text-[15px] font-semibold text-ink" aria-live="polite">
            {snapshot.state === 'cancel_requested'
              ? 'กำลังยกเลิกหลังไฟล์ที่กำลังคัดลอก…'
              : `${converting ? 'ส่งออกแล้ว' : 'คัดลอกแล้ว'} ${formatCount(processed)} จาก ${formatCount(snapshot.counts.total)} ไฟล์`}
          </p>
          <ProgressBar value={processed} max={snapshot.counts.total} label="ความคืบหน้าการส่งออก" />
          <p className="text-[13.5px] text-muted">
            สถานะ: {jobStateLabel(snapshot.state)} · ปิดหน้าต่างนี้ได้ งานจะทำต่อเบื้องหลังและดูผลได้ที่ “งานและประวัติ”
          </p>
        </div>
      );
      footer = (
        <>
          <Button variant="danger" busy={cancel.isPending} disabled={snapshot.state === 'cancel_requested'} onClick={() => cancel.mutate()}>
            ยกเลิกส่วนที่เหลือ
          </Button>
          <Button onClick={() => onOpenChange(false)}>ซ่อนหน้าต่าง</Button>
        </>
      );
    } else {
      body = report.isPending ? (
        <LoadingBlock label="กำลังสรุปผลการส่งออก…" className="py-10" />
      ) : report.isError ? (
        <ErrorState compact error={report.error} title="โหลดรายงานการส่งออกไม่สำเร็จ" onRetry={() => void report.refetch()} />
      ) : (
        <ExportReportView report={report.data} />
      );
      footer = (
        <Button variant="primary" onClick={() => onOpenChange(false)} data-testid="export-done">
          เสร็จ
        </Button>
      );
    }
  } else if (preview.isPending && !plan) {
    body = <LoadingBlock label="กำลังตรวจแผนการส่งออก…" className="py-10" />;
    footer = <Button onClick={() => onOpenChange(false)}>ยกเลิก</Button>;
  } else if (plan) {
    // แผนที่แสดงยังไม่ตรงกับขนาดที่เลือกล่าสุด (กำลังตรวจใหม่ หรือค่าที่กรอกยังไม่ถูกต้อง): ยังไม่ให้เริ่ม
    const outdated = preview.isPending || planKey !== optionsKey;
    // ทุกรูปของแผนรอโมเดล AI อยู่: เริ่มไปก็ไม่ได้สักไฟล์
    const waiting = plan.needsModels !== null && plan.needsModels.photoCount >= plan.photoCount - plan.unavailableInputs;
    const sizeNotes =
      plan.plannedOutputCount === 0 || (plan.resize.mode === 'original' && !plan.watermark && plan.resize.quality === undefined)
        ? []
        : [
            plan.watermark && 'ใส่ลายน้ำทุกสำเนา',
            plan.resizedCount > 0 && `ย่อ ${formatCount(plan.resizedCount)} รูป`,
            plan.copiedCount > 0 && `${plan.copiedCount === plan.plannedOutputCount ? 'ทุก' : `${formatCount(plan.copiedCount)} `}รูปคัดลอกไฟล์เดิม เพราะไม่ต้องย่อ`,
          ].filter((note) => typeof note === 'string');
    body = (
      <div className="space-y-4" data-testid="export-plan" aria-busy={preview.isPending || undefined}>
        <div className="space-y-2.5 rounded-xl border border-line px-4 py-3">
          <div className="flex items-start gap-3">
            <div className="min-w-0 flex-1">
              <p className="text-[13px] font-semibold text-muted">โฟลเดอร์ปลายทาง</p>
              <p className="text-sm break-words text-ink select-text" data-selectable data-testid="export-destination">
                {plan.destination}
                {plan.jobFolders.length === 1 && <span className="font-semibold text-action">{`${plan.destination.includes('\\') ? '\\' : '/'}${plan.jobFolders[0]}`}</span>}
              </p>
              {plan.jobFolders.length > 0 && (
                <p className="text-[13px] text-muted" data-testid="export-folder-note">
                  {plan.jobFolders.length > 1
                    ? `${formatCount(plan.jobFolders.length)} โฟลเดอร์ โฟลเดอร์ละงาน`
                    : plan.existingFolders > 0
                      ? 'มีโฟลเดอร์นี้อยู่แล้ว จะเพิ่มไฟล์ลงไป ไม่ทับของเดิม'
                      : 'สร้างโฟลเดอร์ใหม่'}
                </p>
              )}
            </div>
            <Button size="sm" onClick={() => void pickDestination()} disabled={!drafted} data-testid="export-change-destination">
              เปลี่ยน
            </Button>
          </div>
          {!people && <FolderPicker value={folderChoice} onChange={setFolderChoice} sourceFolders={plan.sourceFolders} error={folderError} />}
        </div>
        <NamingPicker value={namingChoice} onChange={setNamingChoice} error={namingError}>
          {plan.sampleNames.length > 0 && (
            <ul className={`space-y-0.5 text-[13px] transition-opacity ${outdated ? 'opacity-50' : ''}`} aria-label="ตัวอย่างชื่อไฟล์" data-testid="export-samples">
              {plan.sampleNames.slice(0, 3).map((sample, index) => (
                <li key={`${sample.output}-${index}`} className="flex gap-2 text-muted">
                  <span className="max-w-[40%] shrink-0 truncate">{sample.source}</span>
                  <span aria-hidden>→</span>
                  <span className="min-w-0 truncate font-medium text-ink" title={sample.output}>
                    {plan.folders.length > 0 ? sample.output : sample.output.split('/').pop()}
                  </span>
                </li>
              ))}
            </ul>
          )}
          {plan.numberFrom !== null && !outdated && (
            <p className="text-[13px] text-muted" data-testid="export-number-from">
              เลขก่อนหน้ามีไฟล์อยู่แล้ว จึงเริ่มที่ {plan.numberFrom}
            </p>
          )}
        </NamingPicker>
        <ResizePicker value={choice} onChange={setChoice} error={resizeError} className="rounded-xl border border-line px-4 py-3" {...pickerOptions} />
        <WatermarkRow choice={watermarkChoice} onChange={setWatermarkChoice} error={watermarkError} previewPhotoId={previewPhotoId} />
        {plan.folders.length > 0 && <PlanFolders plan={plan} inEvent={Boolean(people?.eventId)} />}
        {sizeNotes.length > 0 && !outdated && (
          <InlineNotice tone="info" icon={<Info aria-hidden />}>
            {sizeNotes.join(' · ')}
          </InlineNotice>
        )}
        {preview.isError && (
          <InlineNotice tone="danger" icon={<CircleAlert aria-hidden />}>
            {errorMessage(preview.error)}
          </InlineNotice>
        )}
        {plan.needsModels && (
          <ExportModels
            needs={plan.needsModels}
            all={waiting}
            onReady={() => options && preview.mutate({ destination: plan.destination, ...options })}
          />
        )}
        {plan.unavailableInputs > 0 && (
          <InlineNotice tone="warn" icon={<TriangleAlert aria-hidden />}>
            มี {formatCount(plan.unavailableInputs)} {plan.folders.length > 0 ? 'สำเนา' : 'รูป'}ที่ไฟล์ต้นฉบับไม่พร้อม จะไม่ถูกส่งออกในรอบนี้ (ไม่ใช้ภาพย่อแทน) เชื่อมต่อไดรฟ์ต้นทางแล้วส่งออกอีกครั้งได้
          </InlineNotice>
        )}
        {plan.renamedCount > 0 && (
          <InlineNotice tone="info" icon={<Info aria-hidden />}>
            มี {formatCount(plan.renamedCount)} ไฟล์ที่ชื่อชนกับไฟล์อื่น จะเติมเลขท้ายชื่อให้ ไม่เขียนทับไฟล์ที่มีอยู่
          </InlineNotice>
        )}
        {!plan.canStart && (
          <InlineNotice tone="danger" icon={<CircleAlert aria-hidden />}>
            {plan.blockedReason ?? 'ยังเริ่มส่งออกไม่ได้ กรุณาเลือกปลายทางอื่น'}
          </InlineNotice>
        )}
        {start.isError && (
          <InlineNotice
            tone={stale ? 'warn' : 'danger'}
            icon={<TriangleAlert aria-hidden />}
            action={
              stale ? (
                <Button size="sm" disabled={!options} onClick={() => options && preview.mutate({ destination: plan.destination, ...options })}>
                  ตรวจแผนใหม่
                </Button>
              ) : undefined
            }
          >
            {stale ? 'ข้อมูลเปลี่ยนหลังจากตรวจแผนนี้ กรุณาตรวจแผนใหม่ก่อนเริ่ม' : errorMessage(start.error)}
          </InlineNotice>
        )}
        <p className="flex items-center gap-1.5 text-[13px] text-muted">
          <Info className="size-4 shrink-0" aria-hidden />
          รูปต้นฉบับไม่ถูกย้าย เปลี่ยนชื่อ หรือแก้ไข
        </p>
      </div>
    );
    footer = (
      <>
        <p className={`mr-auto text-[13px] text-muted transition-opacity ${outdated ? 'opacity-50' : ''}`} data-testid="export-plan-stats">
          {plan.folders.length > 0 && `${formatCount(plan.folders.length)} โฟลเดอร์ · ${formatCount(plan.photoCount)} รูป · `}
          {plan.plannedOutputCount > 0 && (
            <>
              รวม{plan.resize.mode === 'max_bytes' ? 'ไม่เกิน' : 'ราว'} <span className="text-[15px] font-bold text-ink">{formatBytes(plan.estimatedBytes)}</span>
              {plan.copiedCount < plan.plannedOutputCount && ` จาก ${formatBytes(plan.sourceBytes)}`}
            </>
          )}
        </p>
        <Button onClick={() => onOpenChange(false)}>ยกเลิก</Button>
        <Button
          variant="primary"
          data-testid="export-confirm"
          disabled={!plan.canStart || plan.plannedOutputCount === 0 || outdated || waiting}
          busy={start.isPending}
          onClick={() => start.mutate(plan.planId)}
        >
          ส่งออก {formatCount(plan.plannedOutputCount)} สำเนา
        </Button>
      </>
    );
  } else {
    body = (
      <div className="space-y-4 py-1">
        <p className="text-sm text-muted" data-testid="export-intro">
          {people
            ? `แอปจะสร้างโฟลเดอร์ละคน ตั้งชื่อตามชื่อบุคคล แล้วใส่ทุกรูปของคนนั้น${people.eventId ? 'ในกิจกรรมนี้ (อยู่ในโฟลเดอร์ชื่อกิจกรรม)' : ''} — ${formatCount(people.personIds.length)} คน รวม ${formatCount(count)} สำเนา${people.personIds.length > 1 ? ' (รูปที่มีหลายคนที่เลือกมีสำเนาในโฟลเดอร์ของทุกคน)' : ''} เลือกขนาดและโฟลเดอร์ปลายทาง แล้วตรวจแผนก่อนเริ่ม`
            : `เลือกขนาดและโฟลเดอร์ที่จะวางสำเนาของ ${formatCount(count)} รูปที่เลือก แอปจะแสดงแผนให้ตรวจก่อนเริ่ม`}
        </p>
        <ResizePicker value={choice} onChange={setChoice} error={resizeError} className="rounded-xl border border-line px-4 py-3" {...pickerOptions} />
        <WatermarkRow choice={watermarkChoice} onChange={setWatermarkChoice} error={watermarkError} previewPhotoId={previewPhotoId} />
        {preview.isError && (
          <InlineNotice tone="danger" icon={<CircleAlert aria-hidden />}>
            {errorMessage(preview.error)}
          </InlineNotice>
        )}
        <Button
          variant="primary"
          size="lg"
          icon={<FolderOpen className="size-5" aria-hidden />}
          disabled={!drafted}
          onClick={() => void pickDestination()}
          data-testid="export-pick-destination"
        >
          เลือกโฟลเดอร์ปลายทาง
        </Button>
        <p className="flex items-center gap-1.5 text-[13px] text-muted">
          <Info className="size-4 shrink-0" aria-hidden /> ปลายทางต้องอยู่นอกโฟลเดอร์กิจกรรมที่เพิ่มไว้ เพื่อไม่ให้สำเนาถูกเพิ่มกลับเข้าคลังซ้ำ
        </p>
      </div>
    );
    footer = <Button onClick={() => onOpenChange(false)}>ยกเลิก</Button>;
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange} title={people ? 'ส่งออกสำเนาแยกตามบุคคล' : 'ส่งออกสำเนารูปภาพ'} size="lg" footer={footer} dismissible={!start.isPending}>
      {body}
    </Dialog>
  );
}

/** โฟลเดอร์ที่จะสร้างเมื่อส่งออกแยกตามบุคคล: บอกชื่อโฟลเดอร์และจำนวนรูปของแต่ละคนก่อนเริ่ม */
function PlanFolders({ plan, inEvent }: { plan: ExportPlan; inEvent: boolean }) {
  const shared = plan.inputCount - plan.photoCount;
  return (
    <div data-testid="export-plan-folders">
      <p className="mb-1 text-[13px] font-semibold text-muted">โฟลเดอร์ที่จะสร้างในปลายทาง</p>
      <ul className="scroll-thin max-h-[148px] divide-y divide-line overflow-y-auto rounded-xl border border-line text-[13.5px]">
        {plan.folders.map((folder) => (
          <li key={folder.personId} className="flex items-baseline gap-3 px-3 py-1.5" data-testid="export-plan-folder">
            <span className="min-w-0 flex-1 truncate font-medium text-ink" title={folder.path}>
              {folder.path}
            </span>
            <span className="shrink-0 text-muted">
              {folder.plannedCount < folder.inputCount
                ? `ส่งออกได้ ${formatCount(folder.plannedCount)} จาก ${formatCount(folder.inputCount)} รูป`
                : `${formatCount(folder.inputCount)} รูป`}
            </span>
          </li>
        ))}
      </ul>
      {(shared > 0 || plan.emptyPeople > 0) && (
        <p className="mt-1.5 text-[13px] text-muted">
          {[
            shared > 0 ? `รูปที่มีหลายคนที่เลือกจะมีสำเนาในโฟลเดอร์ของทุกคน (เพิ่ม ${formatCount(shared)} สำเนา)` : null,
            plan.emptyPeople > 0 ? `${formatCount(plan.emptyPeople)} คนที่เลือกไม่มีรูป${inEvent ? 'ในกิจกรรมนี้' : ''} จึงไม่สร้างโฟลเดอร์ให้` : null,
          ]
            .filter(Boolean)
            .join(' · ')}
        </p>
      )}
    </div>
  );
}

function PlanStat({ label, value, note }: { label: string; value: string; note?: string }) {
  return (
    <div>
      <dt className="text-[13px] text-muted">{label}</dt>
      <dd className="text-lg font-bold text-ink">
        {value}
        {note && <span className="ml-1.5 text-[13px] font-normal text-muted">{note}</span>}
      </dd>
    </div>
  );
}

const ITEM_STATUS: Record<ExportReport['items'][number]['status'], string> = {
  copied: 'คัดลอกแล้ว',
  failed: 'คัดลอกไม่สำเร็จ',
  cancelled: 'ถูกยกเลิก',
  unavailable: 'ต้นฉบับไม่พร้อม',
  planned: 'ยังไม่ได้ทำ',
};

/** รายงานผลส่งออก: ทุกรูปที่เลือกมีผลของตัวเอง ไม่ใช้คำว่า "สำเร็จ" เมื่อมีรายการไม่สำเร็จ */
export function ExportReportView({ report }: { report: ExportReport }) {
  const notDone = report.failed + report.unavailable + report.cancelled;
  const problems = report.items.filter((item) => item.status !== 'copied');
  const resized = report.resize.mode !== 'original' || report.resize.quality !== undefined || report.watermark !== null || report.outputBytes !== report.sourceBytes;
  const saved = report.sourceBytes > 0 ? Math.round((1 - report.outputBytes / report.sourceBytes) * 100) : 0;
  return (
    <div className="space-y-4" data-testid="export-report">
      {notDone === 0 ? (
        <InlineNotice tone="ok" icon={<CircleCheck aria-hidden />}>
          <span className="font-semibold">
            {resized ? 'ส่งออกครบ' : 'คัดลอกครบ'} {formatCount(report.copied)} ไฟล์
          </span>{' '}
          {report.folderCount > 0 ? `ลง ${formatCount(report.folderCount)} โฟลเดอร์` : `จาก ${formatCount(report.inputCount)} รูปที่เลือก`}
        </InlineNotice>
      ) : (
        <InlineNotice tone="warn" icon={<TriangleAlert aria-hidden />}>
          <span className="font-semibold">
            ทำสำเร็จ {formatCount(report.copied)} รายการ มี {formatCount(notDone)} รายการที่ต้องแก้ไข
          </span>
        </InlineNotice>
      )}
      <dl className="grid grid-cols-2 gap-x-6 gap-y-2 text-sm sm:grid-cols-4">
        <PlanStat label={resized ? 'ส่งออกแล้ว' : 'คัดลอกแล้ว'} value={formatCount(report.copied)} />
        <PlanStat label="ไม่สำเร็จ" value={formatCount(report.failed)} />
        <PlanStat label="ต้นฉบับไม่พร้อม" value={formatCount(report.unavailable)} />
        <PlanStat label="ถูกยกเลิก" value={formatCount(report.cancelled)} />
      </dl>
      {resized && report.copied > 0 && (
        <p className="text-sm text-muted" data-testid="export-report-size">
          {report.watermark && 'ใส่ลายน้ำแล้ว · '}ขนาดรวม {formatBytes(report.sourceBytes)} →{' '}
          <span className="font-semibold text-ink">{formatBytes(report.outputBytes)}</span>
          {saved > 0 ? ` (เล็กลง ${saved}%)` : ''}
        </p>
      )}
      <div className="rounded-xl border border-line bg-canvas px-4 py-3">
        <p className="text-[13px] font-semibold text-muted">โฟลเดอร์ปลายทาง</p>
        <p className="break-all text-sm text-ink select-text" data-selectable>
          {report.outputFolder}
        </p>
        <Button
          size="sm"
          className="mt-2"
          icon={<FolderOpen className="size-4" aria-hidden />}
          onClick={() => {
            call('reveal_export_destination', { jobId: report.jobId }).catch((e) => toast.error(errorMessage(e)));
          }}
          data-testid="export-reveal"
        >
          เปิดโฟลเดอร์ปลายทาง
        </Button>
      </div>
      {problems.length > 0 && (
        <div>
          <p className="mb-1.5 text-sm font-semibold text-ink">รายการที่ไม่ได้คัดลอก ({formatCount(problems.length)})</p>
          <ul className="scroll-thin max-h-56 divide-y divide-line overflow-y-auto rounded-xl border border-line">
            {/* รูปเดียวกันอยู่ได้หลายโฟลเดอร์ (ส่งออกแยกตามบุคคล) จึงใช้ลำดับเป็น key ไม่ใช่ id ของรูป */}
            {problems.map((item, index) => (
              <li key={index} className="flex items-baseline gap-3 px-3 py-2 text-[13.5px]">
                <span className="min-w-0 flex-1 truncate font-medium text-ink">{item.folder ? `${item.folder}/${item.filename}` : item.filename}</span>
                <span className="shrink-0 text-muted">{item.error ?? ITEM_STATUS[item.status]}</span>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}
