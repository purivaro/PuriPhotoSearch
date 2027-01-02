import { useEffect, useRef } from 'react';
import { Download, TriangleAlert } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { InlineNotice, Spinner } from '@/components/ui/Feedback';
import { missingFor, useInstallSubject, useSubjectStatus } from '@/features/photos/useSubjectMap';
import { formatCount } from '@/lib/format';
import type { ExportPlan } from '@/lib/ipc/types';

/**
 * บางรูปในแผนแต่งด้วย AI (Mask ตัวคน ตัวผอม ลบคน ฯลฯ) แต่เครื่องนี้ยังไม่มีโมเดล: ให้ดาวน์โหลดตรงนี้ก่อนเริ่ม
 * แทนที่จะปล่อยให้ทุกไฟล์ล้มเหลวทีละรูป · เสร็จแล้วตรวจแผนใหม่ให้เอง (`onReady`)
 */
export function ExportModels({ needs, all, onReady }: { needs: NonNullable<ExportPlan['needsModels']>; /** ทุกรูปของแผนต้องรอ */ all: boolean; onReady: () => void }) {
  const status = useSubjectStatus().data;
  const install = useInstallSubject();
  const missing = missingFor(status, { subject: needs.subject, body: needs.fill, parts: needs.parts, sky: needs.sky, eyes: needs.eyes });
  const ready = status !== undefined && missing.length === 0;
  const done = useRef(onReady);
  done.current = onReady;
  useEffect(() => {
    if (ready) done.current();
  }, [ready]);

  if (!status || ready) return null;
  const size = missing.reduce((sum, m) => sum + m.downloadSizeMb, 0);
  const unsupported = missing.find((m) => m.state === 'unsupported' || m.state === 'failed');
  const photos = `${formatCount(needs.photoCount)} รูป`;
  if (!unsupported && (install.isPending || missing.some((m) => m.state === 'installing'))) {
    return (
      <InlineNotice tone="info" icon={<Spinner className="size-4" />}>
        <span data-testid="export-models-installing">กำลังดาวน์โหลดตัวช่วย AI ({formatCount(size)} MB) — เสร็จแล้วกดส่งออกได้เลย</span>
      </InlineNotice>
    );
  }
  return (
    <InlineNotice
      tone="warn"
      icon={<TriangleAlert aria-hidden />}
      action={
        unsupported ? undefined : (
          <Button
            size="sm"
            variant="primary"
            icon={<Download className="size-4" aria-hidden />}
            onClick={() => {
              // ตัวละงาน: ตัวเติมฉากหลัง ตัวแยกส่วน และตัวแยกท้องฟ้าพาตัวแยกตัวคนมาด้วย
              if (needs.fill) install.mutate({ fill: true });
              if (needs.parts) install.mutate({ parts: true });
              if (needs.sky) install.mutate({ sky: true });
              if (needs.eyes) install.mutate({ eyes: true });
              if (needs.subject && !needs.fill && !needs.parts && !needs.sky) install.mutate({});
            }}
            data-testid="export-models-install"
          >
            ดาวน์โหลด ({formatCount(size)} MB)
          </Button>
        )
      }
    >
      <span data-testid="export-models">
        {photos}{needs.subject ? 'แต่งเฉพาะตัวคนหรือบางส่วนด้วย AI ไว้' : 'แต่งหน้าไว้'}{' '}
        {unsupported ? `แต่ใช้บนเครื่องนี้ไม่ได้: ${unsupported.reason}` : 'ต้องดาวน์โหลดตัวช่วย AI ก่อนจึงส่งออกได้ (ครั้งเดียว ทำงานในเครื่อง ไม่ส่งรูปออกไปไหน)'}
        {!all && ' — ถ้าเริ่มตอนนี้ รูปเหล่านี้จะยังไม่ถูกส่งออก'}
      </span>
    </InlineNotice>
  );
}
