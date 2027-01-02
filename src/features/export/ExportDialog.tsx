import { useEffect, useRef, useState } from 'react';
import { useMutation } from '@tanstack/react-query';
import { CircleAlert, FolderOpen, Info } from 'lucide-react';
import { useFolderChooser } from '@/app/FolderChooser';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { InlineNotice, LoadingBlock } from '@/components/ui/Feedback';
import { errorMessage, formatCount } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { ExportFolder, ExportNaming, ExportPlan, ExportSizing, Id, SelectionSpec, WatermarkSpec } from '@/lib/ipc/types';
import { useSettings } from '@/stores/settings';
import { FolderPicker, NamingPicker } from './OutputPickers';
import { PlanNotices, PlanSamples, PlanTotal, isWaiting } from './PlanParts';
import { ResizePicker, type ResizeHints } from './ResizePicker';
import { toFolder, toNaming } from './outputChoice';
import { EXPORT_OPTIONS, toResize } from './resizeChoice';
import { useExportRun } from './useExportRun';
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
  const choose = useFolderChooser();
  const [plan, setPlan] = useState<ExportPlan | null>(null);
  /** ตัวเลือกที่แผนนี้คิดไว้ — ไม่ตรงกับที่เลือกอยู่ = ต้องตรวจแผนใหม่ */
  const [planKey, setPlanKey] = useState<string | null>(null);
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
    // ปิดแล้วเริ่มใหม่รอบหน้า
    setPlan(null);
    setPlanKey(null);
    triedStored.current = false;
  }, [open]);

  const run = useExportRun({ open, plan, onClose: () => onOpenChange(false), onFinished });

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
    if (!planDestination || !options || optionsKey === planKey || run.started) return;
    const timer = window.setTimeout(() => previewMutate({ destination: planDestination, ...options }), 300);
    return () => window.clearTimeout(timer);
    // ใช้ optionsKey แทน object ที่สร้างใหม่ทุก render จะได้ไม่ตรวจแผนซ้ำโดยค่าไม่เปลี่ยน
  }, [optionsKey, planDestination, planKey, run.started, previewMutate]);

  // เปิดครั้งถัดไป: ใช้ปลายทางเดิมเลย ไม่ต้องเลือกใหม่ทุกครั้ง (เปิดไม่ได้แล้ว = กลับไปให้เลือก พร้อมบอกเหตุ)
  useEffect(() => {
    if (!open || plan || run.started || triedStored.current || !destination || !drafted) return;
    triedStored.current = true;
    previewMutate({ destination, ...drafted });
  }, [open, plan, run.started, destination, Boolean(drafted), previewMutate]);

  const pickDestination = async () => {
    const picked = await choose({
      title: 'เลือกโฟลเดอร์ปลายทาง',
      hint: 'สำเนาจะถูกคัดลอกไปไว้ที่นี่ เลือกโฟลเดอร์ที่อยู่นอกโฟลเดอร์กิจกรรมในคลัง',
    });
    if (!picked || !drafted) return;
    run.start.reset();
    preview.mutate({ destination: picked, ...drafted });
  };
  let body: React.ReactNode;
  let footer: React.ReactNode;

  if (run.view) {
    ({ body, footer } = run.view);
  } else if (preview.isPending && !plan) {
    body = <LoadingBlock label="กำลังตรวจแผนการส่งออก…" className="py-10" />;
    footer = <Button onClick={() => onOpenChange(false)}>ยกเลิก</Button>;
  } else if (plan) {
    // แผนที่แสดงยังไม่ตรงกับขนาดที่เลือกล่าสุด (กำลังตรวจใหม่ หรือค่าที่กรอกยังไม่ถูกต้อง): ยังไม่ให้เริ่ม
    const outdated = preview.isPending || planKey !== optionsKey;
    const recheck = options && (() => preview.mutate({ destination: plan.destination, ...options }));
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
          <PlanSamples plan={plan} outdated={outdated} />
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
        <PlanNotices plan={plan} onRecheck={() => recheck?.()} />
        {!plan.canStart && (
          <InlineNotice tone="danger" icon={<CircleAlert aria-hidden />}>
            {plan.blockedReason ?? 'ยังเริ่มส่งออกไม่ได้ กรุณาเลือกปลายทางอื่น'}
          </InlineNotice>
        )}
        {run.startError(recheck)}
        <p className="flex items-center gap-1.5 text-[13px] text-muted">
          <Info className="size-4 shrink-0" aria-hidden />
          รูปต้นฉบับไม่ถูกย้าย เปลี่ยนชื่อ หรือแก้ไข
        </p>
      </div>
    );
    footer = (
      <>
        <PlanTotal plan={plan} outdated={outdated} />
        <Button onClick={() => onOpenChange(false)}>ยกเลิก</Button>
        <Button
          variant="primary"
          data-testid="export-confirm"
          disabled={!plan.canStart || plan.plannedOutputCount === 0 || outdated || isWaiting(plan)}
          busy={run.start.isPending}
          onClick={() => run.start.mutate(plan.planId)}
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
    <Dialog open={open} onOpenChange={onOpenChange} title={people ? 'ส่งออกสำเนาแยกตามบุคคล' : 'ส่งออกสำเนารูปภาพ'} size="lg" footer={footer} dismissible={!run.start.isPending}>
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
