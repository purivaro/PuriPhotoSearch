import { Link } from 'react-router';
import { CircleCheck, CircleMinus } from 'lucide-react';
import { LogoMark } from '@/app/Logo';
import { ErrorState, LoadingBlock } from '@/components/ui/Feedback';
import { UpdateSection } from '@/features/update/UpdateSection';
import { cn } from '@/lib/cn';
import { useCapabilities } from '@/lib/queries';
import { HELP_CARD } from './helpStyles';

/** S22 เกี่ยวกับแอป: รุ่น ความสามารถที่ build นี้มีจริง การอัปเดต และสัญญาอนุญาตที่ทราบ */
/** `std::env::consts::OS` as people write it. */
const PLATFORM_NAME: Record<string, string> = { macos: 'macOS', windows: 'Windows', linux: 'Linux' };

export function AboutView() {
  const capabilities = useCapabilities();
  if (capabilities.isPending) return <LoadingBlock label="กำลังโหลดข้อมูลของแอป…" />;
  if (capabilities.isError) return <ErrorState error={capabilities.error} title="โหลดข้อมูลของแอปไม่สำเร็จ" onRetry={() => void capabilities.refetch()} />;
  const caps = capabilities.data;
  const features: { ok: boolean; label: string; detail: string }[] = [
    {
      ok: caps.faceAnalysis.available,
      label: 'วิเคราะห์ใบหน้าในเครื่อง',
      detail: caps.faceAnalysis.available ? 'พร้อมใช้' : caps.faceAnalysis.state === 'unsupported' ? 'เครื่องนี้ยังใช้ไม่ได้' : 'ยังไม่ได้ดาวน์โหลดตัววิเคราะห์',
    },
    { ok: caps.folderWatch.available, label: 'ติดตามรูปใหม่ในโฟลเดอร์อัตโนมัติ', detail: caps.folderWatch.available ? 'พร้อมใช้' : caps.folderWatch.reason },
    { ok: caps.rawFormats.length > 0, label: 'ไฟล์ RAW จากกล้อง', detail: caps.rawFormats.map((f) => `.${f}`).join('  ') || 'ไม่มี' },
    { ok: true, label: 'ข้อมูลอยู่ในเครื่อง', detail: 'รูปและชื่อบุคคลอยู่ในเครื่อง · ส่งออกไปเฉพาะสิ่งที่ผู้ช่วย AI ใช้ เมื่อคุยกับ AI' },
  ];
  return (
    <>
      <section className={HELP_CARD} data-testid="help-about">
        <div className="flex items-center gap-3">
          <LogoMark className="size-12" />
          <div>
            <h2 className="text-lg font-bold text-ink">Puri Photo Search</h2>
            <p className="text-sm text-muted">คลังภาพกิจกรรม ค้นรูปตามคน</p>
          </div>
        </div>
        <dl className="mt-4 divide-y divide-line">
          {[
            ['รุ่นแอป', caps.appVersion],
            ['รุ่นฐานข้อมูลของคลัง', String(caps.schemaVersion)],
            ['ระบบที่ใช้งาน', PLATFORM_NAME[caps.platform] ?? caps.platform],
            ['ชนิดไฟล์รูปที่เปิดได้', caps.imageFormats.map((f) => `.${f}`).join('  ') || 'ไม่มี'],
          ].map(([label, value]) => (
            <div key={label} className="grid grid-cols-[190px_1fr] gap-3 py-2.5 text-sm">
              <dt className="font-semibold text-ink">{label}</dt>
              <dd className="min-w-0 break-all text-ink select-text" data-selectable>
                {value}
              </dd>
            </div>
          ))}
        </dl>
      </section>

      <section className={HELP_CARD}>
        <h2 className="text-lg font-bold text-ink">ความสามารถของรุ่นนี้</h2>
        <ul className="mt-3 divide-y divide-line">
          {features.map((item) => (
            <li key={item.label} className="flex items-start gap-3 py-2.5 text-sm">
              {item.ok ? (
                <CircleCheck className="mt-0.5 size-[18px] shrink-0 text-ok" aria-label="มี" />
              ) : (
                <CircleMinus className="mt-0.5 size-[18px] shrink-0 text-muted" aria-label="ยังไม่มี" />
              )}
              <div className="min-w-0">
                <p className="font-semibold text-ink">{item.label}</p>
                <p className={cn('text-[13.5px]', item.ok ? 'text-muted' : 'text-ink')}>{item.detail}</p>
              </div>
            </li>
          ))}
        </ul>
      </section>

      <UpdateSection appVersion={caps.appVersion} />

      <section className={HELP_CARD}>
        <h2 className="text-lg font-bold text-ink">สัญญาอนุญาต</h2>
        <ul className="mt-3 space-y-2 text-sm text-ink">
          <li>
            <b>ตัวอ่านไฟล์ RAW</b> (rawler) — สัญญาอนุญาต LGPL-2.1
          </li>
          {caps.faceAnalysis.licenseNote && (
            <li>
              <b>ตัววิเคราะห์ใบหน้า</b> ({caps.faceAnalysis.modelName}) — {caps.faceAnalysis.licenseNote}
            </li>
          )}
        </ul>
        <p className="mt-3 text-[13px] text-muted">
          รายการนี้ยังไม่ครบทุกไลบรารีที่แอปใช้ · ดูรายละเอียดตัววิเคราะห์ใบหน้าได้ที่{' '}
          <Link to="/settings?tab=ai" className="font-semibold text-action hover:underline">
            ตั้งค่า › AI และความเป็นส่วนตัว
          </Link>
        </p>
      </section>
    </>
  );
}
