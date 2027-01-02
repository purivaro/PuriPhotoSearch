import type { ReactNode } from 'react';
import { cn } from '@/lib/cn';
import { TIP_DELAY, Tooltip } from '@/components/ui/Overlay';

/** ตารางเครื่องมือ: ช่องละไอคอนกับชื่อ เห็นทุกอย่างในที่เดียวโดยไม่ต้องเลื่อน (DECISIONS ข้อ 96) */
export function ToolGrid({ label, columns = 4, children }: { label: string; columns?: 3 | 4; children: ReactNode }) {
  return (
    <div className={cn('grid gap-1', columns === 3 ? 'grid-cols-3' : 'grid-cols-4')} role="group" aria-label={label}>
      {children}
    </div>
  );
}

interface ToolTileProps {
  icon: ReactNode;
  label: string;
  /** ทำอะไร — ขึ้นเมื่อชี้ค้าง */
  tip?: string;
  /** ถือเครื่องมือนี้อยู่ (กำลังลากหรือระบายบนภาพ) — สีส้ม */
  pressed?: boolean;
  /** แถบปรับข้างล่างเป็นของช่องนี้ — ยังไม่ได้แปลว่าใช้กับรูปนี้ จึงไม่เป็นสีส้ม */
  selected?: boolean;
  /** ค่าที่ปรับไว้ — มีเลข = รูปนี้ใช้เครื่องมือนี้อยู่ */
  value?: string | null;
  disabled?: boolean;
  onClick: () => void;
  testId: string;
}

export function ToolTile({ icon, label, tip, pressed, selected, value, disabled, onClick, testId }: ToolTileProps) {
  const tile = (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      aria-pressed={pressed ?? selected}
      className={cn(
        'relative flex min-h-[58px] min-w-0 flex-col items-center gap-1 rounded-lg border px-0.5 pt-2 pb-1.5 transition-colors disabled:cursor-not-allowed disabled:opacity-45',
        pressed ? 'border-action bg-brand-soft text-action' : selected ? 'border-line-strong bg-sunken' : 'border-transparent enabled:hover:bg-sunken',
        !pressed && (value ? 'text-action' : 'text-ink'),
      )}
      data-testid={testId}
    >
      <span className="[&>svg]:size-6" aria-hidden>
        {icon}
      </span>
      <span className="w-full text-center text-[12px] leading-tight font-semibold">{label}</span>
      {value && (
        <span className="absolute top-0.5 right-0.5 min-w-4 rounded-full bg-action px-1 text-center text-[10.5px] leading-4 font-bold text-on-action tabular-nums" data-testid={`${testId}-value`}>
          {value}
        </span>
      )}
    </button>
  );
  return tip ? (
    <Tooltip label={tip} delay={TIP_DELAY} side="left">
      {tile}
    </Tooltip>
  ) : (
    tile
  );
}
