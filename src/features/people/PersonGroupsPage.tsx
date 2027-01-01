import { useDeferredValue, useMemo, useState, type FormEvent, type ReactNode } from 'react';
import { Link } from 'react-router';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Command } from 'cmdk';
import { toast } from 'sonner';
import { Check, ChevronRight, FolderPlus, Images, Pencil, Plus, Search, SearchX, Trash2, UserMinus, UserPlus, Users, UsersRound } from 'lucide-react';
import { Page, PageHeader, useDocumentTitle } from '@/app/PageLayout';
import { useSelectAll } from '@/app/navigation';
import { useTextParam, useViewParams } from '@/app/useViewParams';
import { Button } from '@/components/ui/Button';
import { ConfirmDialog, Dialog } from '@/components/ui/Dialog';
import { EmptyState, ErrorState, LoadingBlock, Spinner } from '@/components/ui/Feedback';
import { Checkbox, TextInput } from '@/components/ui/Form';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/Overlay';
import { cn } from '@/lib/cn';
import { errorMessage, formatCount } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { GroupMembersResult, GroupSummary, Id, PersonSummary } from '@/lib/ipc/types';
import { invalidatePeopleData, useGroups, usePeople } from '@/lib/queries';
import { groupSearchPath } from '@/features/search/searchParams';
import { FaceAvatar } from './FaceAvatar';

/** ค่าในช่อง `?group=` ของมุมมอง "ยังไม่จัดกลุ่ม" (คำนวณจากคนที่ไม่มีกลุ่ม ไม่ใช่กลุ่มจริง) */
const VIEW = { session: ['group', 'q'] } as const;
const UNGROUPED = 'ungrouped';
const MAX_GROUP_NAME = 80;

/**
 * S11 — จัดกลุ่มบุคคล: รายการกลุ่มซ้าย · คนในกลุ่มขวา · เลือกหลายคนแล้วเพิ่มเข้ากลุ่ม/นำออก
 * คนหนึ่งอยู่ได้หลายกลุ่ม · การเพิ่ม/นำออกแตะเฉพาะความสัมพันธ์กับกลุ่มนั้น ไม่แตะชื่อ ใบหน้า หรือรูป (DECISIONS ข้อ 54)
 */
export function PersonGroupsPage() {
  useDocumentTitle('จัดกลุ่มบุคคล');
  const [params, patch] = useViewParams('groups', VIEW);
  const groups = useGroups();
  const active = usePeople();
  const ungroupedCount = (active.data ?? []).filter((p) => p.groups.length === 0).length;
  const list = groups.data ?? [];
  const wanted = params.get('group');
  // ไม่ระบุกลุ่ม: เปิดกลุ่มแรก (ยังไม่มีกลุ่ม = หน้าว่างที่ชวนสร้างกลุ่มแรก)
  const selected = wanted ?? list[0]?.id ?? null;
  const group = selected && selected !== UNGROUPED ? (list.find((g) => g.id === selected) ?? null) : null;
  const select = (key: string | null, replace = false) => patch({ group: key, q: null }, { push: !replace });
  const search = { text: params.get('q') ?? '', onChange: (q: string) => patch({ q }) };

  return (
    <Page>
      <PageHeader breadcrumb={[{ label: 'บุคคล', to: '/people' }, { label: 'จัดกลุ่ม' }]} />
      {groups.isPending || active.isPending ? (
        <LoadingBlock label="กำลังโหลดกลุ่ม…" />
      ) : groups.isError ? (
        <ErrorState error={groups.error} title="โหลดรายการกลุ่มไม่สำเร็จ" onRetry={() => void groups.refetch()} />
      ) : (
        <div className="grid items-start gap-5 lg:grid-cols-[280px_minmax(0,1fr)]">
          <GroupList groups={list} selected={selected} ungroupedCount={ungroupedCount} onSelect={select} />
          <section className="min-w-0 rounded-2xl border border-line bg-surface p-5 shadow-card" aria-label="บุคคลในกลุ่ม">
            {selected === UNGROUPED ? (
              <MembersPane key={UNGROUPED} group={null} groups={list} search={search} />
            ) : group ? (
              <MembersPane key={group.id} group={group} groups={list} search={search} onDeleted={() => select(null, true)} />
            ) : selected ? (
              <EmptyState
                compact
                icon={<SearchX aria-hidden />}
                title="ไม่พบกลุ่มนี้"
                description="กลุ่มอาจถูกลบไปแล้ว — เลือกกลุ่มอื่นจากรายการ"
                action={<Button onClick={() => select(null, true)}>ดูกลุ่มแรก</Button>}
              />
            ) : (
              <EmptyState
                icon={<UsersRound aria-hidden />}
                title="ยังไม่มีกลุ่ม"
                description="จัดรายชื่อเป็นกลุ่มตามงาน เช่น ทีมงาน ผู้เข้าร่วม หรือครอบครัว — คนหนึ่งอยู่ได้หลายกลุ่ม และกรองตามกลุ่มได้ในหน้าบุคคล"
                action={<CreateGroupButton groups={list} onCreated={(g) => select(g.id)} label="สร้างกลุ่มแรก" variant="primary" />}
              />
            )}
          </section>
        </div>
      )}
    </Page>
  );
}

