import type { ComponentProps } from 'react';
import { TIP_DELAY, Tooltip } from '@/components/ui/Overlay';
import { cn } from '@/lib/cn';

/** ปุ่มของแถบใต้ภาพ · `tip` ขึ้นเมื่อชี้ค้างไว้ (ปุ่มที่กดไม่ได้ให้ระบบแสดงแทน) */
export function BarButton({ tip, disabled, className, ...rest }: ComponentProps<'button'> & { tip: string }) {
  return (
    <Tooltip label={tip} delay={TIP_DELAY}>
      <button
        type="button"
        disabled={disabled}
        title={disabled ? tip : undefined}
        className={cn('flex h-8 items-center justify-center text-[13px] font-semibold text-white/90 transition-colors hover:bg-white/10 disabled:cursor-not-allowed disabled:opacity-40 disabled:hover:bg-transparent', className)}
        {...rest}
      />
    </Tooltip>
  );
}
