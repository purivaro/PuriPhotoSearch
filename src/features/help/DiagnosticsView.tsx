import { useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { toast } from 'sonner';
import { CircleCheck, FileDown, RefreshCw, ShieldCheck } from 'lucide-react';
import { useFolderChooser } from '@/app/FolderChooser';
import { Button } from '@/components/ui/Button';
import { ErrorState, InlineNotice, LoadingBlock } from '@/components/ui/Feedback';
import { errorMessage, isErrorCode } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import { HELP_CARD } from './helpStyles';

/**
 * S22 ข้อมูลวินิจฉัย: แสดงรายงานทั้งฉบับให้ตรวจก่อน แล้วผู้ใช้เลือกบันทึกเป็นไฟล์ในเครื่องเอง (DECISIONS ข้อ 55)
 * สิ่งที่บันทึก = ข้อความที่เห็นในหน้านี้ทุกตัวอักษร · แอปไม่ส่งรายงานไปที่ใด
 */
export function DiagnosticsView() {
  const choose = useFolderChooser();
  const [savedPath, setSavedPath] = useState<string | null>(null);
  // สร้างใหม่ทุกครั้งที่เปิดหน้านี้ ไม่ใช้ของเก่าที่จำไว้ และไม่สร้างใหม่เองตอนสลับหน้าต่าง (รายงานที่ตรวจแล้วต้องเป็นฉบับที่บันทึก)
  const preview = useQuery({
    queryKey: ['diagnostics-preview'],
    queryFn: () => call('preview_diagnostics', {}),
    staleTime: Infinity,
    gcTime: 0,
    refetchOnWindowFocus: false,
  });
  const save = useMutation({
    mutationFn: async () => {
      const previewId = preview.data?.previewId;
      if (!previewId) return null;
      const folder = await choose({ title: 'เลือกโฟลเดอร์ที่จะบันทึกรายงาน', hint: 'บันทึกเป็นไฟล์ข้อความหนึ่งไฟล์ แอปไม่ส่งไปที่ใด' });
      if (!folder) return null;
      return call('export_diagnostics', { previewId, folder });
    },
    onSuccess: (saved) => {
      if (!saved) return;
      setSavedPath(saved.path);
      toast.success('บันทึกรายงานแล้ว');
    },
    onError: (error) => {
      // เปิดรายงานใหม่จากที่อื่นแล้ว: สร้างใหม่ให้ตรวจอีกรอบ ไม่บันทึกฉบับที่ผู้ใช้ไม่ได้เห็น
      if (isErrorCode(error, 'PREVIEW_STALE')) void preview.refetch();
      toast.error(errorMessage(error));
    },
  });

  const regenerate = () => {
    setSavedPath(null);
    void preview.refetch();
  };

  return (
    <>
      <section className={HELP_CARD} aria-labelledby="help-diag-title">
        <h2 id="help-diag-title" className="text-lg font-bold text-ink">
          ข้อมูลวินิจฉัย
        </h2>
        <p className="mt-1 text-sm text-ink">
          ใช้เมื่อขอความช่วยเหลือเรื่องแอป: รุ่น สถานะ จำนวน และรหัสข้อผิดพลาด ตรวจเนื้อหาด้านล่างก่อน แล้วบันทึกเป็นไฟล์ในโฟลเดอร์ที่เลือก —
          แอปไม่ส่งรายงานไปที่ใด ส่งไฟล์ให้ผู้ช่วยเหลือเองเมื่อต้องการ
        </p>
        {preview.data && (
          <div className="mt-3 rounded-control border border-ok/30 bg-ok-soft p-3.5" data-testid="diagnostics-excluded">
            <p className="flex items-center gap-2 text-sm font-semibold text-ink">
              <ShieldCheck className="size-[18px] shrink-0 text-ok" aria-hidden />
              ไม่มีในรายงานนี้
            </p>
            <ul className="mt-1.5 list-disc space-y-0.5 pl-9 text-[13.5px] text-ink">
              {preview.data.excluded.map((item) => (
                <li key={item}>{item}</li>
              ))}
            </ul>
          </div>
        )}
        <div className="mt-4 flex flex-wrap gap-2.5">
          <Button
            variant="primary"
            icon={<FileDown className="size-[18px]" aria-hidden />}
            disabled={!preview.data || preview.isFetching}
            busy={save.isPending}
            onClick={() => save.mutate()}
            data-testid="diagnostics-save"
          >
            บันทึกเป็นไฟล์…
          </Button>
          <Button icon={<RefreshCw className="size-[18px]" aria-hidden />} busy={preview.isFetching} onClick={regenerate} data-testid="diagnostics-refresh">
            สร้างรายงานใหม่
          </Button>
        </div>
        {savedPath && (
          <InlineNotice tone="ok" icon={<CircleCheck aria-hidden />} className="mt-3">
            <span data-testid="diagnostics-saved">
              บันทึกที่ <span className="font-semibold break-all select-text" data-selectable>{savedPath}</span>
            </span>
          </InlineNotice>
        )}
      </section>

      {preview.isPending ? (
        <LoadingBlock label="กำลังสร้างรายงาน…" />
      ) : preview.isError ? (
        <ErrorState error={preview.error} title="สร้างรายงานไม่สำเร็จ" onRetry={regenerate} />
      ) : (
        <>
          <p className="text-[13px] text-muted" data-testid="diagnostics-generated">
            สร้างเมื่อ {new Date(preview.data.generatedAt).toLocaleString('th-TH')} · ชื่อไฟล์ {preview.data.fileName}
          </p>
          {preview.data.sections.map((section) => (
            <section key={section.title} className={HELP_CARD} data-testid="diagnostics-section">
              <h3 className="font-bold text-ink">{section.title}</h3>
              <dl className="mt-2 divide-y divide-line">
                {section.rows.map((row, index) => (
                  <div key={`${row.label}-${index}`} className="grid gap-1 py-2 text-sm sm:grid-cols-[240px_1fr] sm:gap-3">
                    <dt className="font-semibold break-words text-ink">{row.label}</dt>
                    <dd className="min-w-0 break-words text-ink select-text" data-selectable>
                      {row.value}
                    </dd>
                  </div>
                ))}
              </dl>
            </section>
          ))}
          <details className={HELP_CARD}>
            <summary className="cursor-pointer font-semibold text-ink">ดูข้อความทั้งหมดตามที่จะบันทึก</summary>
            <pre className="mt-3 max-h-[420px] overflow-auto rounded-control bg-sunken p-3 font-mono text-[12.5px] leading-relaxed whitespace-pre-wrap text-ink select-text" data-selectable data-testid="diagnostics-text">
              {preview.data.text}
            </pre>
          </details>
        </>
      )}
    </>
  );
}
