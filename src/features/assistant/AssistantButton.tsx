import { Sparkles } from 'lucide-react';
import { Tooltip } from '@/components/ui/Overlay';
import { cn } from '@/lib/cn';
import { useUi } from '@/stores/ui';

/**
 * เปิดแผงผู้ช่วย AI จากมุมขวาบน — ท้ายแถบบนของทุกหน้า (`md`) หน้าหลัก (`lg`) และตัวดูภาพ (`sm`)
 *
 * แผงเปิดอยู่ = ไม่แสดงปุ่มนี้: มุมขวาบนเป็นหัวแผงซึ่งมีปุ่มปิดของตัวเอง และแถบบนแคบลง 420px พอดีตอนนั้น
 * (หน้าต่างกว้างขั้นต่ำ 1100px เหลือเนื้อหา 444px) · รายการ "ผู้ช่วย AI" ในเมนูซ้ายยังอยู่และบอกสถานะเปิด/ปิด
 */
export function AssistantButton({ size = 'md' }: { size?: 'sm' | 'md' | 'lg' }) {
  const open = useUi((s) => s.assistantOpen);
  const setOpen = useUi((s) => s.setAssistantOpen);
  if (open) return null;
  return (
    <Tooltip label="ผู้ช่วย AI" side="bottom">
      <button
        type="button"
        aria-label="ผู้ช่วย AI"
        onClick={() => setOpen(true)}
        data-testid="assistant-open"
        className={cn(
          'inline-flex shrink-0 items-center justify-center border border-line-strong text-action transition-colors hover:bg-sunken',
          size === 'sm' ? 'size-8 rounded-lg' : cn('rounded-control bg-surface shadow-card', size === 'lg' ? 'size-11' : 'size-10'),
        )}
      >
        <Sparkles className={size === 'sm' ? 'size-4' : size === 'lg' ? 'size-5' : 'size-[18px]'} aria-hidden />
      </button>
    </Tooltip>
  );
}
