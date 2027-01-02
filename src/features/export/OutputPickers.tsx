import { useId, type ReactNode } from 'react';
import { ArrowUp, Plus, X } from 'lucide-react';
import { Button, IconButton } from '@/components/ui/Button';
import { Segmented, Select, TextInput } from '@/components/ui/Form';
import type { NameDateFormat } from '@/lib/ipc/types';
import {
  DATE_FORMATS,
  DIGITS,
  MAX_PARTS,
  PART_KINDS,
  SEPARATORS,
  customFolderName,
  newPart,
  sourceKey,
  type FolderChoice,
  type NamingChoice,
  type PartChoice,
} from './outputChoice';

/** โฟลเดอร์ใต้ปลายทาง: ไม่สร้าง · ชื่อเดียวกับงาน · ตั้งเอง (DECISIONS ข้อ 93) */
export function FolderPicker({
  value,
  onChange,
  sourceFolders,
  error,
}: {
  value: FolderChoice;
  onChange: (value: FolderChoice) => void;
  sourceFolders: string[];
  error: string | null;
}) {
  return (
    <div className="space-y-2" data-testid="export-folder">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
        <span className="text-sm font-semibold text-ink">สร้างโฟลเดอร์</span>
        <Segmented
          label="สร้างโฟลเดอร์ในปลายทาง"
          value={value.mode}
          onChange={(mode) => onChange({ ...value, mode })}
          options={[
            { value: 'none', label: 'ไม่สร้าง' },
            { value: 'source', label: 'ชื่อเดียวกับงาน' },
            { value: 'custom', label: 'ตั้งเอง' },
          ]}
          testId="export-folder-mode"
        />
      </div>
      {value.mode === 'custom' && (
        <TextInput
          value={customFolderName(value, sourceFolders)}
          onChange={(e) => onChange({ ...value, name: e.target.value, nameFor: sourceKey(sourceFolders) })}
          aria-label="ชื่อโฟลเดอร์"
          placeholder="ชื่อโฟลเดอร์"
          maxLength={80}
          invalid={Boolean(error)}
          data-testid="export-folder-name"
        />
      )}
      {error && <FieldError>{error}</FieldError>}
    </div>
  );
}

function FieldError({ children }: { children: ReactNode }) {
  return (
    <p role="alert" className="text-[13px] text-danger">
      {children}
    </p>
  );
}