function GroupList({
  groups,
  selected,
  ungroupedCount,
  onSelect,
}: {
  groups: GroupSummary[];
  selected: string | null;
  ungroupedCount: number;
  onSelect: (key: string) => void;
}) {
  return (
    <nav aria-label="กลุ่ม" className="rounded-2xl border border-line bg-surface p-3 shadow-card lg:sticky lg:top-[92px]">
      <div className="mb-2 flex items-center justify-between gap-2 px-1">
        <h2 className="text-[15px] font-bold text-ink">กลุ่ม {groups.length > 0 && <span className="font-normal text-muted">({formatCount(groups.length)})</span>}</h2>
        <CreateGroupButton groups={groups} onCreated={(g) => onSelect(g.id)} label="กลุ่มใหม่" variant="ghost" size="sm" />
      </div>
      <ul className="scroll-thin max-h-[calc(100vh-260px)] space-y-0.5 overflow-y-auto" data-testid="group-list">
        {groups.map((group) => (
          <li key={group.id}>
            <GroupListItem active={selected === group.id} onClick={() => onSelect(group.id)} count={group.memberCount} testId="group-item" groupId={group.id}>
              {group.name}
            </GroupListItem>
          </li>
        ))}
      </ul>
      <div className="mt-2 border-t border-line pt-2">
        <GroupListItem active={selected === UNGROUPED} onClick={() => onSelect(UNGROUPED)} count={ungroupedCount} testId="group-ungrouped" muted>
          ยังไม่จัดกลุ่ม
        </GroupListItem>
      </div>
    </nav>
  );
}

function GroupListItem({
  active,
  onClick,
  count,
  children,
  testId,
  groupId,
  muted,
}: {
  active: boolean;
  onClick: () => void;
  count: number;
  children: ReactNode;
  testId: string;
  groupId?: string;
  muted?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={active ? 'true' : undefined}
      data-testid={testId}
      data-group-id={groupId}
      className={cn(
        'flex h-10 w-full items-center gap-2 rounded-lg px-2.5 text-left text-sm',
        active ? 'bg-selected font-semibold text-ink' : 'text-ink hover:bg-sunken',
        muted && !active && 'text-muted',
      )}
    >
      <span className="min-w-0 flex-1 truncate">{children}</span>
      <span className="shrink-0 text-[12.5px] text-muted tabular-nums">{formatCount(count)}</span>
    </button>
  );
}

/** ตรวจชื่อกลุ่มก่อนส่ง (backend ตรวจซ้ำเป็นตัวตัดสิน): ว่าง · ยาวเกิน · ซ้ำกับกลุ่มอื่น (ไม่สนตัวพิมพ์/ช่องว่างหัวท้าย) */
function groupNameProblem(name: string, groups: GroupSummary[], except?: Id): string | null {
  const trimmed = name.trim();
  if (!trimmed) return 'ใส่ชื่อกลุ่ม';
  if ([...trimmed].length > MAX_GROUP_NAME) return `ชื่อกลุ่มยาวได้ไม่เกิน ${MAX_GROUP_NAME} ตัวอักษร`;
  const key = trimmed.toLocaleLowerCase();
  if (groups.some((g) => g.id !== except && g.name.trim().toLocaleLowerCase() === key)) return 'มีกลุ่มชื่อนี้อยู่แล้ว';
  return null;
}

function useCreateGroup(onCreated: (group: GroupSummary) => void) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (name: string) => call('create_group', { name: name.trim() }),
    onSuccess: (group) => {
      void qc.invalidateQueries({ queryKey: ['groups'] });
      onCreated(group);
    },
  });
}

function CreateGroupButton({
  groups,
  onCreated,
  label,
  variant,
  size,
}: {
  groups: GroupSummary[];
  onCreated: (group: GroupSummary) => void;
  label: string;
  variant: 'primary' | 'ghost';
  size?: 'sm';
}) {
  const [open, setOpen] = useState(false);
  const create = useCreateGroup((group) => {
    setOpen(false);
    toast.success(`สร้างกลุ่ม “${group.name}” แล้ว`);
    onCreated(group);
  });
  return (
    <>
      <Button
        variant={variant}
        size={size}
        icon={<Plus className="size-4" aria-hidden />}
        onClick={() => {
          create.reset();
          setOpen(true);
        }}
        data-testid="group-create"
      >
        {label}
      </Button>
      <GroupNameDialog key={String(open)} open={open} onOpenChange={setOpen} title="สร้างกลุ่ม" initial="" groups={groups} submitLabel="สร้างกลุ่ม" mutation={create} />
    </>
  );
}

