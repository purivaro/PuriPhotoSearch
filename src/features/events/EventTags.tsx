import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { Check, Minus, Pencil, Plus, Settings2, Tag, Trash2, X } from 'lucide-react';
import { Button, IconButton } from '@/components/ui/Button';
import { ConfirmDialog, Dialog } from '@/components/ui/Dialog';
import { ErrorState, LoadingBlock, Spinner } from '@/components/ui/Feedback';
import { TextInput } from '@/components/ui/Form';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/Overlay';
import { cn } from '@/lib/cn';
import { errorMessage, formatCount } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import { EVENT_TAG_COLORS, type EventSummary, type EventTag, type EventTagColor, type EventTagSummary, type Id } from '@/lib/ipc/types';
import { useEventTags } from '@/lib/queries';
import { TAG_COLOR_NAMES, matchTags, nextColor, tagState } from './tagLogic';

/** class ของสี (กำหนดใน index.css) — เขียนเต็มทุกชื่อ ไม่ประกอบจากตัวแปร */
const TAG_CLASS: Record<EventTagColor, string> = {
  red: 'tag-red',
  orange: 'tag-orange',
  amber: 'tag-amber',
  green: 'tag-green',
  teal: 'tag-teal',
  blue: 'tag-blue',
  indigo: 'tag-indigo',
  purple: 'tag-purple',
  pink: 'tag-pink',
  gray: 'tag-gray',
};

const MAX_NAME = 40;

type TaggedEvent = Pick<EventSummary, 'id' | 'title' | 'tags'>;

/** ป้ายกลมมีสี — ชื่อยาวถูกตัดด้วย … (ชื่อเต็มอยู่ใน title) */
export function TagPill({ tag, className }: { tag: Pick<EventTag, 'name' | 'color'> & { id?: Id }; className?: string }) {
  return (
    <span
      className={cn('tag-pill inline-flex max-w-full items-center rounded-full px-2.5 py-0.5 text-[12.5px] leading-[1.35] font-semibold', TAG_CLASS[tag.color], className)}
      title={tag.name}
      data-testid="event-tag"
      data-tag-id={tag.id}
    >
      <span className="truncate">{tag.name}</span>
    </span>
  );
}

/**
 * ป้ายของกิจกรรมบนการ์ด: แถวเดียว เกิน `max` บอกจำนวนที่เหลือ
 * ที่ไม่พอ: ป้ายชื่อสั้นได้ความกว้างเต็มของตัวเองก่อน ป้ายชื่อยาวแบ่งที่เหลือแล้วตัดด้วย … (คอลัมน์ `minmax(0, max-content)`) — ไม่ใช่ทุกป้ายหดเท่ากันจนชื่อสั้นก็ถูกตัด
 */
export function TagPills({ tags, max = 3, className }: { tags: EventTag[]; max?: number; className?: string }) {
  if (tags.length === 0) return null;
  const shown = tags.slice(0, max);
  const rest = tags.slice(max);
  return (
    <div className={cn('grid auto-cols-[minmax(0,max-content)] grid-flow-col items-center justify-start gap-1.5', className)} data-testid="event-tags">
      {shown.map((tag) => (
        <TagPill key={tag.id} tag={tag} className="min-w-0" />
      ))}
      {rest.length > 0 && (
        <span className="text-[12.5px] font-semibold whitespace-nowrap text-muted" title={rest.map((tag) => tag.name).join(' · ')}>
          +{formatCount(rest.length)}
        </span>
      )}
    </div>
  );
}

function ColorSwatches({ value, onChange, label }: { value: EventTagColor; onChange: (color: EventTagColor) => void; label: string }) {
  return (
    <div role="radiogroup" aria-label={label} className="flex flex-wrap gap-1.5">
      {EVENT_TAG_COLORS.map((color) => (
        <button
          key={color}
          type="button"
          role="radio"
          aria-checked={value === color}
          aria-label={`สี${TAG_COLOR_NAMES[color]}`}
          title={`สี${TAG_COLOR_NAMES[color]}`}
          onClick={() => onChange(color)}
          className={cn(
            'tag-dot flex size-6 items-center justify-center rounded-full text-white outline-none focus-visible:ring-2 focus-visible:ring-[var(--action)] focus-visible:ring-offset-2 focus-visible:ring-offset-[var(--surface)]',
            TAG_CLASS[color],
            value === color && 'ring-2 ring-[var(--ink)] ring-offset-2 ring-offset-[var(--surface)]',
          )}
          data-testid="tag-color"
          data-color={color}
        >
          {value === color && <Check className="size-3.5" strokeWidth={3.5} aria-hidden />}
        </button>
      ))}
    </div>
  );
}

