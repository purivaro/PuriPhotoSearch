import { Star } from 'lucide-react';
import { cn } from '@/lib/cn';
import { formatCount } from '@/lib/format';
import type { EditPreset, Id } from '@/lib/ipc/types';
import { presetSummary } from './EditPresets';
import { missingParts, missingTip } from './unsupported';

/** รายการ preset ให้เลือกหนึ่งตัว: ค่าที่มี และจำนวนจุดที่ต่างจาก Lightroom */
export function PresetChoices({ presets, chosen, onChoose, testId }: { presets: EditPreset[]; chosen: Id | null; onChoose: (id: Id) => void; testId: string }) {
  return (
    <div role="radiogroup" aria-label="preset" className="space-y-1.5">
      {presets.map((p) => (
        <button
          key={p.id}
          type="button"
          role="radio"
          aria-checked={chosen === p.id}
          onClick={() => onChoose(p.id)}
          className={cn(
            'flex w-full items-start gap-2.5 rounded-xl border px-3.5 py-2.5 text-left',
            chosen === p.id ? 'border-action bg-brand-soft' : 'border-line hover:bg-sunken',
          )}
          data-testid={testId}
        >
          <span aria-hidden className={cn('mt-1 flex size-4 shrink-0 items-center justify-center rounded-full border-2', chosen === p.id ? 'border-action' : 'border-line-strong')}>
            {chosen === p.id && <span className="size-2 rounded-full bg-action" />}
          </span>
          <span className="min-w-0 flex-1">
            <span className="flex items-center gap-1.5">
              <span className="truncate text-sm font-semibold text-ink">{p.name}</span>
              {p.favorite && <Star className="size-3.5 shrink-0 fill-current text-action" aria-label="ตัวโปรด" />}
              <span className="shrink-0 rounded bg-sunken px-1.5 py-px text-[12px] font-semibold text-muted">{p.source === 'lightroom' ? 'Lightroom' : 'ของฉัน'}</span>
            </span>
            <span className="mt-0.5 block text-[12.5px] text-muted">{presetSummary(p.adjust, p.masks)}</span>
            {p.unsupported.length > 0 && (
              <span className="mt-0.5 block text-[12.5px] text-muted" title={missingTip(p.unsupported)}>
                ต่างจาก Lightroom {formatCount(missingParts(p.unsupported).length)} จุด
              </span>
            )}
          </span>
        </button>
      ))}
    </div>
  );
}
