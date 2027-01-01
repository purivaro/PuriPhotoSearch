import { GalleryThumbnails, LayoutGrid } from 'lucide-react';
import { IconButton } from '@/components/ui/Button';
import { cn } from '@/lib/cn';

type PhotoView = 'grid' | 'large';

const VIEWS: { view: PhotoView; label: string; icon: typeof LayoutGrid }[] = [
  { view: 'grid', label: 'ดูเป็นตาราง', icon: LayoutGrid },
  { view: 'large', label: 'ดูรูปใหญ่ มีรูปเล็กข้างล่าง', icon: GalleryThumbnails },
];

/** สลับตาราง ↔ รูปใหญ่ (ตัวดูภาพ) — ปุ่มคู่เดียวกันอยู่ทั้งสองฝั่ง เข้าไปด้วยปุ่มไหนก็กลับออกมาด้วยปุ่มนั้นได้ */
export function ViewToggle({ view, onChange }: { view: PhotoView; onChange: () => void }) {
  return (
    <div role="group" aria-label="มุมมองรูป" className="inline-flex shrink-0 gap-0.5 rounded-control border border-line bg-surface p-0.5">
      {VIEWS.map(({ view: v, label, icon: Icon }) => (
        <IconButton
          key={v}
          size="sm"
          label={label}
          aria-pressed={view === v}
          onClick={() => view !== v && onChange()}
          data-testid={`photo-view-${v}`}
          className={cn('size-7', view === v && 'bg-brand-soft text-action hover:bg-brand-soft hover:text-action')}
        >
          <Icon className="size-[18px]" aria-hidden />
        </IconButton>
      ))}
    </div>
  );
}