function useTagInvalidation() {
  const qc = useQueryClient();
  return () => qc.invalidateQueries({ queryKey: ['events'] });
}

/**
 * รายการป้ายให้ติ๊ก สำหรับกิจกรรมหนึ่งหรือหลายกิจกรรม: ติ๊ก = ติดป้ายทันที (ไม่มีปุ่มบันทึก) · หลายกิจกรรมที่ติดไม่ครบแสดงเป็น "บางกิจกรรม" กดแล้วติดให้ครบ
 * ช่องบนสุดใช้ค้นป้าย และเมื่อไม่มีป้ายชื่อนั้น ใช้สร้างป้ายใหม่พร้อมติดให้เลย
 */
function TagChooser({ events, onManage }: { events: TaggedEvent[]; onManage: () => void }) {
  const tags = useEventTags();
  const invalidate = useTagInvalidation();
  const listId = useId();
  const [text, setText] = useState('');
  const [color, setColor] = useState<EventTagColor | null>(null);
  const [active, setActive] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const all = useMemo(() => tags.data ?? [], [tags.data]);
  const { shown, exact } = useMemo(() => matchTags(all, text), [all, text]);
  const name = text.trim();
  const canCreate = name.length > 0 && !exact;
  const newColor = color ?? nextColor(all);
  const eventIds = events.map((event) => event.id);
  const rows = shown.length + (canCreate ? 1 : 0);

  const toggle = useMutation({
    mutationFn: ({ tag, tagged }: { tag: EventTagSummary; tagged: boolean }) => call('set_events_tag', { eventIds, tagId: tag.id, tagged }),
    onSuccess: async (result, { tagged }) => {
      await invalidate();
      // หลายกิจกรรม: บอกจำนวนที่เปลี่ยนจริง (ติ๊กเดียวมีผลกับหลายการ์ด และการ์ดอาจหลุดจากตัวกรองที่เปิดอยู่)
      if (events.length > 1) {
        toast.success(
          tagged
            ? `ติดป้าย ${result.tag.name} ให้ ${formatCount(result.changed.length)} กิจกรรมแล้ว`
            : `เอาป้าย ${result.tag.name} ออกจาก ${formatCount(result.changed.length)} กิจกรรมแล้ว`,
        );
      }
    },
    onError: (err) => toast.error(errorMessage(err)),
  });
  const create = useMutation({
    mutationFn: async () => {
      const tag = await call('create_event_tag', { name, color: newColor });
      if (eventIds.length > 0) await call('set_events_tag', { eventIds, tagId: tag.id, tagged: true });
      return tag;
    },
    onSuccess: async () => {
      await invalidate();
      setText('');
      setColor(null);
      setError(null);
    },
    // ป้ายอาจถูกสร้างแล้วแต่ติดไม่สำเร็จ: โหลดรายการใหม่ให้เห็นตามจริง
    onError: (err) => {
      setError(errorMessage(err));
      void invalidate();
    },
  });
  const busyTag = toggle.isPending ? (toggle.variables?.tag.id ?? null) : null;

  useEffect(() => setActive(0), [text]);
  const choose = (index: number) => {
    const tag = shown[index];
    // ระหว่างรอผลของป้ายก่อนหน้า ไม่รับการกดซ้อน (ไม่ปิดปุ่ม: ปุ่มที่ถูกปิดทำให้โฟกัสหลุดจากแผง)
    if (tag) {
      if (!toggle.isPending) toggle.mutate({ tag, tagged: tagState(events, tag.id) !== 'all' });
    } else if (canCreate && index === shown.length && !create.isPending) create.mutate();
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      if (rows > 0) setActive((current) => (current + (event.key === 'ArrowDown' ? 1 : rows - 1)) % rows);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      choose(active);
    }
  };

  return (
    <div data-testid="tag-chooser">
      <TextInput
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          setError(null);
        }}
        onKeyDown={onKeyDown}
        maxLength={MAX_NAME}
        placeholder={all.length > 0 ? 'ค้นป้าย หรือพิมพ์ชื่อป้ายใหม่' : 'พิมพ์ชื่อป้ายแรก เช่น อบรม'}
        aria-label="ค้นป้าย หรือพิมพ์ชื่อป้ายใหม่"
        aria-controls={listId}
        invalid={Boolean(error)}
        data-autofocus
        autoFocus
        className="h-9"
        data-testid="tag-chooser-input"
      />
      {error && (
        <p role="alert" className="mt-1.5 text-[13px] text-danger" data-testid="tag-chooser-error">
          {error}
        </p>
      )}
      <div id={listId} className="scroll-thin mt-2 max-h-[248px] overflow-y-auto" role="group" aria-label="ป้ายทั้งหมด">
        {tags.isPending ? (
          <LoadingBlock label="กำลังโหลดป้าย…" className="py-4" />
        ) : tags.isError ? (
          <ErrorState error={tags.error} title="โหลดป้ายไม่สำเร็จ" onRetry={() => void tags.refetch()} compact />
        ) : (
          <>
            {shown.map((tag, index) => {
              const state = tagState(events, tag.id);
              return (
                <button
                  key={tag.id}
                  type="button"
                  role="checkbox"
                  aria-checked={state === 'all' ? true : state === 'some' ? 'mixed' : false}
                  aria-label={`ป้าย ${tag.name}${state === 'some' ? ' (ติดอยู่บางกิจกรรม)' : ''}`}
                  onClick={() => choose(index)}
                  onMouseEnter={() => setActive(index)}
                  className={cn('flex min-h-9 w-full items-center gap-2.5 rounded-lg px-2 py-1 text-left outline-none focus-visible:bg-sunken', active === index && 'bg-sunken')}
                  data-testid="tag-chooser-option"
                  data-tag-id={tag.id}
                  data-state={state}
                >
                  <span
                    className={cn(
                      'flex size-[20px] shrink-0 items-center justify-center rounded-md border-2 text-on-action',
                      state === 'none' ? 'border-line-strong bg-surface' : 'border-action bg-action',
                    )}
                    aria-hidden
                  >
                    {busyTag === tag.id ? (
                      <Spinner className={cn('size-3.5', state === 'none' && 'text-muted')} />
                    ) : state === 'all' ? (
                      <Check className="size-3.5" strokeWidth={3} />
                    ) : (
                      state === 'some' && <Minus className="size-3.5" strokeWidth={3} />
                    )}
                  </span>
                  <TagPill tag={tag} className="min-w-0" />
                  <span className="ml-auto shrink-0 text-[12.5px] text-muted">{formatCount(tag.eventCount)}</span>
                </button>
              );
            })}
            {canCreate && (
              <div className={cn('rounded-lg px-2 py-2', active === shown.length && 'bg-sunken')} onMouseEnter={() => setActive(shown.length)} data-testid="tag-chooser-create">
                <p className="mb-1.5 flex min-w-0 items-center gap-2 text-[13px] text-muted">
                  ป้ายใหม่ <TagPill tag={{ name, color: newColor }} className="min-w-0" />
                </p>
                <ColorSwatches value={newColor} onChange={setColor} label="สีของป้ายใหม่" />
                <Button
                  size="sm"
                  variant="primary"
                  className="mt-2.5"
                  icon={<Plus className="size-4" aria-hidden />}
                  busy={create.isPending}
                  onClick={() => create.mutate()}
                  data-testid="tag-chooser-create-button"
                >
                  {eventIds.length > 0 ? 'สร้างและติดป้าย' : 'สร้างป้าย'}
                </Button>
              </div>
            )}
            {rows === 0 && (
              <p className="px-2 py-3 text-[13px] text-muted" data-testid="tag-chooser-empty">
                {all.length === 0 ? 'ยังไม่มีป้าย — พิมพ์ชื่อป้ายแรกในช่องด้านบน เช่น อบรม · บวช · ประชุม' : `มีป้าย “${name}” อยู่แล้ว`}
              </p>
            )}
          </>
        )}
      </div>
      {all.length > 0 && (
        <div className="mt-2 border-t border-line pt-2">
          <Button size="sm" variant="ghost" icon={<Settings2 className="size-4" aria-hidden />} onClick={onManage} data-testid="tag-chooser-manage">
            จัดการป้าย
          </Button>
        </div>
      )}
    </div>
  );
}