/** ฟอร์มชื่อกลุ่ม (สร้าง/เปลี่ยนชื่อ): ข้อผิดพลาดอยู่ใต้ช่อง · Enter บันทึก · Esc ปิด · ผู้เรียกใส่ `key` ให้เริ่มใหม่ทุกครั้งที่เปิด */
function GroupNameDialog({
  open,
  onOpenChange,
  title,
  initial,
  groups,
  except,
  submitLabel,
  mutation,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  initial: string;
  groups: GroupSummary[];
  except?: Id;
  submitLabel: string;
  mutation: { mutate: (name: string) => void; isPending: boolean; error: unknown; reset: () => void };
}) {
  const [name, setName] = useState(initial);
  const [touched, setTouched] = useState(false);
  const problem = groupNameProblem(name, groups, except);
  const shown = touched ? (problem ?? (mutation.error ? errorMessage(mutation.error) : null)) : null;
  const change = (next: boolean) => {
    if (!mutation.isPending) onOpenChange(next);
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    setTouched(true);
    if (problem || mutation.isPending) return;
    if (name.trim() === initial.trim()) {
      onOpenChange(false);
      return;
    }
    mutation.mutate(name);
  };
  return (
    <Dialog
      open={open}
      onOpenChange={change}
      title={title}
      size="sm"
      dismissible={!mutation.isPending}
      footer={
        <>
          <Button variant="secondary" onClick={() => change(false)} disabled={mutation.isPending}>
            ยกเลิก
          </Button>
          <Button variant="primary" type="submit" form="group-name-form" busy={mutation.isPending} data-testid="group-name-save">
            {submitLabel}
          </Button>
        </>
      }
    >
      <form id="group-name-form" onSubmit={submit} noValidate>
        <label htmlFor="group-name" className="mb-1.5 block text-sm font-semibold text-ink">
          ชื่อกลุ่ม
        </label>
        <TextInput
          id="group-name"
          data-autofocus
          data-testid="group-name-input"
          value={name}
          maxLength={MAX_GROUP_NAME + 20}
          invalid={Boolean(shown)}
          aria-describedby="group-name-help"
          onChange={(e) => {
            setName(e.target.value);
            if (mutation.error) mutation.reset();
          }}
          placeholder="เช่น ทีมงาน · ผู้เข้าร่วม · ครอบครัว"
        />
        <p id="group-name-help" className={cn('mt-1.5 text-[13px]', shown ? 'text-danger' : 'text-muted')} role={shown ? 'alert' : undefined}>
          {shown ?? `ไม่เกิน ${MAX_GROUP_NAME} ตัวอักษร · ชื่อต้องไม่ซ้ำกับกลุ่มอื่น`}
        </p>
      </form>
    </Dialog>
  );
}

/** ข้อความผลของการเพิ่ม/นำออก: บอกครบว่าใครเปลี่ยน ใครเหมือนเดิม ใครไม่พบ */
function membershipToast(result: GroupMembersResult, add: boolean, names: Map<Id, string>, undo?: () => void) {
  const group = `“${result.group.name}”`;
  const nameList = (ids: Id[]) => {
    const shown = ids.slice(0, 3).map((id) => names.get(id) ?? 'ไม่ทราบชื่อ');
    return ids.length > 3 ? `${shown.join(', ')} และอีก ${formatCount(ids.length - 3)} คน` : shown.join(', ');
  };
  const parts: string[] = [];
  if (result.changed.length > 0) {
    parts.push(add ? `เพิ่ม ${nameList(result.changed)} เข้ากลุ่ม ${group} แล้ว` : `นำ ${nameList(result.changed)} ออกจากกลุ่ม ${group} แล้ว บุคคลและรูปยังอยู่ครบ`);
  }
  if (result.unchanged.length > 0) {
    parts.push(add ? `${formatCount(result.unchanged.length)} คนอยู่ในกลุ่มนี้อยู่แล้ว` : `${formatCount(result.unchanged.length)} คนไม่ได้อยู่ในกลุ่มนี้แล้ว`);
  }
  if (result.missing.length > 0) {
    parts.push(`ไม่พบ ${nameList(result.missing)} ในคลัง (อาจถูกรวมกับคนอื่นแล้ว)`);
  }
  const message = parts.join(' · ');
  // ค้างนานกว่าปกติ (4 วิ) ให้มีเวลากดเลิกทำ
  const options = undo && result.changed.length > 0 ? { duration: 8000, action: { label: 'เลิกทำ', onClick: undo } } : undefined;
  if (result.missing.length > 0) toast.warning(message, options);
  else if (result.changed.length === 0) toast.info(message);
  else toast.success(message, options);
}

