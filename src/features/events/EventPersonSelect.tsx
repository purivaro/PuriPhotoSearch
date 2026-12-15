import { useDeferredValue, useState } from 'react';
import { Command } from 'cmdk';
import { Check, ChevronDown, Pin, Search, UsersRound } from 'lucide-react';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/Overlay';
import { FaceAvatar } from '@/features/people/FaceAvatar';
import { cn } from '@/lib/cn';
import { formatCount } from '@/lib/format';
import type { PersonCount } from '@/lib/ipc/types';
import { usePeople } from '@/lib/queries';

const ALL_VALUE = '__all__';

/** เทียบชื่อแบบไม่สนช่องว่างและตัวพิมพ์ ("คุณ ภูผา" = "คุณภูผา") */
export function foldName(text: string): string {
  return text.toLocaleLowerCase().replace(/\s+/g, '');
}

/** คนในงานที่ชื่อตรงกับคำค้น หรืออยู่ในชุด `alsoIds` (คนที่คลังบอกว่าชื่อเล่น/ชื่ออื่นตรง) */
export function matchEventPeople(people: PersonCount[], term: string, alsoIds: ReadonlySet<string> = new Set()): PersonCount[] {
  const key = foldName(term);
  if (!key) return people;
  return people.filter((item) => foldName(item.person.displayName).includes(key) || alsoIds.has(item.person.id));
}

/**
 * ค้นคนในงานด้วยข้อความที่พิมพ์: ชื่อที่แสดงเทียบในเครื่องทันที · ชื่อเล่นและชื่ออื่นอยู่ในคลัง ไม่ได้มากับรายชื่อของงาน
 * จึงถามคลังด้วยคำเดียวกันแล้วเก็บเฉพาะคนที่อยู่ในงานนี้ · `searching` = ยังรอคำตอบของคลังอยู่ (อย่าเพิ่งบอกว่าไม่พบ)
 */
export function useEventPeopleSearch(people: PersonCount[], text: string, enabled = true): { term: string; options: PersonCount[]; searching: boolean } {
  const term = text.trim();
  const deferred = useDeferredValue(term);
  const library = usePeople({ text: deferred }, enabled && Boolean(deferred));
  const aliasIds = new Set(deferred === term ? (library.data ?? []).map((p) => p.id) : []);
  return { term, options: matchEventPeople(people, term, aliasIds), searching: Boolean(term) && (library.isFetching || deferred !== term) };
}

interface EventPersonSelectProps {
  /** คนที่พบในกิจกรรมนี้เท่านั้น (ยืนยันแล้ว + ที่ AI จัดให้) เรียงตามที่ Rust ส่งมา */
  people: PersonCount[];
  personId: string | null;
  onChange: (personId: string | null) => void;
}

/**
 * ช่องเลือกบุคคลของกิจกรรม: พิมพ์ค้นได้ แต่ละแถวมีภาพหน้า ชื่อ และจำนวนรูปในงานนี้
 * ใช้คู่กับป้ายคน — งานที่มีคนหลายสิบหรือเป็นร้อยไม่ต้องเรียงป้ายทุกคนบนหน้า
 * (มาตรฐาน dropdown ที่พิมพ์ค้นได้: ↑ ↓ Enter เลือก · Esc ปิด · พิมพ์บนปุ่มที่ปิดอยู่ = เปิดพร้อมคำที่พิมพ์)
 */
