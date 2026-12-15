import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react';
import { CalendarDays, ChevronDown, ChevronLeft, ChevronRight } from 'lucide-react';
import { cn } from '@/lib/cn';
import { Popover, PopoverAnchor, PopoverContent } from './Overlay';
import {
  TH_MONTHS,
  TH_MONTHS_ABBR,
  TH_WEEKDAYS_ABBR,
  addDays,
  addMonths,
  daysInMonth,
  formatEditable,
  formatWithWeekday,
  inRange,
  monthGrid,
  parseTyped,
  parts,
  toIso,
  todayIso,
} from './dateLogic';

export interface DateFieldProps {
  /** "YYYY-MM-DD" (ค.ศ.) หรือ "" เมื่อยังไม่ระบุ */
  value: string;
  /** ถูกเรียกครั้งเดียวต่อการเลือก และเฉพาะเมื่อค่าเปลี่ยนจริง */
  onChange: (value: string) => void;
  /** วันแรก/วันสุดท้ายที่เลือกได้ ("YYYY-MM-DD") */
  min?: string;
  max?: string;
  id?: string;
  'aria-label'?: string;
  'aria-describedby'?: string;
  placeholder?: string;
  disabled?: boolean;
  invalid?: boolean;
  /** ล้างค่าได้ (ปุ่ม "ล้าง" และการลบข้อความจนว่าง) — ค่าตั้งต้น true */
  clearable?: boolean;
  /** คลาสของกรอบช่อง — ใส่ความกว้างเองได้ (ค่าตั้งต้นกว้าง 214px) */
  className?: string;
  testId?: string;
}

const EXAMPLE = '15/11/2569';

/**
 * ช่องวันที่ของแอป (แทน `<input type="date">` ของเบราว์เซอร์): ปี พ.ศ. ภาษาไทย
 * - คลิกหรือ Tab เข้าช่อง = ปฏิทินเปิด และพิมพ์ในช่องได้เลย (`15/11/2569` · `15/11/69` · `2026-11-15`) แล้ว Enter
 * - เลือกวันในปฏิทินแล้วปิดเอง · Esc ปิดโดยค่าไม่เปลี่ยน · ↑ ↓ เลื่อนทีละสัปดาห์ ← → ทีละวัน (ก่อนเริ่มพิมพ์) · PageUp/PageDown ทีละเดือน
 * - กดชื่อเดือนเพื่อเลือกเดือน/ปี · วันนี้ · ล้าง · ตกลง
 * โฟกัสอยู่ที่ช่องพิมพ์ตลอด (แผงไม่รับโฟกัส) — ปุ่มในแผงจึงทำงานเหมือนกันทุก WebView ไม่ว่าการคลิกจะย้ายโฟกัสหรือไม่
 */
