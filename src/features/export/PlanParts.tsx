import { Info, TriangleAlert } from 'lucide-react';
import { InlineNotice } from '@/components/ui/Feedback';
import { formatBytes, formatCount } from '@/lib/format';
import type { ExportPlan } from '@/lib/ipc/types';
import { ExportModels } from './ExportModels';

/** ตัวอย่างชื่อไฟล์จากแผน · `outdated` = กำลังตรวจแผนใหม่ */
export function PlanSamples({ plan, outdated }: { plan: ExportPlan; outdated: boolean }) {
  return (
    <>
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
    </>
  );
}

/** ทุกรูปของแผนรอโมเดล AI อยู่: เริ่มไปก็ไม่ได้สักไฟล์ */
export function isWaiting(plan: ExportPlan): boolean {
  return plan.needsModels !== null && plan.needsModels.photoCount >= plan.photoCount - plan.unavailableInputs;
}

/** สิ่งที่ควรรู้ก่อนเริ่ม: โมเดลที่ยังไม่มี รูปที่ไม่พร้อม ชื่อที่ชน */
export function PlanNotices({ plan, onRecheck }: { plan: ExportPlan; onRecheck: () => void }) {
  return (
    <>
      {plan.needsModels && <ExportModels needs={plan.needsModels} all={isWaiting(plan)} onReady={onRecheck} />}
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
    </>
  );
}

/** ยอดรวมของแผนที่มุมซ้ายล่างของหน้าต่าง */
export function PlanTotal({ plan, outdated }: { plan: ExportPlan; outdated: boolean }) {
  return (
    <p className={`mr-auto text-[13px] text-muted transition-opacity ${outdated ? 'opacity-50' : ''}`} data-testid="export-plan-stats">
      {plan.folders.length > 0 && `${formatCount(plan.folders.length)} โฟลเดอร์ · ${formatCount(plan.photoCount)} รูป · `}
      {plan.plannedOutputCount > 0 && (
        <>
          รวม{plan.resize.mode === 'max_bytes' ? 'ไม่เกิน' : 'ราว'} <span className="text-[15px] font-bold text-ink">{formatBytes(plan.estimatedBytes)}</span>
          {plan.copiedCount < plan.plannedOutputCount && ` จาก ${formatBytes(plan.sourceBytes)}`}
        </>
      )}
    </p>
  );
}