function useMembership() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ groupId, personIds, add }: { groupId: Id; personIds: Id[]; add: boolean; names: Map<Id, string>; undoable?: boolean }) =>
      call(add ? 'add_group_members' : 'remove_group_members', { groupId, personIds }),
    onSuccess: (result, vars) => {
      invalidatePeopleData(qc);
      // นำออกพลาด = คืนกลับได้ทันที (เพิ่มกลับเฉพาะคนที่ถูกนำออกจริงในครั้งนี้)
      const undo = vars.undoable
        ? () =>
            call('add_group_members', { groupId: vars.groupId, personIds: result.changed })
              .then(() => {
                invalidatePeopleData(qc);
                toast.success(`คืน ${formatCount(result.changed.length)} คนเข้ากลุ่ม “${result.group.name}” แล้ว`);
              })
              .catch((error: unknown) => toast.error(errorMessage(error)))
        : undefined;
      membershipToast(result, vars.add, vars.names, undo);
    },
    onError: (error) => toast.error(errorMessage(error)),
  });
}

/** บุคคลในกลุ่มหนึ่ง (หรือมุมมอง "ยังไม่จัดกลุ่ม" เมื่อ group = null) + แถบเลือกหลายคน */
function MembersPane({
  group,
  groups,
  search,
  onDeleted,
}: {
  group: GroupSummary | null;
  groups: GroupSummary[];
  search: { text: string; onChange: (text: string) => void };
  onDeleted?: () => void;
}) {
  const [text, setText] = useTextParam(search.text, search.onChange);
  const term = useDeferredValue(text.trim());
  const [selected, setSelected] = useState<Set<Id>>(new Set());
  const [adding, setAdding] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const args = useMemo(() => {
    const out: { text?: string; groupId?: Id } = {};
    if (term) out.text = term;
    if (group) out.groupId = group.id;
    return out;
  }, [term, group]);
  const people = usePeople(args);
  // ทุกคนในกลุ่มรวมคนที่เก็บไว้ (นับให้ตรงเมื่อลบกลุ่ม: สมาชิกภาพของคนที่เก็บไว้ก็หายด้วย)
  const allMembers = usePeople({ groupId: group?.id ?? '', includeArchived: true }, Boolean(group));
  const archivedMembers = (allMembers.data ?? []).filter((p) => p.archived).length;
  const rows = useMemo(() => (people.data ?? []).filter((p) => group || p.groups.length === 0), [people.data, group]);
  const names = useMemo(() => {
    const map = new Map<Id, string>();
    for (const p of [...(allMembers.data ?? []), ...rows]) map.set(p.id, p.displayName);
    return map;
  }, [allMembers.data, rows]);
  // คนที่เลือกไว้แต่ไม่แสดงตามคำค้นตอนนี้ ยังอยู่ในการเลือก (การกระทำมีผลกับทุกคนที่เลือก — บอกจำนวนไว้บนแถบ)
  const visibleIds = new Set(rows.map((p) => p.id));
  const hidden = [...selected].filter((id) => !visibleIds.has(id)).length;
  const allVisibleSelected = rows.length > 0 && rows.every((p) => selected.has(p.id));
  const someVisibleSelected = rows.some((p) => selected.has(p.id));
  const membership = useMembership();
  const qc = useQueryClient();
  const rename = useMutation({
    mutationFn: (name: string) => call('rename_group', { groupId: group?.id ?? '', name: name.trim() }),
    onSuccess: (updated) => {
      invalidatePeopleData(qc);
      setRenaming(false);
      toast.success(`เปลี่ยนชื่อกลุ่มเป็น “${updated.name}” แล้ว`);
    },
  });
  const remove = useMutation({
    mutationFn: () => call('delete_group', { groupId: group?.id ?? '' }),
    onSuccess: () => {
      invalidatePeopleData(qc);
      setDeleting(false);
      toast.success(`ลบกลุ่ม “${group?.name ?? ''}” แล้ว บุคคลและรูปยังอยู่ครบ`);
      onDeleted?.();
    },
    onError: (error) => toast.error(errorMessage(error)),
  });

  const toggle = (id: Id, on: boolean) =>
    setSelected((current) => {
      const next = new Set(current);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });
  const toggleAll = (on: boolean) =>
    setSelected((current) => {
      const next = new Set(current);
      for (const p of rows) {
        if (on) next.add(p.id);
        else next.delete(p.id);
      }
      return next;
    });
  useSelectAll(() => toggleAll(true));
  const run = (groupId: Id, add: boolean, undoable = false) =>
    membership.mutate({ groupId, personIds: [...selected], add, names, undoable }, { onSuccess: () => setSelected(new Set()) });

  const title = group ? group.name : 'ยังไม่จัดกลุ่ม';
  const total = group ? group.memberCount : rows.length;
  const filtered = Boolean(term);

  return (
    <div data-testid="group-pane" data-group-id={group?.id ?? UNGROUPED}>
      <div className="mb-4 flex flex-wrap items-start gap-3">
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-xl font-bold text-ink" data-testid="group-title">
            {title}
          </h2>
          <p className="text-[13.5px] text-muted">
            {group
              ? `${formatCount(group.memberCount)} คน${archivedMembers > 0 ? ` · และคนที่เก็บไว้ ${formatCount(archivedMembers)} คน` : ''}`
              : 'คนที่ยังไม่อยู่ในกลุ่มใดเลย — เลือกแล้วเพิ่มเข้ากลุ่มได้'}
          </p>
        </div>
        {group && (
          <div className="flex flex-wrap items-center gap-2">
            <Button variant="primary" icon={<UserPlus className="size-[18px]" aria-hidden />} onClick={() => setAdding(true)} data-testid="group-add-people">
              เพิ่มบุคคลเข้ากลุ่ม
            </Button>
            {group.memberCount > 0 && (
              <Link
                to={groupSearchPath(group.id)}
                title="ค้นรูปที่มีคนในกลุ่มนี้คนใดคนหนึ่ง"
                className="inline-flex h-10 items-center gap-2 rounded-control border border-line-strong bg-surface px-4 text-sm font-semibold text-ink shadow-card hover:bg-sunken"
                data-testid="group-search-photos"
              >
                <Images className="size-4" aria-hidden /> ดูรูปของกลุ่มนี้
              </Link>
            )}
            <Button
              variant="secondary"
              icon={<Pencil className="size-4" aria-hidden />}
              onClick={() => {
                rename.reset();
                setRenaming(true);
              }}
              data-testid="group-rename"
            >
              เปลี่ยนชื่อ
            </Button>
            <Button variant="danger" icon={<Trash2 className="size-4" aria-hidden />} onClick={() => setDeleting(true)} data-testid="group-delete">
              ลบกลุ่ม
            </Button>
          </div>
        )}
      </div>

      {total > 0 && (
        <div className="mb-3 flex flex-wrap items-center gap-2.5">
          <div className="relative min-w-[220px] flex-1 sm:max-w-[340px]">
            <Search className="pointer-events-none absolute top-1/2 left-3 size-[18px] -translate-y-1/2 text-muted" aria-hidden />
            <TextInput
              type="search"
              data-testid="group-member-search"
              aria-label={group ? `ค้นชื่อในกลุ่ม ${group.name}` : 'ค้นชื่อในคนที่ยังไม่จัดกลุ่ม'}
              value={text}
              onChange={(e) => setText(e.target.value)}
              placeholder="ค้นชื่อ ชื่อเล่น หรือชื่ออื่น"
              className="pl-10"
            />
          </div>
          {rows.length > 0 && (
            <label className="flex h-10 cursor-pointer items-center gap-2 px-1 text-sm text-ink">
              <Checkbox
                checked={allVisibleSelected ? true : someVisibleSelected ? 'indeterminate' : false}
                onCheckedChange={(on) => toggleAll(on && !allVisibleSelected)}
                label={filtered ? 'เลือกทุกคนที่แสดง' : 'เลือกทั้งหมด'}
                testId="group-select-all"
              />
              {filtered ? 'เลือกทุกคนที่แสดง' : 'เลือกทั้งหมด'}
            </label>
          )}
        </div>
      )}

      {selected.size > 0 && (
        <div className="sticky top-[84px] z-10 mb-3 flex flex-wrap items-center gap-2 rounded-xl border border-brand-line bg-brand-soft px-3 py-2" data-testid="group-selection-bar">
          <span className="mr-1 text-sm font-semibold text-ink" data-testid="group-selection-count">
            เลือก {formatCount(selected.size)} คน
            {hidden > 0 && <span className="font-normal text-muted"> (ไม่แสดงตามคำค้น {formatCount(hidden)} คน)</span>}
          </span>
          <GroupChooser
            groups={groups.filter((g) => g.id !== group?.id)}
            allGroups={groups}
            busy={membership.isPending}
            label={group ? 'เพิ่มเข้ากลุ่มอื่น…' : 'เพิ่มเข้ากลุ่ม…'}
            onPick={(target) => run(target.id, true)}
          />
          {group && (
            <Button size="sm" variant="danger" icon={<UserMinus className="size-4" aria-hidden />} busy={membership.isPending} onClick={() => run(group.id, false, true)} data-testid="group-remove-selected">
              นำออกจากกลุ่มนี้
            </Button>
          )}
          <Button size="sm" variant="ghost" onClick={() => setSelected(new Set())} disabled={membership.isPending}>
            ยกเลิกการเลือก
          </Button>
        </div>
      )}

      {people.isPending ? (
        <LoadingBlock label="กำลังโหลดรายชื่อ…" />
      ) : people.isError ? (
        <ErrorState error={people.error} title="โหลดรายชื่อไม่สำเร็จ" onRetry={() => void people.refetch()} />
      ) : rows.length === 0 ? (
        filtered ? (
          <EmptyState compact icon={<SearchX aria-hidden />} title={`ไม่พบ “${term}” ใน${group ? 'กลุ่มนี้' : 'คนที่ยังไม่จัดกลุ่ม'}`} action={<Button onClick={() => setText('')}>ล้างคำค้น</Button>} />
        ) : group ? (
          <EmptyState
            compact
            icon={<Users aria-hidden />}
            title="กลุ่มนี้ยังไม่มีใคร"
            description="เพิ่มบุคคลที่ตั้งชื่อแล้วเข้ากลุ่มนี้ คนที่อยู่กลุ่มอื่นอยู่แล้วก็ยังอยู่กลุ่มเดิมด้วย"
            action={
              <Button variant="primary" icon={<UserPlus className="size-[18px]" aria-hidden />} onClick={() => setAdding(true)}>
                เพิ่มบุคคลเข้ากลุ่ม
              </Button>
            }
          />
        ) : (
          <EmptyState compact icon={<Check aria-hidden />} title="ทุกคนอยู่ในกลุ่มแล้ว" description="บุคคลที่ตั้งชื่อแล้วทุกคนอยู่ในกลุ่มอย่างน้อยหนึ่งกลุ่ม" />
        )
      ) : (
        <ul className="grid gap-1.5 [grid-template-columns:repeat(auto-fill,minmax(260px,1fr))]" data-testid="group-members">
          {rows.map((person) => (
            <MemberRow key={person.id} person={person} currentGroup={group?.id} checked={selected.has(person.id)} onToggle={(on) => toggle(person.id, on)} />
          ))}
        </ul>
      )}

      {group && (
        <>
          <AddMembersDialog key={String(adding)} open={adding} onOpenChange={setAdding} group={group} busy={membership.isPending} onAdd={(ids, picked) => membership.mutate({ groupId: group.id, personIds: ids, add: true, names: picked }, { onSuccess: () => setAdding(false) })} />
          <GroupNameDialog key={`${group.id}-${String(renaming)}`} open={renaming} onOpenChange={setRenaming} title="เปลี่ยนชื่อกลุ่ม" initial={group.name} groups={groups} except={group.id} submitLabel="บันทึกชื่อ" mutation={rename} />
          <ConfirmDialog
            open={deleting}
            onOpenChange={setDeleting}
            title={`ลบกลุ่ม “${group.name}”?`}
            description={
              (allMembers.data?.length ?? group.memberCount) > 0
                ? `สมาชิก ${formatCount(allMembers.data?.length ?? group.memberCount)} คน${archivedMembers > 0 ? ` (รวมคนที่เก็บไว้ ${formatCount(archivedMembers)} คน)` : ''} จะไม่อยู่ในกลุ่มนี้อีก — บุคคล ชื่อ ใบหน้า และรูปของทุกคนยังอยู่ตามเดิม รวมทั้งกลุ่มอื่นที่แต่ละคนอยู่`
                : 'กลุ่มนี้ไม่มีสมาชิก บุคคลและรูปไม่ได้รับผลกระทบ'
            }
            confirmLabel="ลบกลุ่ม"
            tone="danger"
            busy={remove.isPending}
            onConfirm={() => remove.mutate()}
          />
        </>
      )}
    </div>
  );
}