/** ชื่อไฟล์ของสำเนา: ชื่อเดิม หรือประกอบเองจากข้อความ วันที่ ชื่อเดิม เลขรัน เรียงลำดับได้ */
export function NamingPicker({
  value,
  onChange,
  error,
  children,
}: {
  value: NamingChoice;
  onChange: (value: NamingChoice) => void;
  error: string | null;
  /** ตัวอย่างชื่อจากแผน */
  children?: ReactNode;
}) {
  const id = useId();
  const setPart = (index: number, part: PartChoice) => onChange({ ...value, parts: value.parts.map((p, i) => (i === index ? part : p)) });
  const moveUp = (index: number) => {
    const parts = [...value.parts];
    [parts[index - 1], parts[index]] = [parts[index] as PartChoice, parts[index - 1] as PartChoice];
    onChange({ ...value, parts });
  };
  // ใส่ซ้ำได้เฉพาะข้อความ
  const used = (kind: PartChoice['kind'], except?: number) => kind !== 'text' && value.parts.some((p, i) => i !== except && p.kind === kind);

  return (
    <div className="space-y-2.5 rounded-xl border border-line px-4 py-3" data-testid="export-naming">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
        <span className="text-sm font-semibold text-ink">ชื่อไฟล์</span>
        <Segmented
          label="ชื่อไฟล์ของสำเนา"
          value={value.custom ? 'custom' : 'original'}
          onChange={(mode) => onChange({ ...value, custom: mode === 'custom' })}
          options={[
            { value: 'original', label: 'ชื่อเดิม' },
            { value: 'custom', label: 'ตั้งชื่อใหม่' },
          ]}
          testId="export-naming-mode"
        />
      </div>
      {value.custom && (
        <>
          <ol className="space-y-1.5" aria-label="ส่วนของชื่อไฟล์ตามลำดับ">
            {value.parts.map((part, index) => (
              <li key={index} className="flex flex-wrap items-center gap-2" data-testid="export-name-part">
                <Select
                  className="w-44"
                  value={part.kind}
                  onChange={(e) => setPart(index, newPart(e.target.value as PartChoice['kind']))}
                  aria-label={`ส่วนที่ ${index + 1}`}
                  data-testid="export-name-kind"
                >
                  {PART_KINDS.map((kind) => (
                    <option key={kind.value} value={kind.value} disabled={used(kind.value, index)}>
                      {kind.label}
                    </option>
                  ))}
                </Select>
                <span className="flex min-w-40 flex-1 items-center gap-2">
                  <PartDetail part={part} onChange={(next) => setPart(index, next)} />
                </span>
                <span className="flex shrink-0 items-center">
                  <IconButton label="เลื่อนขึ้น" size="sm" disabled={index === 0} onClick={() => moveUp(index)} data-testid="export-name-up">
                    <ArrowUp className="size-4" aria-hidden />
                  </IconButton>
                  <IconButton
                    label="เอาส่วนนี้ออก"
                    size="sm"
                    disabled={value.parts.length === 1}
                    onClick={() => onChange({ ...value, parts: value.parts.filter((_, i) => i !== index) })}
                    data-testid="export-name-remove"
                  >
                    <X className="size-4" aria-hidden />
                  </IconButton>
                </span>
              </li>
            ))}
          </ol>
          <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm text-muted">
            {value.parts.length < MAX_PARTS && (
              <Button size="sm" icon={<Plus className="size-4" aria-hidden />} onClick={() => onChange({ ...value, parts: [...value.parts, newPart(used('number') ? 'text' : 'number')] })} data-testid="export-name-add">
                เพิ่มส่วน
              </Button>
            )}
            {value.parts.length > 1 && (
              <span className="flex items-center gap-2">
                <label htmlFor={`${id}-sep`}>คั่นด้วย</label>
                <Select id={`${id}-sep`} className="w-36" value={value.separator} onChange={(e) => onChange({ ...value, separator: e.target.value })} data-testid="export-name-separator">
                  {SEPARATORS.map((s) => (
                    <option key={s.label} value={s.value}>
                      {s.label}
                    </option>
                  ))}
                </Select>
              </span>
            )}
            {value.parts.some((p) => p.kind === 'number') && (
              <span className="flex items-center gap-2">
                <label htmlFor={`${id}-order`}>เรียงเลขตาม</label>
                <Select id={`${id}-order`} className="w-40" value={value.order} onChange={(e) => onChange({ ...value, order: e.target.value as NamingChoice['order'] })} data-testid="export-name-order">
                  <option value="taken">เวลาที่ถ่าย</option>
                  <option value="name">ชื่อไฟล์เดิม</option>
                </Select>
              </span>
            )}
          </div>
          {error && <FieldError>{error}</FieldError>}
        </>
      )}
      {children}
    </div>
  );
}

function PartDetail({ part, onChange }: { part: PartChoice; onChange: (part: PartChoice) => void }) {
  switch (part.kind) {
    case 'text':
      return <TextInput value={part.text} onChange={(e) => onChange({ ...part, text: e.target.value })} aria-label="ข้อความในชื่อไฟล์" placeholder="พิมพ์ข้อความ" maxLength={80} data-testid="export-name-text" />;
    case 'date':
      return (
        <Select className="w-full" value={part.format} onChange={(e) => onChange({ ...part, format: e.target.value as NameDateFormat })} aria-label="รูปแบบวันที่" data-testid="export-name-date">
          {DATE_FORMATS.map((f) => (
            <option key={f.value} value={f.value}>
              {f.label}
            </option>
          ))}
        </Select>
      );
    case 'number':
      return (
        <>
          <Select className="w-40 shrink-0" value={part.digits} onChange={(e) => onChange({ ...part, digits: Number(e.target.value) })} aria-label="จำนวนหลัก" data-testid="export-name-digits">
            {DIGITS.map((d) => (
              <option key={d.value} value={d.value}>
                {d.label}
              </option>
            ))}
          </Select>
          <label className="flex items-center gap-2 text-sm whitespace-nowrap text-muted">
            เริ่มที่
            <span className="w-20">
              <TextInput inputMode="numeric" value={part.start} onChange={(e) => onChange({ ...part, start: e.target.value })} data-testid="export-name-start" />
            </span>
          </label>
        </>
      );
    default:
      return null;
  }
}
