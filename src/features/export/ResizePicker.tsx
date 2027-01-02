import { useId } from 'react';
import { Segmented, Select, TextInput } from '@/components/ui/Form';
import { EXPORT_OPTIONS, QUALITIES, QUALITY_DEFAULT, type ResizeChoice, type ResizeOptions, type ResizePreset } from './resizeChoice';

export type ResizeHints = Record<'original' | 'long_edge' | 'max', string>;

const EXPORT_HINTS: ResizeHints = {
  original: 'RAW และรูปที่แต่งแล้วบันทึกเป็น JPEG ขนาดเต็ม · รูปที่ไม่ได้แต่งคัดลอกไฟล์เดิม',
  long_edge: 'ย่อเฉพาะรูปที่ใหญ่กว่านี้ รูปที่เล็กกว่าคัดลอกไฟล์เดิม',
  max: 'แอปเลือกความละเอียดและคุณภาพที่ดีที่สุดที่ไฟล์ยังไม่เกินขนาดนี้ให้เอง',
};

interface ResizePickerProps {
  value: ResizeChoice;
  onChange: (value: ResizeChoice) => void;
  error?: string | null;
  /** ตัวเลือกของงานนี้ (ค่าเริ่มต้น = ส่งออกสำเนา) */
  options?: ResizeOptions;
  hints?: ResizeHints;
  className?: string;
  label?: string;
}

/** เลือกขนาด: ต้นฉบับ / ด้านยาวสำเร็จรูป / ด้านยาวที่กำหนดเอง / ขนาดไฟล์ไม่เกิน — ใช้ทั้งส่งออกสำเนาและย่อไฟล์ต้นฉบับ */
export function ResizePicker({ value, onChange, error, options = EXPORT_OPTIONS, hints = EXPORT_HINTS, label = 'ขนาดไฟล์', className }: ResizePickerProps) {
  const id = useId();
  const kind = value.preset === 'original' ? 'original' : value.preset === 'max' ? 'max' : 'long_edge';
  const hint = options.quality && kind !== 'max' && value.quality < QUALITY_DEFAULT ? 'บันทึกใหม่ทุกรูปให้ไฟล์เล็กลง' : hints[kind];
  return (
    <div className={className} data-testid="export-resize">
      <div className="mb-2 flex flex-wrap items-center gap-x-3 gap-y-1.5">
        <span className="text-sm font-semibold text-ink">{label}</span>
        <Segmented
          label={label}
          value={kind === 'max' ? 'bytes' : 'pixels'}
          onChange={(by) => onChange(by === 'bytes' ? { ...value, preset: 'max', edgePreset: value.preset } : { ...value, preset: value.edgePreset })}
          options={[
            { value: 'pixels', label: 'ความละเอียด' },
            { value: 'bytes', label: 'ขนาดไฟล์ไม่เกิน' },
          ]}
          testId="export-resize-by"
        />
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {kind !== 'max' && (
          <Select
            id={id}
            value={value.preset}
            onChange={(e) => onChange({ ...value, preset: e.target.value as ResizePreset, edgePreset: e.target.value as ResizePreset })}
            className="max-w-full min-w-0"
            aria-label="ความละเอียด"
            aria-describedby={`${id}-hint`}
            data-testid="export-resize-preset"
          >
            {options.presets
              .filter((p) => p.value !== 'max')
              .map((p) => (
                <option key={p.value} value={p.value}>
                  {p.label}
                </option>
              ))}
          </Select>
        )}
        {/* ช่องกรอกอยู่ใน span ที่กำหนดความกว้าง: ตัวควบคุมของฟอร์มกว้างเต็มพื้นที่เสมอ (cn ไม่แทนคลาส w-full) */}
        {value.preset === 'custom' && (
          <span className="flex shrink-0 items-center gap-1.5 text-sm whitespace-nowrap text-muted">
            <span className="w-24">
              <TextInput
                inputMode="numeric"
                value={value.customPx}
                onChange={(e) => onChange({ ...value, customPx: e.target.value })}
                aria-label="ด้านยาว (พิกเซล)"
                invalid={Boolean(error)}
                data-testid="export-resize-px"
              />
            </span>
            px
          </span>
        )}
        {value.preset === 'max' && (
          <span className="flex shrink-0 items-center gap-1.5 text-sm whitespace-nowrap text-muted">
            <span className="w-20">
              <TextInput
                inputMode="decimal"
                value={value.maxValue}
                onChange={(e) => onChange({ ...value, maxValue: e.target.value })}
                aria-label="ขนาดไฟล์สูงสุด"
                invalid={Boolean(error)}
                data-testid="export-resize-max"
              />
            </span>
            <Select
              className="w-[5.5rem]"
              value={value.maxUnit}
              onChange={(e) => onChange({ ...value, maxUnit: e.target.value as ResizeChoice['maxUnit'] })}
              aria-label="หน่วยขนาดไฟล์"
            >
              <option value="MB">MB</option>
              <option value="KB">KB</option>
            </Select>
            ต่อรูป
          </span>
        )}
        {options.quality && kind !== 'max' && (
          <label className="flex items-center gap-2 text-sm whitespace-nowrap text-muted">
            คุณภาพ
            <Select value={value.quality} onChange={(e) => onChange({ ...value, quality: Number(e.target.value) })} data-testid="export-quality">
              {QUALITIES.map((q) => (
                <option key={q.value} value={q.value}>
                  {q.label}
                </option>
              ))}
            </Select>
          </label>
        )}
      </div>
      {error ? (
        <p id={`${id}-hint`} role="alert" className="mt-1.5 text-[13px] text-danger">
          {error}
        </p>
      ) : (
        <p id={`${id}-hint`} className="mt-1.5 text-[13px] text-muted">
          {hint}
        </p>
      )}
    </div>
  );
}
