import { useId } from 'react';
import { Checkbox, Select, TextInput } from '@/components/ui/Form';
import { EXPORT_OPTIONS, QUALITIES, QUALITY_DEFAULT, type ResizeChoice, type ResizeOptions, type ResizePreset } from './resizeChoice';

export type ResizeHints = Record<'original' | 'long_edge' | 'limit', string>;

export const LIMIT_HINT = 'ปรับคุณภาพให้เองจนไฟล์ไม่เกินขนาดนี้ ยังไม่พอจึงลดความละเอียด';

const EXPORT_HINTS: ResizeHints = {
  original: 'RAW HEIC และรูปที่แต่งแล้วบันทึกเป็น JPEG ขนาดเต็ม · รูปที่ไม่ได้แต่งคัดลอกไฟล์เดิม',
  long_edge: 'ย่อเฉพาะรูปที่ใหญ่กว่านี้ รูปที่เล็กกว่าคัดลอกไฟล์เดิม',
  limit: LIMIT_HINT,
};

interface ResizePickerProps {
  value: ResizeChoice;
  onChange: (value: ResizeChoice) => void;
  /** ผลจาก `toResize`: ค่าที่กรอกไม่ถูกต้อง และช่องที่ต้องแก้ */
  problem?: { error: string; field?: 'px' | 'limit' } | null;
  /** ตัวเลือกของงานนี้ (ค่าเริ่มต้น = ส่งออกสำเนา) */
  options?: ResizeOptions;
  hints?: ResizeHints;
  className?: string;
  label?: string;
}

/** เลือกขนาด: ความละเอียด + คุณภาพ และ/หรือ ขนาดไฟล์ไม่เกิน (คุณภาพเป็นอัตโนมัติ) — ใช้ทั้งส่งออกสำเนาและย่อไฟล์ต้นฉบับ */
export function ResizePicker({ value, onChange, problem, options = EXPORT_OPTIONS, hints = EXPORT_HINTS, label = 'ขนาด', className }: ResizePickerProps) {
  const id = useId();
  const lower = options.quality && value.quality < QUALITY_DEFAULT;
  const hint = value.limit ? hints.limit : lower ? 'บันทึกใหม่ทุกรูปให้ไฟล์เล็กลง' : value.preset === 'original' ? hints.original : hints.long_edge;
  const pickPreset = (preset: ResizePreset) => onChange({ ...value, preset, limit: value.limit || (preset === 'original' && Boolean(options.mustShrink)) });
  return (
    <div className={className} data-testid="export-resize">
      <p className="mb-2 text-sm font-semibold text-ink">{label}</p>
      <div className="flex flex-wrap items-center gap-2">
        <Select
          id={id}
          value={value.preset}
          onChange={(e) => pickPreset(e.target.value as ResizePreset)}
          className="max-w-full min-w-0"
          aria-label="ความละเอียด"
          aria-describedby={`${id}-hint`}
          data-testid="export-resize-preset"
        >
          {options.presets.map((p) => (
            <option key={p.value} value={p.value}>
              {p.label}
            </option>
          ))}
        </Select>
        {/* ช่องกรอกอยู่ใน span ที่กำหนดความกว้าง: ตัวควบคุมของฟอร์มกว้างเต็มพื้นที่เสมอ (cn ไม่แทนคลาส w-full) */}
        {value.preset === 'custom' && (
          <span className="flex shrink-0 items-center gap-1.5 text-sm whitespace-nowrap text-muted">
            <span className="w-24">
              <TextInput
                inputMode="numeric"
                value={value.customPx}
                onChange={(e) => onChange({ ...value, customPx: e.target.value })}
                aria-label="ด้านยาว (พิกเซล)"
                invalid={problem?.field === 'px'}
                data-testid="export-resize-px"
              />
            </span>
            px
          </span>
        )}
        {options.quality && (
          <label className="flex items-center gap-2 text-sm whitespace-nowrap text-muted">
            คุณภาพ
            <Select
              value={value.limit ? 'auto' : value.quality}
              disabled={value.limit}
              onChange={(e) => onChange({ ...value, quality: Number(e.target.value) })}
              data-testid="export-quality"
            >
              {value.limit && <option value="auto">อัตโนมัติ</option>}
              {QUALITIES.map((q) => (
                <option key={q.value} value={q.value}>
                  {q.label}
                </option>
              ))}
            </Select>
          </label>
        )}
      </div>
      <div className="mt-2.5 flex min-h-10 flex-wrap items-center gap-x-2.5 gap-y-1.5 text-sm">
        <label className="flex cursor-pointer items-center gap-2.5 whitespace-nowrap text-ink">
          <Checkbox checked={value.limit} onCheckedChange={(limit) => onChange({ ...value, limit })} label="ขนาดไฟล์ไม่เกิน" testId="export-resize-limit" />
          ขนาดไฟล์ไม่เกิน
        </label>
        {value.limit && (
          <span className="flex shrink-0 items-center gap-1.5 whitespace-nowrap text-muted">
            <span className="w-20">
              <TextInput
                inputMode="decimal"
                value={value.maxValue}
                onChange={(e) => onChange({ ...value, maxValue: e.target.value })}
                aria-label="ขนาดไฟล์สูงสุด"
                invalid={problem?.field === 'limit'}
                data-testid="export-resize-max"
              />
            </span>
            <Select
              className="w-[5.5rem]"
              value={value.maxUnit}
              onChange={(e) => onChange({ ...value, maxUnit: e.target.value as ResizeChoice['maxUnit'] })}
              aria-label="หน่วยขนาดไฟล์"
              data-testid="export-resize-unit"
            >
              <option value="MB">MB</option>
              <option value="KB">KB</option>
            </Select>
            ต่อรูป
          </span>
        )}
      </div>
      {problem ? (
        <p id={`${id}-hint`} role="alert" className="mt-1 text-[13px] text-danger">
          {problem.error}
        </p>
      ) : (
        <p id={`${id}-hint`} className="mt-1 text-[13px] text-muted">
          {hint}
        </p>
      )}
    </div>
  );
}
