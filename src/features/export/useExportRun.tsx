import { useEffect, useRef, useState, type ReactNode } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { TriangleAlert } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { ErrorState, InlineNotice, LoadingBlock, ProgressBar } from '@/components/ui/Feedback';
import { jobStateLabel } from '@/features/jobs/jobText';
import { errorMessage, formatCount, isErrorCode, newRequestId } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { ExportPlan, Id, JobSnapshot } from '@/lib/ipc/types';
import { qk } from '@/lib/queries';
import { ExportReportView } from './ExportReport';

const FINISHED: JobSnapshot['state'][] = ['completed', 'completed_with_errors', 'cancelled', 'failed'];

/** ตั้งแต่กดเริ่มจนเห็นรายงาน: ใช้ร่วมกันทั้งส่งออกสำเนาและส่งออกเป็นกิจกรรม · `view` = null เมื่อยังไม่เริ่ม */
export function useExportRun({
  open,
  plan,
  onClose,
  onStarted,
  onFinished,
}: {
  open: boolean;
  plan: ExportPlan | null;
  onClose: () => void;
  onStarted?: () => void;
  onFinished?: () => void;
}) {
  const qc = useQueryClient();
  const [jobId, setJobId] = useState<Id | null>(null);
  const requestId = useRef(newRequestId());
  useEffect(() => {
    if (open) return;
    // ปิดแล้วเริ่มใหม่รอบหน้า (งานที่เริ่มไปแล้วทำต่อเบื้องหลัง)
    setJobId(null);
    requestId.current = newRequestId();
  }, [open]);

  const start = useMutation({
    mutationFn: (planId: Id) => call('start_export', { planId, requestId: requestId.current }),
    onSuccess: (job) => {
      setJobId(job.id);
      void qc.invalidateQueries({ queryKey: ['jobs'] });
      onStarted?.();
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

  // สร้างไฟล์ใหม่ (แต่ง ย่อ หรือใส่ลายน้ำ) แทนการคัดลอกไฟล์เดิม
  const converting = plan ? plan.copiedCount < plan.plannedOutputCount : true;
  const close = <Button onClick={onClose}>ปิด</Button>;
  let view: { body: ReactNode; footer: ReactNode } | null = null;
  if (jobId && !job.data) {
    view = {
      body: job.isError ? <ErrorState compact error={job.error} onRetry={() => void job.refetch()} /> : <LoadingBlock label="กำลังเริ่มส่งออก…" className="py-10" />,
      footer: close,
    };
  } else if (jobId && job.data && !finished) {
    const snapshot = job.data;
    const processed = snapshot.counts.done + snapshot.counts.failed + snapshot.counts.skipped;
    view = {
      body: (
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
      ),
      footer: (
        <>
          <Button variant="danger" busy={cancel.isPending} disabled={snapshot.state === 'cancel_requested'} onClick={() => cancel.mutate()}>
            ยกเลิกส่วนที่เหลือ
          </Button>
          <Button onClick={onClose}>ซ่อนหน้าต่าง</Button>
        </>
      ),
    };
  } else if (jobId) {
    view = {
      body: report.isPending ? (
        <LoadingBlock label="กำลังสรุปผลการส่งออก…" className="py-10" />
      ) : report.isError ? (
        <ErrorState compact error={report.error} title="โหลดรายงานการส่งออกไม่สำเร็จ" onRetry={() => void report.refetch()} />
      ) : (
        <ExportReportView report={report.data} onLeave={onClose} />
      ),
      footer: (
        <Button variant="primary" onClick={onClose} data-testid="export-done">
          เสร็จ
        </Button>
      ),
    };
  }

  /** เริ่มไม่ได้: แผนเก่าไปแล้ว (ให้ตรวจใหม่) หรือเหตุอื่น */
  const startError = (onRecheck: (() => void) | null) => {
    if (!start.isError) return null;
    const stale = isErrorCode(start.error, 'PREVIEW_STALE');
    return (
      <InlineNotice
        tone={stale ? 'warn' : 'danger'}
        icon={<TriangleAlert aria-hidden />}
        action={
          stale ? (
            <Button size="sm" disabled={!onRecheck} onClick={() => onRecheck?.()}>
              ตรวจแผนใหม่
            </Button>
          ) : undefined
        }
      >
        {stale ? 'ข้อมูลเปลี่ยนหลังจากตรวจแผนนี้ กรุณาตรวจแผนใหม่ก่อนเริ่ม' : errorMessage(start.error)}
      </InlineNotice>
    );
  };

  return { start, started: jobId !== null, view, startError };
}