/** ปุ่มเปิดรายการป้ายของกิจกรรมที่ส่งมา (หนึ่งกิจกรรมในหน้ากิจกรรม หรือหลายกิจกรรมในแถบของที่เลือก) */
export function EventTagsButton({
  events,
  children,
  size = 'sm',
  testId = 'event-tags-button',
}: {
  events: TaggedEvent[];
  children: ReactNode;
  size?: 'sm' | 'md';
  testId?: string;
}) {
  const [open, setOpen] = useState(false);
  const [managing, setManaging] = useState(false);
  return (
    <>
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger asChild>
          <Button size={size} icon={<Tag className="size-4" aria-hidden />} data-testid={testId}>
            {children}
          </Button>
        </PopoverTrigger>
        <PopoverContent className="w-[300px] p-3" aria-label="ป้ายของกิจกรรม">
          <TagChooser
            events={events}
            onManage={() => {
              setOpen(false);
              setManaging(true);
            }}
          />
        </PopoverContent>
      </Popover>
      <ManageTagsDialog open={managing} onOpenChange={setManaging} />
    </>
  );
}

/** รายการป้ายของกิจกรรมเดียวในกล่อง — เปิดจากเมนู ⋮ บนการ์ด (เมนูปิดไปแล้ว จึงไม่มีปุ่มให้แผงเกาะ) */
export function EventTagsDialog({ event, open, onOpenChange }: { event: TaggedEvent; open: boolean; onOpenChange: (open: boolean) => void }) {
  const [managing, setManaging] = useState(false);
  return (
    <>
      <Dialog open={open} onOpenChange={onOpenChange} title="ป้ายของกิจกรรม" description={event.title} size="sm">
        {open && (
          <TagChooser
            events={[event]}
            onManage={() => {
              onOpenChange(false);
              setManaging(true);
            }}
          />
        )}
      </Dialog>
      <ManageTagsDialog open={managing} onOpenChange={setManaging} />
    </>
  );
}