export function DateField({ value, onChange, min, max, id, placeholder = 'วว/ดด/ปปปป', disabled, invalid, clearable = true, className, testId, ...aria }: DateFieldProps) {
  const inputRef = useRef<HTMLInputElement>(null);
  const wrapRef = useRef<HTMLDivElement>(null);
  const panelId = useId();
  const [open, setOpen] = useState(false);
  /** ข้อความที่กำลังแก้ในช่อง (มีเฉพาะตอนแผงเปิด) */
  const [draft, setDraft] = useState('');
  /** ผู้ใช้พิมพ์เองแล้วหรือยัง — ยังไม่พิมพ์ ← → ใช้เลื่อนวัน และ Enter ใช้วันที่ชี้อยู่ */
  const [typed, setTyped] = useState(false);
  const [cursor, setCursor] = useState('');
  const [view, setView] = useState({ y: 2000, m: 1 });
  const [mode, setMode] = useState<'days' | 'months'>('days');
  const [error, setError] = useState<string | null>(null);
  /** ปิดแผงทั้งที่ช่องยังมีโฟกัส (เลือกวัน/Esc): โฟกัสที่กลับมาเองเมื่อสลับหน้าต่างต้องไม่เปิดแผงซ้ำ */
  const stayClosed = useRef(false);
  const dismissedBy = useRef<'escape' | null>(null);
  /** สถานะเปิดที่อ่านได้ทันที: การปิดหนึ่งครั้งอาจมาสองทาง (คลิกนอกแผง แล้วช่องเสียโฟกัสตามมา) — ต้องแจ้งค่าครั้งเดียว */
  const openNow = useRef(false);
  /** คลิกที่เปิดแผง: เลือกข้อความทั้งช่องหลังปล่อยเมาส์ (ไม่อย่างนั้นเบราว์เซอร์วางเคอร์เซอร์ตรงที่คลิกแทน) */
  const selectOnRelease = useRef(false);

  const today = todayIso();
  const selectable = (iso: string) => inRange(iso, min, max);
  const rangeText = min && max ? `เลือกได้ตั้งแต่ ${formatEditable(min)} ถึง ${formatEditable(max)}` : min ? `เลือกได้ตั้งแต่ ${formatEditable(min)}` : max ? `เลือกได้ถึง ${formatEditable(max)}` : '';

  const show = (iso: string) => {
    const p = parts(iso);
    if (p) setView({ y: p.y, m: p.m });
  };
  const openPanel = (text?: string) => {
    if (disabled || openNow.current) return;
    openNow.current = true;
    // เริ่มที่ค่าปัจจุบัน ไม่มีก็วันนี้ (หรือขอบของช่วงที่เลือกได้ เมื่อวันนี้อยู่นอกช่วง)
    const start = value || (selectable(today) ? today : today < (min ?? '') ? min! : (max ?? today));
    setCursor(start);
    show(start);
    setMode('days');
    setError(null);
    setDraft(text ?? (value ? formatEditable(value) : ''));
    setTyped(text !== undefined);
    setOpen(true);
  };
  /** โฟกัสอยู่ในแผงหรือไม่ — ปกติไม่อยู่ (แผงไม่รับโฟกัสจากเมาส์) แต่โปรแกรมอ่านจอย้ายโฟกัสไปที่ปุ่มก่อนกดให้ */
  const inPanel = (node: EventTarget | null) => node instanceof Node && Boolean(document.getElementById(panelId)?.contains(node));
  const closePanel = () => {
    openNow.current = false;
    setOpen(false);
    setError(null);
    const active = document.activeElement;
    if (active === inputRef.current || inPanel(active)) stayClosed.current = true;
    // ปุ่มที่ถือโฟกัสกำลังจะหายไปพร้อมแผง: คืนโฟกัสให้ช่อง (ไม่เปิดแผงซ้ำ)
    if (inPanel(active)) inputRef.current?.focus();
  };
  const commit = (next: string) => {
    if (next !== value) onChange(next);
    closePanel();
  };
  /** ใช้สิ่งที่อยู่ในช่อง: คืน false เมื่อใช้ไม่ได้ (พร้อมเหตุผลเมื่อ `explain`) */
  const applyDraft = (explain: boolean): boolean => {
    if (!openNow.current) return true;
    if (!typed) {
      // ยังไม่ได้พิมพ์: ช่องแสดงค่าที่ชี้อยู่ (ค่าเดิม หรือวันที่เลื่อนไปด้วยลูกศร) — ช่องว่าง = ไม่ได้เลือกอะไร
      if (draft) commit(cursor);
      else closePanel();
      return true;
    }
    if (!draft.trim()) {
      if (clearable) commit('');
      else if (explain) setError('ช่องนี้ต้องมีวันที่');
      return clearable;
    }
    const parsed = parseTyped(draft);
    if (!parsed) {
      if (explain) setError(`อ่านวันที่ไม่ได้ พิมพ์เป็น วัน/เดือน/ปี เช่น ${EXAMPLE}`);
      return false;
    }
    if (!selectable(parsed)) {
      if (explain) setError(rangeText);
      return false;
    }
    commit(parsed);
    return true;
  };
  /** ออกจากช่อง (Tab · คลิกที่อื่น): ใช้ค่าที่อยู่ในช่องถ้าใช้ได้ ไม่ได้ก็คงค่าเดิม — ไม่ค้างผู้ใช้ไว้ที่ช่อง */
  const leave = () => {
    if (!applyDraft(false)) closePanel();
  };
  const pick = (iso: string) => {
    if (openNow.current) commit(iso);
  };
  /** ข้อความในช่องเปลี่ยนเพราะผู้ใช้พิมพ์/วาง: เปิดแผงถ้ายังปิด แล้วให้ปฏิทินตามไปที่วันที่อ่านได้ */
  const typeText = (text: string) => {
    if (!openNow.current) {
      openPanel(text);
    } else {
      setDraft(text);
      setTyped(true);
      setError(null);
    }
    const parsed = parseTyped(text);
    if (parsed && selectable(parsed)) {
      setCursor(parsed);
      show(parsed);
      setMode('days');
    }
  };
  const moveCursor = (next: string) => {
    if (!selectable(next) || !parts(next)) return;
    setCursor(next);
    show(next);
    setMode('days');
    setDraft(formatEditable(next));
    setTyped(false);
    setError(null);
  };

  // วงชี้วัน (คีย์บอร์ด) แสดงเมื่อช่องมีวันที่ที่ตรงกับมันจริง: ช่องว่างหรือข้อความที่อ่านไม่ได้ กด Enter แล้วไม่ได้วันนั้น จึงไม่ชี้
  const cursorShown = draft !== '' && (!typed || parseTyped(draft) === cursor);

  // ยังไม่ได้พิมพ์เอง: เลือกข้อความทั้งช่องไว้ พิมพ์ทับได้ทันที
  useEffect(() => {
    if (open && !typed && document.activeElement === inputRef.current) inputRef.current?.select();
  }, [open, typed, draft]);

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (!open) {
      // แผงปิดแต่ช่องยังมีโฟกัส (เพิ่งเลือกวัน/กด Esc): ช่องแสดงวันที่แบบอ่าน ("เสาร์ 28 พ.ย. 2569") ซึ่งแก้ต่อท้ายไม่ได้ —
      // พิมพ์ = เริ่มวันที่ใหม่จากตัวที่พิมพ์ · ลบ/ลูกศร = เปิดแผงพร้อมค่าเดิมที่เลือกไว้ทั้งช่อง
      if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
        event.preventDefault();
        if (event.key !== ' ') typeText(event.key);
      } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp' || event.key === 'Backspace' || event.key === 'Delete') {
        event.preventDefault();
        openPanel();
      }
      return;
    }
    // ช่องยังไม่มีวันที่ที่ชี้อยู่ (ว่าง หรือพิมพ์ค้างที่อ่านไม่ได้): ลูกศรครั้งแรกชี้วันตั้งต้นก่อน ยังไม่ขยับ
    const step = (next: string) => moveCursor(cursorShown ? next : cursor);
    switch (event.key) {
      case 'Enter':
        event.preventDefault();
        applyDraft(true);
        break;
      case 'ArrowDown':
      case 'ArrowUp':
        event.preventDefault();
        step(addDays(cursor, event.key === 'ArrowDown' ? 7 : -7));
        break;
      case 'ArrowLeft':
      case 'ArrowRight':
        if (typed) return;
        event.preventDefault();
        step(addDays(cursor, event.key === 'ArrowRight' ? 1 : -1));
        break;
      case 'PageDown':
      case 'PageUp':
        event.preventDefault();
        step(addMonths(cursor, event.key === 'PageDown' ? 1 : -1));
        break;
    }
  };

  const monthSelectable = (y: number, m: number) => inRange(toIso(y, m, daysInMonth(y, m))!, min) && inRange(toIso(y, m, 1)!, undefined, max);
  const shiftView = (months: number) => {
    const p = parts(addMonths(toIso(view.y, view.m, 1)!, months));
    if (p) setView({ y: p.y, m: p.m });
  };
  const shifted = (months: number) => {
    const p = parts(addMonths(toIso(view.y, view.m, 1)!, months))!;
    return monthSelectable(p.y, p.m);
  };

  const shownText = open ? draft : value ? formatWithWeekday(value) : '';
  const navButton = 'flex size-8 items-center justify-center rounded-lg text-muted hover:bg-sunken hover:text-ink disabled:opacity-35 disabled:hover:bg-transparent';
  const footButton = 'rounded-lg px-2.5 py-1.5 text-[13.5px] font-semibold hover:bg-sunken disabled:opacity-40 disabled:hover:bg-transparent';

  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        if (next) return;
        // Radix ปิดให้เมื่อกด Esc (ค่าไม่เปลี่ยน) หรือคลิก/ย้ายโฟกัสออกนอก (ใช้ค่าที่พิมพ์ถ้าใช้ได้)
        if (dismissedBy.current === 'escape') closePanel();
        else leave();
        dismissedBy.current = null;
      }}
    >
      <PopoverAnchor asChild>
        <div ref={wrapRef} className={cn('relative', className ?? 'w-[214px]')}>
          <CalendarDays className="pointer-events-none absolute top-1/2 left-3 size-[17px] -translate-y-1/2 text-muted" aria-hidden />
          <input
            ref={inputRef}
            id={id}
            type="text"
            inputMode="numeric"
            autoComplete="off"
            spellCheck={false}
            role="combobox"
            aria-haspopup="dialog"
            aria-expanded={open}
            aria-controls={open ? panelId : undefined}
            aria-invalid={invalid || Boolean(error) || undefined}
            aria-label={aria['aria-label']}
            aria-describedby={aria['aria-describedby']}
            disabled={disabled}
            placeholder={open ? EXAMPLE : placeholder}
            value={shownText}
            title={!open && value ? formatEditable(value) : undefined}
            data-testid={testId}
            data-value={value}
            className={cn(
              'h-10 w-full rounded-control border border-line-strong bg-surface pr-3 pl-9 text-sm text-ink transition-colors placeholder:text-faint focus:border-brand disabled:bg-sunken disabled:text-faint',
              (invalid || error) && 'border-danger',
            )}
            onFocus={() => {
              if (stayClosed.current) return;
              openPanel();
            }}
            onPointerDown={() => {
              stayClosed.current = false;
              // คลิกตอนแผงปิด (รวมถึงช่องที่ยังมีโฟกัสหลังเลือกวัน): ข้อความในช่องกำลังจะเปลี่ยนเป็นแบบแก้ไข — เลือกทั้งช่อง · แผงเปิดอยู่แล้ว = วางเคอร์เซอร์ตามปกติ
              selectOnRelease.current = !openNow.current;
              openPanel();
            }}
            onMouseUp={(event) => {
              if (!selectOnRelease.current) return;
              selectOnRelease.current = false;
              event.preventDefault();
              inputRef.current?.select();
            }}
            onBlur={(event) => {
              // หน้าต่างเสียโฟกัส (สลับแอป): ช่องยังเป็น activeElement — ไม่ถือว่าออกจากช่อง · โฟกัสย้ายเข้าแผงของตัวเอง ก็ยังไม่ได้ออก
              if (document.activeElement === inputRef.current || inPanel(event.relatedTarget)) return;
              stayClosed.current = false;
              leave();
            }}
            onChange={(event) => typeText(event.target.value)}
            onPaste={(event) => {
              if (openNow.current) return;
              event.preventDefault();
              typeText(event.clipboardData.getData('text').trim());
            }}
            onKeyDown={onKeyDown}
          />
        </div>
      </PopoverAnchor>
      <PopoverContent
        id={panelId}
        aria-label="เลือกวันที่"
        data-testid="date-panel"
        className="max-h-[var(--radix-popover-content-available-height)] w-[292px] overflow-y-auto p-3"
        onOpenAutoFocus={(event) => event.preventDefault()}
        onCloseAutoFocus={(event) => event.preventDefault()}
        // แผงไม่รับโฟกัส: ช่องพิมพ์ยังพิมพ์ต่อได้ระหว่างเลือกในแผง
        onMouseDown={(event) => event.preventDefault()}
        onEscapeKeyDown={() => {
          dismissedBy.current = 'escape';
        }}
        onInteractOutside={(event) => {
          if (wrapRef.current?.contains(event.target as Node)) event.preventDefault();
        }}
      >
        <div className="mb-2 flex items-center gap-1">
          <button type="button" tabIndex={-1} className={navButton} aria-label={mode === 'days' ? 'เดือนก่อนหน้า' : 'ปีก่อนหน้า'} disabled={mode === 'days' && !shifted(-1)} onClick={() => (mode === 'days' ? shiftView(-1) : setView({ y: view.y - 1, m: view.m }))} data-testid="date-prev">
            <ChevronLeft className="size-[18px]" aria-hidden />
          </button>
          <button
            type="button"
            tabIndex={-1}
            aria-expanded={mode === 'months'}
            title={mode === 'days' ? 'เลือกเดือนและปี' : 'กลับไปเลือกวัน'}
            className="flex h-8 flex-1 items-center justify-center gap-1 rounded-lg text-[14.5px] font-bold text-ink hover:bg-sunken"
            onClick={() => setMode(mode === 'days' ? 'months' : 'days')}
            data-testid="date-title"
          >
            {mode === 'days' ? `${TH_MONTHS[view.m - 1]} ${view.y + 543}` : `พ.ศ. ${view.y + 543}`}
            <ChevronDown className={cn('size-4 text-muted transition-transform', mode === 'months' && 'rotate-180')} aria-hidden />
          </button>
          <button type="button" tabIndex={-1} className={navButton} aria-label={mode === 'days' ? 'เดือนถัดไป' : 'ปีถัดไป'} disabled={mode === 'days' && !shifted(1)} onClick={() => (mode === 'days' ? shiftView(1) : setView({ y: view.y + 1, m: view.m }))} data-testid="date-next">
            <ChevronRight className="size-[18px]" aria-hidden />
          </button>
        </div>

        {mode === 'days' ? (
          // ปุ่มธรรมดาในกลุ่ม ไม่ใช้ role grid: WebKit ซ่อน gridcell ที่ไม่อยู่ใน row จากโปรแกรมอ่านจอ — ชื่อวันในสัปดาห์อยู่ในป้ายของแต่ละปุ่มแล้ว
          <div role="group" aria-label={`${TH_MONTHS[view.m - 1]} ${view.y + 543}`}>
            <div aria-hidden className="mb-1 grid grid-cols-7 text-center text-[12px] font-semibold text-muted">
              {TH_WEEKDAYS_ABBR.map((name, i) => (
                <span key={name} className={cn('py-1', (i === 0 || i === 6) && 'text-action')}>
                  {name}
                </span>
              ))}
            </div>
            <div className="grid grid-cols-7 gap-y-0.5">
              {monthGrid(view.y, view.m).map((cell) => {
                const isSelected = cell.iso === value;
                const isCursor = cursorShown && cell.iso === cursor;
                const isToday = cell.iso === today;
                return (
                  <button
                    key={cell.iso}
                    type="button"
                    tabIndex={-1}
                    aria-pressed={isSelected}
                    aria-current={isToday ? 'date' : undefined}
                    aria-label={formatWithWeekday(cell.iso)}
                    disabled={!selectable(cell.iso)}
                    data-testid="date-day"
                    data-date={cell.iso}
                    data-cursor={isCursor || undefined}
                    onClick={() => pick(cell.iso)}
                    className={cn(
                      'mx-auto flex size-9 items-center justify-center rounded-full text-[13.5px] transition-colors disabled:cursor-not-allowed disabled:opacity-30',
                      // สีตัวเลขของวันที่เลือกต้องชนะทุกสถานะ (วันที่เลือกที่ตรงกับวันนี้ ตัวเลขต้องไม่หาย)
                      isSelected
                        ? 'bg-action font-bold text-on-action'
                        : cn(cell.inMonth ? 'text-ink' : 'text-faint', isToday && 'font-bold text-action ring-1 ring-brand-line ring-inset', 'enabled:hover:bg-sunken'),
                      isCursor && !isSelected && 'bg-brand-soft',
                      isCursor && 'outline-2 outline-offset-1 outline-brand',
                    )}
                  >
                    {cell.day}
                  </button>
                );
              })}
            </div>
          </div>
        ) : (
          <div className="grid grid-cols-3 gap-1.5 py-1" role="group" aria-label={`เลือกเดือนของ พ.ศ. ${view.y + 543}`}>
            {TH_MONTHS_ABBR.map((name, i) => {
              const current = parts(value);
              const isSelected = current?.y === view.y && current.m === i + 1;
              return (
                <button
                  key={name}
                  type="button"
                  tabIndex={-1}
                  disabled={!monthSelectable(view.y, i + 1)}
                  data-testid="date-month"
                  data-month={i + 1}
                  onClick={() => {
                    setView({ y: view.y, m: i + 1 });
                    setMode('days');
                  }}
                  className={cn(
                    'h-10 rounded-lg text-[13.5px] font-semibold transition-colors disabled:cursor-not-allowed disabled:opacity-30',
                    isSelected ? 'bg-action text-on-action' : cn('text-ink enabled:hover:bg-sunken', view.m === i + 1 && 'bg-brand-soft text-action'),
                  )}
                >
                  {name}
                </button>
              );
            })}
          </div>
        )}

        {error && (
          <p role="alert" className="mt-2 text-[12.5px] leading-snug text-danger" data-testid="date-error">
            {error}
          </p>
        )}
        <p className="sr-only" aria-live="polite">
          {cursor ? formatWithWeekday(cursor) : ''}
        </p>

        <div className="mt-2 flex items-center gap-1 border-t border-line pt-2">
          <button type="button" tabIndex={-1} className={cn(footButton, 'text-action')} disabled={!selectable(today)} onClick={() => pick(today)} data-testid="date-today">
            วันนี้
          </button>
          <span className="flex-1" />
          {clearable && (
            <button type="button" tabIndex={-1} className={cn(footButton, 'text-muted')} disabled={!value && !draft} onClick={() => pick('')} data-testid="date-clear">
              ล้าง
            </button>
          )}
          <button type="button" tabIndex={-1} className={cn(footButton, 'bg-action text-on-action hover:bg-action-hover')} onClick={() => applyDraft(true)} data-testid="date-ok">
            ตกลง
          </button>
        </div>
      </PopoverContent>
    </Popover>
  );
}
