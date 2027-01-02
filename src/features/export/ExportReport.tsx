import { useNavigate } from 'react-router';
import { CalendarDays, CircleCheck, FolderOpen, TriangleAlert } from 'lucide-react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/Button';
import { InlineNotice } from '@/components/ui/Feedback';
import { errorMessage, formatBytes, formatCount } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { ExportReport } from '@/lib/ipc/types';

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

/**
 * รายงานผลส่งออก: ทุกรูปที่เลือกมีผลของตัวเอง ไม่ใช้คำว่า "สำเร็จ" เมื่อมีรายการไม่สำเร็จ
 * `onLeave` = ปิดหน้าต่างที่แสดงรายงานอยู่ ก่อนไปหน้ากิจกรรม
 */
export function ExportReportView({ report, onLeave }: { report: ExportReport; onLeave: () => void }) {
  const navigate = useNavigate();
  const notDone = report.failed + report.unavailable + report.cancelled;
  const problems = report.items.filter((item) => item.status !== 'copied');
  const resized = report.resize.mode !== 'original' || report.resize.quality !== undefined || report.resize.maxBytes !== undefined || report.watermark !== null || report.outputBytes !== report.sourceBytes;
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
        {report.event && (
          <p className="mb-2 text-sm text-ink" data-testid="export-report-event">
            อยู่ในกิจกรรม <span className="font-semibold">“{report.event.title}”</span>
          </p>
        )}
        <p className="text-[13px] font-semibold text-muted">โฟลเดอร์ปลายทาง</p>
        <p className="break-all text-sm text-ink select-text" data-selectable>
          {report.outputFolder}
        </p>
        <div className="mt-2 flex flex-wrap gap-2">
          {report.event && (
            <Button
              size="sm"
              icon={<CalendarDays className="size-4" aria-hidden />}
              onClick={() => {
                onLeave();
                void navigate(`/events/${report.event?.id}`);
              }}
              data-testid="export-open-event"
            >
              เปิดกิจกรรม
            </Button>
          )}
          <Button
            size="sm"
            icon={<FolderOpen className="size-4" aria-hidden />}
            onClick={() => {
              call('reveal_export_destination', { jobId: report.jobId }).catch((e) => toast.error(errorMessage(e)));
            }}
            data-testid="export-reveal"
          >
            เปิดโฟลเดอร์ปลายทาง
          </Button>
        </div>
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