function TagForm({
  initial,
  submitLabel,
  busy,
  error,
  onSubmit,
  onCancel,
  testId,
}: {
  initial: { name: string; color: EventTagColor };
  submitLabel: string;
  busy: boolean;
  error: string | null;
  onSubmit: (value: { name: string; color: EventTagColor }) => void;
  onCancel?: () => void;
  testId: string;
}) {
  const [name, setName] = useState(initial.name);
  const [color, setColor] = useState(initial.color);
  const input = useRef<HTMLInputElement>(null);
  const trimmed = name.trim();
  return (
    <form
      className="space-y-2.5"
      onSubmit={(event) => {
        event.preventDefault();
        if (trimmed) onSubmit({ name: trimmed, color });
        else input.current?.focus();
      }}
      data-testid={testId}
    >
      <div className="flex flex-wrap items-center gap-2">
        <TextInput
          ref={input}
          value={name}
          onChange={(e) => setName(e.target.value)}
          maxLength={MAX_NAME}
          placeholder="ชื่อป้าย เช่น อบรม"
          aria-label="ชื่อป้าย"
          invalid={Boolean(error)}
          className="h-9 min-w-[180px] flex-1"
          data-testid="tag-form-name"
        />
        <Button type="submit" size="sm" variant="primary" busy={busy} disabled={!trimmed} data-testid="tag-form-submit">
          {submitLabel}
        </Button>
        {onCancel && (
          <Button size="sm" onClick={onCancel} disabled={busy}>
            ยกเลิก
          </Button>
        )}
      </div>
      <ColorSwatches value={color} onChange={setColor} label="สีของป้าย" />
      {error && (
        <p role="alert" className="text-[13px] text-danger" data-testid="tag-form-error">
          {error}
        </p>
      )}
    </form>
  );
}

/** จัดการป้ายทั้งหมด: สร้าง · เปลี่ยนชื่อ/สี · ลบ (ลบป้ายไม่ลบกิจกรรมหรือรูป) */
export function ManageTagsDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (open: boolean) => void }) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange} title="จัดการป้ายกิจกรรม" description="ป้ายใช้จัดกลุ่มและกรองรายการกิจกรรม เช่น อบรม · บวช · ประชุม — ลบป้ายแล้วกิจกรรมและรูปยังอยู่ครบ" size="md">
      {open && <ManageTags />}
    </Dialog>
  );
}