function MemberRow({ person, currentGroup, checked, onToggle }: { person: PersonSummary; currentGroup?: Id; checked: boolean; onToggle: (on: boolean) => void }) {
  const others = person.groups.filter((g) => g.id !== currentGroup);
  return (
    <li
      data-testid="group-member"
      data-person-id={person.id}
      className={cn('flex items-center gap-2.5 rounded-xl border px-2.5 py-2', checked ? 'border-brand-line bg-brand-soft' : 'border-transparent hover:bg-sunken')}
    >
      <Checkbox checked={checked} onCheckedChange={onToggle} label={`เลือก ${person.displayName}`} testId="group-member-check" />
      {/* คลิกที่แถว = เลือก/เอาออก (ช่องติ๊กคือทางของคีย์บอร์ดและ screen reader) */}
      <div onClick={() => onToggle(!checked)} className="flex min-w-0 flex-1 cursor-pointer items-center gap-2.5 select-none">
        <FaceAvatar asset={person.coverAsset} name={person.displayName} decorative className="size-10" />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm font-semibold text-ink">{person.displayName}</span>
          <span className="block truncate text-[12.5px] text-muted">
            {person.nickname ? `${person.nickname} · ` : ''}
            {formatCount(person.confirmedPhotoCount)} รูป
            {others.length > 0 ? ` · ${others.map((g) => g.name).join(', ')}` : ''}
          </span>
        </span>
      </div>
      <Link
        to={`/people/${person.id}`}
        aria-label={`เปิดหน้า ${person.displayName}`}
        title="เปิดหน้าบุคคล"
        className="inline-flex size-8 shrink-0 items-center justify-center rounded-lg text-muted hover:bg-surface hover:text-ink"
      >
        <ChevronRight className="size-[18px]" aria-hidden />
      </Link>
    </li>
  );
}

