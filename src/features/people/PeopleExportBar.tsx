import { Upload, X } from 'lucide-react';
import { useSelectAll } from '@/app/navigation';
import { Button } from '@/components/ui/Button';
import { formatCount } from '@/lib/format';

interface PeopleExportBarProps {
  /** จำนวนคนที่เลือกและยังแสดงอยู่ในรายการ */
  count: number;
  /** จำนวนสำเนาที่จะได้ = ผลรวมจำนวนรูปของแต่ละคน (รูปที่มีหลายคนที่เลือกมีสำเนาในโฟลเดอร์ของทุกคน จึงไม่ใช่จำนวนรูปไม่ซ้ำ) */
  photoCount: number;
  /** จำนวนคนที่แสดงอยู่ตามตัวกรอง */
  visibleCount: number;
  /** ขอบเขตของรูป เช่น "ในงานนี้" (ว่าง = ทุกรูปของคนนั้น) */
  scope?: string;
  onSelectVisible: () => void;
  onClear: () => void;
  onExport: () => void;
}

/** แถบของบุคคลที่เลือก: ส่งออกสำเนาแยกโฟลเดอร์ตามบุคคล (DECISIONS ข้อ 65) — หน้าตาและตำแหน่งเดียวกับแถบเลือกรูป */
export function PeopleExportBar({ count, photoCount, visibleCount, scope = '', onSelectVisible, onClear, onExport }: PeopleExportBarProps) {
  useSelectAll(onSelectVisible);
  if (count === 0) return null;
  return (
    <div className="sticky bottom-4 z-10 mt-4" data-testid="people-selection-bar">
      <div role="region" aria-label="บุคคลที่เลือก" className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-2xl border border-brand-line bg-surface px-4 py-3 shadow-pop">
        <div className="min-w-[min(100%,240px)] flex-1">
          <p className="text-[15px] font-bold text-ink" aria-live="polite" data-testid="people-selection-count">
            เลือก {formatCount(count)} คน
          </p>
          <p className="text-[13px] text-muted" title="รูปที่มีหลายคนที่เลือก มีสำเนาในโฟลเดอร์ของทุกคน" data-testid="people-selection-note">
            ส่งออกรูปของแต่ละคน{scope} ได้โฟลเดอร์ละคน ตั้งชื่อตามชื่อบุคคล · รวม {formatCount(photoCount)} สำเนา
          </p>
        </div>
        {count < visibleCount && (
          <Button size="sm" variant="ghost" onClick={onSelectVisible} data-testid="people-select-visible">
            เลือกทั้งหมดที่แสดง ({formatCount(visibleCount)})
          </Button>
        )}
        <Button size="sm" icon={<X className="size-4" aria-hidden />} onClick={onClear} data-testid="people-selection-clear">
          ล้างที่เลือก
        </Button>
        <Button variant="primary" icon={<Upload className="size-4" aria-hidden />} disabled={photoCount === 0} onClick={onExport} data-testid="people-export-button">
          ส่งออกสำเนา
        </Button>
      </div>
    </div>
  );
}