function ManageTags() {
  const tags = useEventTags();
  const invalidate = useTagInvalidation();
  const [editing, setEditing] = useState<Id | null>(null);
  const [deleting, setDeleting] = useState<EventTagSummary | null>(null);
  // สร้างสำเร็จ → ฟอร์ม "ป้ายใหม่" เริ่มใหม่ (ชื่อว่าง สีถัดไปที่ยังไม่ถูกใช้)
  const [formRound, setFormRound] = useState(0);
  const all = tags.data ?? [];

  const create = useMutation({
    mutationFn: (value: { name: string; color: EventTagColor }) => call('create_event_tag', value),
    onSuccess: async (tag) => {
      await invalidate();
      setFormRound((round) => round + 1);
      toast.success(`สร้างป้าย ${tag.name} แล้ว`);
    },
  });
  const update = useMutation({
    mutationFn: (value: { tagId: Id; name: string; color: EventTagColor }) => call('update_event_tag', value),
    onSuccess: async () => {
      await invalidate();
      setEditing(null);
    },
  });
  const remove = useMutation({
    mutationFn: (tag: EventTagSummary) => call('delete_event_tag', { tagId: tag.id }),
    onSuccess: async (_, tag) => {
      await invalidate();
      setDeleting(null);
      toast.success(`ลบป้าย ${tag.name} แล้ว กิจกรรมและรูปยังอยู่ครบ`);
    },
    onError: (err) => toast.error(errorMessage(err)),
  });

  if (tags.isPending) return <LoadingBlock label="กำลังโหลดป้าย…" />;
  if (tags.isError) return <ErrorState error={tags.error} title="โหลดป้ายไม่สำเร็จ" onRetry={() => void tags.refetch()} compact />;
  return (
    <div data-testid="manage-tags">
      {all.length === 0 ? (
        <p className="rounded-lg bg-sunken px-3 py-3 text-sm text-muted" data-testid="manage-tags-empty">
          ยังไม่มีป้าย สร้างป้ายแรกด้านล่าง แล้วติดให้กิจกรรมจากปุ่ม “ป้าย” ในหน้ากิจกรรม หรือเลือกหลายกิจกรรมแล้วกด “ติดป้าย”
        </p>
      ) : (
        <ul className="divide-y divide-line rounded-xl border border-line">
          {all.map((tag) => (
            <li key={tag.id} className="px-3 py-2.5" data-testid="manage-tags-row" data-tag-id={tag.id}>
              {editing === tag.id ? (
                <TagForm
                  initial={tag}
                  submitLabel="บันทึก"
                  busy={update.isPending}
                  error={update.isError ? errorMessage(update.error) : null}
                  onSubmit={(value) => update.mutate({ tagId: tag.id, ...value })}
                  onCancel={() => {
                    update.reset();
                    setEditing(null);
                  }}
                  testId="tag-edit-form"
                />
              ) : (
                <div className="flex items-center gap-2">
                  <TagPill tag={tag} className="min-w-0" />
                  <span className="ml-auto shrink-0 text-[13px] text-muted">{formatCount(tag.eventCount)} กิจกรรม</span>
                  <IconButton
                    label={`แก้ป้าย ${tag.name}`}
                    size="sm"
                    onClick={() => {
                      update.reset();
                      setEditing(tag.id);
                    }}
                    data-testid="manage-tags-edit"
                  >
                    <Pencil className="size-4" aria-hidden />
                  </IconButton>
                  <IconButton label={`ลบป้าย ${tag.name}`} size="sm" onClick={() => setDeleting(tag)} data-testid="manage-tags-delete">
                    <Trash2 className="size-4" aria-hidden />
                  </IconButton>
                </div>
              )}
            </li>
          ))}
        </ul>
      )}
      <div className="mt-4">
        <p className="mb-1.5 text-sm font-semibold text-ink">ป้ายใหม่</p>
        <TagForm
          key={formRound}
          initial={{ name: '', color: nextColor(all) }}
          submitLabel="สร้างป้าย"
          busy={create.isPending}
          error={create.isError ? errorMessage(create.error) : null}
          onSubmit={(value) => create.mutate(value)}
          testId="tag-create-form"
        />
      </div>
      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(next) => !next && !remove.isPending && setDeleting(null)}
        title={`ลบป้าย ${deleting?.name ?? ''}?`}
        description={
          deleting && deleting.eventCount > 0
            ? `${formatCount(deleting.eventCount)} กิจกรรมที่ติดป้ายนี้จะไม่มีป้ายนี้อีก ตัวกิจกรรมและรูปไม่ถูกลบ`
            : 'ยังไม่มีกิจกรรมที่ติดป้ายนี้ ตัวกิจกรรมและรูปไม่ถูกแตะ'
        }
        confirmLabel="ลบป้าย"
        tone="danger"
        busy={remove.isPending}
        onConfirm={() => deleting && remove.mutate(deleting)}
      />
    </div>
  );
}

