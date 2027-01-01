import { GalleryThumbnails, Image as ImageIcon, LayoutGrid } from 'lucide-react';
import { IconButton } from '@/components/ui/Button';
import { cn } from '@/lib/cn';
import { THUMB_SIZES, useSettings, type PhotoView } from '@/stores/settings';

const LABELS = ['เล็กมาก', 'เล็ก', 'กลาง', 'ใหญ่', 'ใหญ่มาก'];

const VIEWS: { view: PhotoView; label: string; icon: typeof LayoutGrid }[] = [
  { view: 'grid', label: 'ดูเป็นตาราง', icon: LayoutGrid },
  { view: 'large', label: 'ดูรูปใหญ่ มีรูปเล็กข้างล่าง', icon: GalleryThumbnails },
];

/** สลับมุมมองของรายการรูป (ตาราง / รูปใหญ่) และขนาดรูปของตาราง — จำไว้ใช้ทุกหน้าที่แสดงรูป */
export function PhotoViewControls() {
  const view = useSettings((s) => s.photoView);
  const setView = useSettings((s) => s.setPhotoView);
  return (
    <div className="flex shrink-0 items-center gap-2">
      {view === 'grid' && <ThumbSizeSlider />}
      <div role="group" aria-label="มุมมองรูป" className="inline-flex gap-0.5 rounded-control border border-line bg-surface p-0.5">
        {VIEWS.map(({ view: v, label, icon: Icon }) => (
          <IconButton
            key={v}
            size="sm"
            label={label}
            aria-pressed={view === v}
            onClick={() => setView(v)}
            data-testid={`photo-view-${v}`}
            className={cn(view === v && 'bg-brand-soft text-action hover:bg-brand-soft hover:text-action')}
          >
            <Icon className="size-[18px]" aria-hidden />
          </IconButton>
        ))}
      </div>
    </div>
  );
}

/** แถบปรับขนาดรูปในกริด ๕ ระดับ จำค่าไว้ใช้ทุกหน้าที่แสดงรูป */
function ThumbSizeSlider() {
  const level = useSettings((s) => s.thumbSize);
  const setLevel = useSettings((s) => s.setThumbSize);
  const max = THUMB_SIZES.length - 1;
  return (
    <div className="flex shrink-0 items-center gap-0.5" data-testid="thumb-size">
      <IconButton size="sm" label="รูปเล็กลง" onClick={() => setLevel(level - 1)} disabled={level === 0} data-testid="thumb-size-smaller">
        <ImageIcon className="size-3.5" aria-hidden />
      </IconButton>
      <input
        type="range"
        min={0}
        max={max}
        step={1}
        value={level}
        onChange={(e) => setLevel(Number(e.target.value))}
        aria-label="ขนาดรูป"
        aria-valuetext={LABELS[level]}
        title={`ขนาดรูป: ${LABELS[level]}`}
        data-testid="thumb-size-range"
        className="h-1.5 w-24 cursor-pointer accent-[var(--action)]"
      />
      <IconButton size="sm" label="รูปใหญ่ขึ้น" onClick={() => setLevel(level + 1)} disabled={level === max} data-testid="thumb-size-larger">
        <ImageIcon className="size-5" aria-hidden />
      </IconButton>
    </div>
  );
}