/** เลือกกลุ่มปลายทาง (พิมพ์ค้นได้) หรือสร้างกลุ่มใหม่จากคำที่พิมพ์ */
function GroupChooser({ groups, allGroups, busy, label, onPick }: { groups: GroupSummary[]; allGroups: GroupSummary[]; busy: boolean; label: string; onPick: (group: GroupSummary) => void }) {
  const [open, setOpen] = useState(false);
  const [text, setText] = useState('');
  const name = text.trim();
  const key = name.toLocaleLowerCase();
  const options = groups.filter((g) => !key || g.name.toLocaleLowerCase().replace(/\s+/g, '').includes(key.replace(/\s+/g, '')));
  const createProblem = name ? groupNameProblem(name, allGroups) : 'empty';
  const create = useCreateGroup((group) => {
    setOpen(false);
    setText('');
    onPick(group);
  });
  const close = (next: boolean) => {
    setOpen(next);
    if (!next) setText('');
  };
  return (
    <Popover open={open} onOpenChange={close}>
      <PopoverTrigger asChild>
        <Button size="sm" icon={<FolderPlus className="size-4" aria-hidden />} disabled={busy} data-testid="group-add-to">
          {label}
        </Button>
      </PopoverTrigger>
      <PopoverContent className="w-[300px]" aria-label="เลือกกลุ่มปลายทาง">
        <Command shouldFilter={false} label="เลือกกลุ่ม">
          <div className="flex items-center gap-2 border-b border-line px-3">
            <Search className="size-4 shrink-0 text-muted" aria-hidden />
            <Command.Input autoFocus value={text} onValueChange={setText} placeholder="พิมพ์ชื่อกลุ่ม" data-testid="group-chooser-input" className="h-11 min-w-0 flex-1 bg-transparent text-sm text-ink placeholder:text-faint focus:outline-none" />
            {create.isPending && <Spinner className="size-4" />}
          </div>
          <Command.List className="scroll-thin max-h-[260px] overflow-y-auto p-1.5">
            {options.length === 0 && !name && <p className="px-3 py-4 text-center text-[13.5px] text-muted">ยังไม่มีกลุ่มอื่น พิมพ์ชื่อเพื่อสร้างกลุ่มใหม่</p>}
            {options.length === 0 && name && createProblem && <p className="px-3 py-4 text-center text-[13.5px] text-muted">ไม่พบกลุ่ม “{name}”</p>}
            {options.map((group) => (
              <Command.Item
                key={group.id}
                value={group.id}
                onSelect={() => {
                  close(false);
                  onPick(group);
                }}
                data-testid="group-chooser-option"
                data-group-id={group.id}
                className="flex cursor-pointer items-center gap-2 rounded-lg px-2.5 py-2 text-sm data-[selected=true]:bg-selected"
              >
                <span className="min-w-0 flex-1 truncate font-semibold text-ink">{group.name}</span>
                <span className="text-[12.5px] text-muted tabular-nums">{formatCount(group.memberCount)} คน</span>
              </Command.Item>
            ))}
            {name && !createProblem && (
              <Command.Item
                value="__create__"
                disabled={create.isPending}
                onSelect={() => create.mutate(name, { onError: (error) => toast.error(errorMessage(error)) })}
                data-testid="group-chooser-create"
                className="mt-1 flex cursor-pointer items-center gap-2 rounded-lg border-t border-line px-2.5 py-2 text-sm data-[selected=true]:bg-selected"
              >
                <Plus className="size-4 text-action" aria-hidden />
                <span className="min-w-0 flex-1 truncate font-semibold text-action">สร้างกลุ่ม “{name}” แล้วเพิ่ม</span>
              </Command.Item>
            )}
          </Command.List>
        </Command>
      </PopoverContent>
    </Popover>
  );
}