const FILTER_CHIP = 'inline-flex h-8 max-w-[220px] items-center gap-1.5 rounded-full border px-3 text-[13px] font-semibold transition-colors';

/**
 * แถวกรองรายการกิจกรรมตามป้าย: กดป้ายเพื่อเปิด/ปิด (เลือกหลายป้าย = กิจกรรมที่ติดป้ายใดป้ายหนึ่ง) · "ยังไม่มีป้าย" ใช้หากิจกรรมที่ยังไม่ได้จัดกลุ่ม
 * ยังไม่มีป้ายเลย: แถวนี้เป็นทางเข้าสร้างป้ายแรก
 */
export function TagFilterRow({
  selected,
  untagged,
  onChange,
}: {
  selected: readonly Id[];
  /** รวมกิจกรรมที่ยังไม่มีป้าย */
  untagged: boolean;
  onChange: (next: { tags?: Id[]; notag?: boolean }) => void;
}) {
  const tags = useEventTags();
  const [managing, setManaging] = useState(false);
  if (tags.isPending) return null;
  const all = tags.data ?? [];
  const active = selected.length > 0 || untagged;
  return (
    <div className="mb-4 flex flex-wrap items-center gap-x-2.5 gap-y-2" data-testid="events-tag-filter">
      <span className="text-sm text-muted">ป้าย</span>
      {tags.isError ? (
        <>
          <span className="text-sm text-danger">โหลดป้ายไม่สำเร็จ</span>
          <Button size="sm" onClick={() => void tags.refetch()}>
            ลองใหม่
          </Button>
        </>
      ) : all.length === 0 ? (
        <>
          <Button size="sm" icon={<Plus className="size-4" aria-hidden />} onClick={() => setManaging(true)} data-testid="events-tags-create">
            สร้างป้าย
          </Button>
          <span className="text-[13px] text-muted">จัดกลุ่มกิจกรรมตามประเภท เช่น อบรม · บวช · ประชุม แล้วกรองได้จากตรงนี้</span>
        </>
      ) : (
        <>
          <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="กรองตามป้าย">
            {all.map((tag) => {
              const on = selected.includes(tag.id);
              return (
                <button
                  key={tag.id}
                  type="button"
                  aria-pressed={on}
                  title={tag.name}
                  onClick={() => onChange({ tags: on ? selected.filter((id) => id !== tag.id) : [...selected, tag.id] })}
                  className={cn(FILTER_CHIP, TAG_CLASS[tag.color], on ? 'tag-pill border-[var(--tag-dot)]' : 'border-line bg-surface text-muted hover:border-line-strong hover:text-ink')}
                  data-testid="events-tag-chip"
                  data-tag-id={tag.id}
                >
                  {on ? <Check className="size-3.5 shrink-0" strokeWidth={3} aria-hidden /> : <span className="tag-dot size-2.5 shrink-0 rounded-full" aria-hidden />}
                  <span className="truncate">{tag.name}</span>
                  <span className={cn('shrink-0 font-normal', !on && 'text-faint')} aria-label={`${formatCount(tag.eventCount)} กิจกรรม`}>
                    {formatCount(tag.eventCount)}
                  </span>
                </button>
              );
            })}
            <button
              type="button"
              aria-pressed={untagged}
              onClick={() => onChange({ notag: !untagged })}
              className={cn(FILTER_CHIP, untagged ? 'border-brand-line bg-brand-soft text-action' : 'border-dashed border-line-strong bg-surface text-muted hover:text-ink')}
              data-testid="events-tag-none"
            >
              ยังไม่มีป้าย
            </button>
          </div>
          {active && (
            <Button size="sm" variant="ghost" icon={<X className="size-4" aria-hidden />} onClick={() => onChange({ tags: [], notag: false })} data-testid="events-tag-clear">
              ล้างป้าย
            </Button>
          )}
          <Button size="sm" variant="ghost" icon={<Settings2 className="size-4" aria-hidden />} onClick={() => setManaging(true)} data-testid="events-tags-manage">
            จัดการป้าย
          </Button>
        </>
      )}
      <ManageTagsDialog open={managing} onOpenChange={setManaging} />
    </div>
  );
}