export function EventPersonSelect({ people, personId, onChange }: EventPersonSelectProps) {
  const [open, setOpen] = useState(false);
  const [text, setText] = useState('');
  const { term, options, searching } = useEventPeopleSearch(people, text, open);
  const selected = people.find((item) => item.person.id === personId)?.person ?? null;

  // คุมรายการที่ไฮไลต์เอง (เหมือน PersonPicker): ผลค้นเปลี่ยนแล้วรายการแรกที่ยังแสดงต้องถูกเลือกเสมอ Enter จึงทำงาน
  const [highlighted, setHighlighted] = useState('');
  const values = [...(term ? [] : [ALL_VALUE]), ...options.map((item) => item.person.id)];
  const active = values.includes(highlighted) ? highlighted : (values[0] ?? '');

  const toggle = (next: boolean) => {
    setOpen(next);
    if (next) setHighlighted(personId ?? '');
    else setText('');
  };
  const pick = (id: string | null) => {
    if (id !== personId) onChange(id);
    toggle(false);
  };

  return (
    <Popover open={open} onOpenChange={toggle}>
      <PopoverTrigger asChild>
        <button
          type="button"
          data-testid="event-person-select"
          aria-label={selected ? `บุคคลที่เลือก: ${selected.displayName} — กดเพื่อค้นหาบุคคลอื่นในงานนี้` : `ค้นหาบุคคลในงานนี้ (${formatCount(people.length)} คน)`}
          onKeyDown={(event) => {
            // พิมพ์บนปุ่มที่ยังปิดอยู่ = เปิดพร้อมคำที่พิมพ์
            if (open || event.key.length !== 1 || event.key === ' ' || event.metaKey || event.ctrlKey || event.altKey) return;
            event.preventDefault();
            setText(event.key);
            toggle(true);
          }}
          className={cn(
            'inline-flex h-10 w-[230px] max-w-full items-center gap-2 rounded-control border text-left text-sm transition-colors',
            selected ? 'border-brand-line bg-brand-soft pr-2.5 pl-1.5 font-semibold text-action' : 'border-line-strong bg-surface px-3 text-muted hover:bg-sunken',
          )}
        >
          {selected ? <FaceAvatar asset={selected.coverAsset} name={selected.displayName} decorative className="size-7 text-xs" /> : <Search className="size-[18px] shrink-0" aria-hidden />}
          <span className="min-w-0 flex-1 truncate">{selected ? selected.displayName : 'ค้นหาบุคคล'}</span>
          {!selected && <span className="shrink-0 text-[12.5px]">{formatCount(people.length)} คน</span>}
          <ChevronDown className={cn('size-4 shrink-0 transition-transform', open && 'rotate-180')} aria-hidden />
        </button>
      </PopoverTrigger>
      <PopoverContent aria-label="ค้นหาบุคคลในงานนี้" className="w-[320px] max-w-[calc(100vw-24px)]">
        <Command shouldFilter={false} value={active} onValueChange={setHighlighted} label="บุคคลในงานนี้">
          <div className="flex items-center gap-2 border-b border-line px-3">
            <Search className="size-4 shrink-0 text-muted" aria-hidden />
            <Command.Input
              autoFocus
              data-testid="event-person-search"
              value={text}
              onValueChange={setText}
              placeholder="พิมพ์เพื่อค้นหา"
              className="h-11 min-w-0 flex-1 bg-transparent text-sm text-ink placeholder:text-faint focus:outline-none"
            />
          </div>
          <Command.List className="scroll-thin max-h-[320px] overflow-y-auto p-1.5">
            {!term && (
              <Command.Item
                value={ALL_VALUE}
                data-testid="event-person-option-all"
                onSelect={() => pick(null)}
                className="flex cursor-pointer items-center gap-3 rounded-lg px-2 py-1.5 data-[selected=true]:bg-selected"
              >
                <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-sunken text-muted">
                  <UsersRound className="size-[18px]" aria-hidden />
                </span>
                <span className="min-w-0 flex-1 truncate text-sm font-semibold text-ink">ทุกคน</span>
                {!personId && <Check className="size-4 shrink-0 text-action" aria-label="เลือกอยู่" />}
              </Command.Item>
            )}
            {options.map((item) => (
              <Command.Item
                key={item.person.id}
                value={item.person.id}
                data-testid="event-person-option"
                data-person-id={item.person.id}
                onSelect={() => pick(item.person.id)}
                className="flex cursor-pointer items-center gap-3 rounded-lg px-2 py-1.5 data-[selected=true]:bg-selected"
              >
                <FaceAvatar asset={item.person.coverAsset} name={item.person.displayName} decorative className="size-9" />
                <span className="flex min-w-0 flex-1 items-center gap-1.5">
                  {item.pinned && <Pin className="size-3.5 shrink-0 text-action" fill="currentColor" aria-label="ปักหมุดไว้" />}
                  <span className="truncate text-sm font-semibold text-ink">{item.person.displayName}</span>
                </span>
                <span className="shrink-0 text-[12.5px] text-muted">{formatCount(item.photoCount)} รูป</span>
                {item.person.id === personId && <Check className="size-4 shrink-0 text-action" aria-label="เลือกอยู่" />}
              </Command.Item>
            ))}
            {term && options.length === 0 && (
              <p className="px-3 py-5 text-center text-[13.5px] text-muted" data-testid="event-person-none">
                {searching ? 'กำลังค้นหา…' : `ไม่พบ “${term}” ในงานนี้`}
              </p>
            )}
          </Command.List>
        </Command>
      </PopoverContent>
    </Popover>
  );
}