/** เลือกหลายคนเข้ากลุ่ม: พิมพ์ค้น · ↑↓ + Enter เลือก/เอาออก · คนที่เลือกไว้ยังอยู่เมื่อเปลี่ยนคำค้น · ผู้เรียกใส่ `key` ให้เริ่มใหม่ทุกครั้งที่เปิด */
function AddMembersDialog({ open, onOpenChange, group, busy, onAdd }: { open: boolean; onOpenChange: (open: boolean) => void; group: GroupSummary; busy: boolean; onAdd: (ids: Id[], names: Map<Id, string>) => void }) {
  const [text, setText] = useState('');
  const term = useDeferredValue(text.trim());
  const [picked, setPicked] = useState<Map<Id, string>>(new Map());
  const people = usePeople(term ? { text: term } : {}, open);
  const candidates = (people.data ?? []).filter((p) => !p.groups.some((g) => g.id === group.id));
  const shown = candidates.slice(0, 200);
  const inGroup = (people.data ?? []).length - candidates.length;
  const change = (next: boolean) => {
    if (!busy) onOpenChange(next);
  };
  const toggle = (person: PersonSummary) =>
    setPicked((current) => {
      const next = new Map(current);
      if (next.has(person.id)) next.delete(person.id);
      else next.set(person.id, person.displayName);
      return next;
    });
  return (
    <Dialog
      open={open}
      onOpenChange={change}
      title={`เพิ่มบุคคลเข้ากลุ่ม “${group.name}”`}
      description="เลือกได้หลายคน คนที่อยู่กลุ่มอื่นอยู่แล้วก็ยังอยู่กลุ่มเดิมด้วย"
      size="md"
      dismissible={!busy}
      footer={
        <>
          {picked.size > 0 && (
            <Button variant="ghost" className="mr-auto" onClick={() => setPicked(new Map())} disabled={busy}>
              ล้างที่เลือก
            </Button>
          )}
          <Button variant="secondary" onClick={() => change(false)} disabled={busy}>
            ยกเลิก
          </Button>
          <Button variant="primary" disabled={picked.size === 0} busy={busy} onClick={() => onAdd([...picked.keys()], picked)} data-testid="add-members-save">
            {picked.size > 0 ? `เพิ่ม ${formatCount(picked.size)} คน` : 'เพิ่มเข้ากลุ่ม'}
          </Button>
        </>
      }
    >
      <Command shouldFilter={false} label="เลือกบุคคล" className="rounded-xl border border-line">
        <div className="flex items-center gap-2 border-b border-line px-3">
          <Search className="size-4 shrink-0 text-muted" aria-hidden />
          <Command.Input
            data-autofocus
            value={text}
            onValueChange={setText}
            placeholder="พิมพ์ชื่อ ชื่อเล่น หรือชื่ออื่น — Enter เพื่อเลือก"
            data-testid="add-members-input"
            className="h-11 min-w-0 flex-1 bg-transparent text-sm text-ink placeholder:text-faint focus:outline-none"
          />
          {people.isFetching && <Spinner className="size-4" />}
        </div>
        <Command.List className="scroll-thin max-h-[min(52vh,420px)] overflow-y-auto p-1.5">
          {people.isError && <ErrorState compact error={people.error} title="โหลดรายชื่อไม่สำเร็จ" onRetry={() => void people.refetch()} />}
          {people.isSuccess && candidates.length === 0 && (
            <p className="px-3 py-5 text-center text-[13.5px] text-muted">
              {term ? `ไม่พบ “${term}” ในคนที่ยังไม่อยู่ในกลุ่มนี้` : 'ทุกคนที่ตั้งชื่อแล้วอยู่ในกลุ่มนี้แล้ว'}
            </p>
          )}
          {shown.map((person) => {
            const on = picked.has(person.id);
            return (
              <Command.Item
                key={person.id}
                value={person.id}
                onSelect={() => toggle(person)}
                disabled={busy}
                data-testid="add-members-option"
                data-person-id={person.id}
                className="flex cursor-pointer items-center gap-3 rounded-lg px-2 py-1.5 data-[disabled=true]:opacity-50 data-[selected=true]:bg-selected"
              >
                <span className={cn('flex size-[22px] shrink-0 items-center justify-center rounded-md border-2', on ? 'border-action bg-action text-on-action' : 'border-line-strong bg-surface')} aria-hidden>
                  {on && <Check className="size-4" strokeWidth={3} />}
                </span>
                <FaceAvatar asset={person.coverAsset} name={person.displayName} decorative className="size-9" />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-semibold text-ink">
                    {person.displayName}
                    {on && <span className="sr-only"> (เลือกแล้ว)</span>}
                  </span>
                  <span className="block truncate text-[12.5px] text-muted">
                    {person.nickname ? `${person.nickname} · ` : ''}
                    {formatCount(person.confirmedPhotoCount)} รูป
                    {person.groups.length > 0 ? ` · ${person.groups.map((g) => g.name).join(', ')}` : ''}
                  </span>
                </span>
              </Command.Item>
            );
          })}
          {candidates.length > shown.length && <p className="px-3 py-2 text-center text-[13px] text-muted">แสดง {formatCount(shown.length)} คนแรก — พิมพ์ชื่อเพื่อค้นคนที่เหลือ</p>}
        </Command.List>
      </Command>
      <p className="mt-2 text-[13px] text-muted" aria-live="polite">
        {picked.size > 0 ? `เลือกแล้ว ${formatCount(picked.size)} คน` : 'ยังไม่ได้เลือก'}
        {inGroup > 0 ? ` · ไม่แสดง ${formatCount(inGroup)} คนที่อยู่ในกลุ่มนี้แล้ว` : ''}
      </p>
    </Dialog>
  );
}
