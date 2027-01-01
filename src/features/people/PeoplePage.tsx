import { useDeferredValue, useMemo, useState } from 'react';
import { ExportDialog } from '@/features/export/ExportDialog';
import { Link, useNavigate } from 'react-router';
import { DatabaseBackup, Pin, ScanFace, Search, SearchX, UserPlus, Users, UsersRound } from 'lucide-react';
import { Page, PageHeader, useDocumentTitle } from '@/app/PageLayout';
import { useTextParam, useViewParams } from '@/app/useViewParams';
import { Button } from '@/components/ui/Button';
import { EmptyState, ErrorState, LoadingBlock } from '@/components/ui/Feedback';
import { Select, TextInput } from '@/components/ui/Form';
import { cn } from '@/lib/cn';
import { formatCount } from '@/lib/format';
import { useGroups, usePeople, useSetupState } from '@/lib/queries';
import { useUi } from '@/stores/ui';
import { PeopleExportBar } from './PeopleExportBar';
import { PERSON_GRID, PersonCard } from './PersonCard';
import { PersonEditorDialog } from './PersonEditorDialog';
import { PersonQuickViewHost, useQuickView } from './PersonQuickView';
import { sortPeople, type PeopleSort } from './sortPeople';
import { useTogglePin } from './usePersonActions';

const VIEW = { always: ['sort'], kept: ['group', 'pinned', 'archived'], session: ['q'] } as const;

/** S08 — รายชื่อบุคคล: เฉพาะคนที่ตั้งชื่อแล้ว ไม่ปะปนกับใบหน้าที่ยังไม่ยืนยัน */
export function PeoplePage() {
  useDocumentTitle('บุคคล');
  const navigate = useNavigate();
  const [params, patch] = useViewParams('people', VIEW);
  const [text, setText] = useTextParam(params.get('q') ?? '', (q) => patch({ q }));
  const groups = useGroups();
  // กลุ่มที่จำไว้ถูกลบไปแล้ว = ไม่นับเป็นตัวกรอง
  const wantedGroup = params.get('group') ?? '';
  const groupId = groups.data && !groups.data.some((group) => group.id === wantedGroup) ? '' : wantedGroup;
  const pinnedOnly = params.get('pinned') === '1';
  const includeArchived = params.get('archived') === '1';
  const setIncludeArchived = (on: boolean) => patch({ archived: on ? '1' : null });
  const sort: PeopleSort = params.get('sort') === 'photos' ? 'photos' : 'name';
  const [creating, setCreating] = useState(false);
  const term = useDeferredValue(text.trim());
  const quickView = useQuickView();
  const togglePin = useTogglePin();

  const args = useMemo(() => {
    const out: { text?: string; includeArchived?: boolean; groupId?: string; pinnedOnly?: boolean } = {};
    if (term) out.text = term;
    if (includeArchived) out.includeArchived = true;
    if (groupId) out.groupId = groupId;
    if (pinnedOnly) out.pinnedOnly = true;
    return out;
  }, [term, includeArchived, groupId, pinnedOnly]);
  const people = usePeople(args);
  const everyone = usePeople({ includeArchived: true });
  const libraryEmpty = everyone.data?.length === 0;
  // รายชื่อจากรุ่น Python บนเครื่องนี้ที่ยังไม่ได้นำเข้า: เป็นทางที่เร็วที่สุดเมื่อคลังยังไม่มีบุคคล
  const legacyPending = useSetupState().data?.legacyPending ?? 0;
  const openSetup = useUi((s) => s.setSetupOpen);
  const filtered = Boolean(term || groupId || pinnedOnly);
  const sorted = useMemo(() => sortPeople(people.data ?? [], sort), [people.data, sort]);
  // เลือกหลายคนเพื่อส่งออกแยกโฟลเดอร์ตามบุคคล: นับเฉพาะคนที่ยังแสดงอยู่ตามตัวกรอง (เปลี่ยนตัวกรองแล้วคนที่หายไปไม่ถูกส่งออกโดยไม่เห็น)
  const [selectedIds, setSelectedIds] = useState<ReadonlySet<string>>(new Set());
  const [exporting, setExporting] = useState<{ personIds: string[]; count: number } | null>(null);
  const selected = useMemo(() => sorted.filter((p) => selectedIds.has(p.id)), [sorted, selectedIds]);
  const selectedPhotos = selected.reduce((sum, p) => sum + p.confirmedPhotoCount + p.aiPhotoCount, 0);
  const toggleSelected = (id: string) =>
    setSelectedIds((current) => {
      const next = new Set(current);
      if (!next.delete(id)) next.add(id);
      return next;
    });

  const clearFilters = () => {
    setText('');
    patch({ q: null, group: null, pinned: null });
  };

  return (
    <Page aside={<PersonQuickViewHost personId={quickView.personId} onClose={quickView.close} restoreFocus={quickView.restoreFocus} />}>
      <PageHeader
        title="บุคคล"
        subtitle="คนที่ตั้งชื่อแล้ว จำนวนรูปรวมรูปที่ AI จัดให้ (เลขหลังรูปประกาย) ซึ่งยังไม่มีคนตรวจ"
        actions={
          <>
            {!libraryEmpty && (
              <Link
                to={groupId ? `/people/groups?group=${groupId}` : '/people/groups'}
                data-testid="people-groups"
                aria-label="จัดกลุ่ม"
                title="จัดกลุ่ม"
                className="inline-flex h-10 items-center gap-2 rounded-control border border-line-strong bg-surface px-3 text-sm font-semibold text-ink shadow-card hover:bg-sunken @[1000px]/header:px-4"
              >
                <UsersRound className="size-[18px]" aria-hidden />
                {/* แถบบนแคบ (หน้าต่างเล็กสุดของแอป) เหลือแต่ไอคอน ให้ชื่อหน้าและปุ่มอยู่แถวเดียว */}
                <span className="hidden @[1000px]/header:inline">จัดกลุ่ม</span>
              </Link>
            )}
            <Button icon={<UserPlus className="size-[18px]" aria-hidden />} onClick={() => setCreating(true)} data-testid="people-add">
              เพิ่มบุคคล
            </Button>
          </>
        }
      />

      {!libraryEmpty && (
        <div className="mb-4 flex flex-wrap items-center gap-2.5">
          <div className="relative min-w-[220px] flex-1 sm:max-w-[360px]">
            <Search className="pointer-events-none absolute top-1/2 left-3 size-[18px] -translate-y-1/2 text-muted" aria-hidden />
            <TextInput data-page-search data-testid="people-search" type="search" aria-label="ค้นชื่อบุคคล" value={text} onChange={(e) => setText(e.target.value)} placeholder="ค้นชื่อ ชื่อเล่น หรือชื่ออื่น" className="pl-10" />
          </div>
          {(groups.data?.length ?? 0) > 0 && (
            <Select value={groupId} onChange={(e) => patch({ group: e.target.value })} aria-label="กรองตามกลุ่ม">
              <option value="">ทุกกลุ่ม</option>
              {groups.data?.map((group) => (
                <option key={group.id} value={group.id}>
                  {group.name} ({formatCount(group.memberCount)})
                </option>
              ))}
            </Select>
          )}
          <button
            type="button"
            aria-pressed={pinnedOnly}
            onClick={() => patch({ pinned: pinnedOnly ? null : '1' })}
            data-testid="people-filter-pinned"
            className={cn(
              'inline-flex h-10 items-center gap-1.5 rounded-control border px-3.5 text-sm font-semibold',
              pinnedOnly ? 'border-brand-line bg-brand-soft text-action' : 'border-line-strong bg-surface text-ink hover:bg-sunken',
            )}
          >
            <Pin className="size-4" fill={pinnedOnly ? 'currentColor' : 'none'} aria-hidden /> ปักหมุด
          </button>
          <label className="flex h-10 cursor-pointer items-center gap-2 px-1 text-sm text-muted">
            <input type="checkbox" checked={includeArchived} onChange={(e) => setIncludeArchived(e.target.checked)} className="size-4 accent-[var(--action)]" />
            รวมคนที่เก็บไว้
          </label>
          <Select value={sort} onChange={(e) => patch({ sort: e.target.value === 'name' ? null : e.target.value })} aria-label="เรียงบุคคลตาม" className="ml-auto">
            <option value="name">เรียงตามชื่อ</option>
            <option value="photos">เรียงตามจำนวนรูป</option>
          </Select>
        </div>
      )}

      {people.isPending ? (
        <LoadingBlock label="กำลังโหลดรายชื่อบุคคล…" />
      ) : people.isError ? (
        <ErrorState error={people.error} title="โหลดรายชื่อบุคคลไม่สำเร็จ" onRetry={() => void people.refetch()} />
      ) : libraryEmpty ? (
        <EmptyState
          icon={<Users aria-hidden />}
          title="ยังไม่มีบุคคลที่ตั้งชื่อ"
          description="เปิดรูปในกิจกรรม กด “เพิ่มกรอบใบหน้า” แล้วบอกว่าเป็นใคร — หรือเพิ่มบุคคลไว้ก่อนแล้วค่อยเชื่อมกับรูปภายหลัง"
          action={
            <>
              {legacyPending > 0 && (
                <Button variant="primary" icon={<DatabaseBackup className="size-[18px]" aria-hidden />} onClick={() => openSetup(true)} data-testid="people-legacy">
                  นำรายชื่อจากรุ่นเดิม ({formatCount(legacyPending)} คน)
                </Button>
              )}
              <Link
                to="/events"
                className={cn(
                  'inline-flex h-10 items-center rounded-control px-4 text-sm font-semibold',
                  legacyPending > 0 ? 'border border-line-strong bg-surface text-ink shadow-card hover:bg-sunken' : 'bg-action text-on-action hover:bg-action-hover',
                )}
              >
                เปิดกิจกรรมเพื่อระบุใบหน้า
              </Link>
              <Button icon={<UserPlus className="size-[18px]" aria-hidden />} onClick={() => setCreating(true)}>
                เพิ่มบุคคลเอง
              </Button>
            </>
          }
        />
      ) : sorted.length === 0 ? (
        <EmptyState
          icon={<SearchX aria-hidden />}
          title="ไม่พบบุคคลตามตัวกรองนี้"
          description={[term ? `คำค้น “${term}”` : null, groupId ? 'กลุ่มที่เลือก' : null, pinnedOnly ? 'เฉพาะที่ปักหมุด' : null].filter(Boolean).join(' · ') || undefined}
          action={
            <>
              {filtered && <Button onClick={clearFilters}>ล้างตัวกรอง</Button>}
              {!includeArchived && <Button onClick={() => setIncludeArchived(true)}>รวมคนที่เก็บไว้</Button>}
            </>
          }
        />
      ) : (
        <>
          <p className="mb-2.5 text-sm text-muted">{formatCount(sorted.length)} คน</p>
          <ul className={PERSON_GRID} data-testid="people-grid">
            {sorted.map((person) => (
              <li key={person.id}>
                <PersonCard
                  person={person}
                  quickViewActive={quickView.personId === person.id}
                  onOpen={(p) => navigate(`/people/${p.id}`)}
                  onQuickView={quickView.toggle}
                  onTogglePin={(p) => togglePin.mutate(p)}
                  pinBusy={togglePin.isPending && togglePin.variables?.id === person.id}
                  selection={{ selected: selectedIds.has(person.id), anySelected: selected.length > 0, onToggle: () => toggleSelected(person.id) }}
                />
              </li>
            ))}
          </ul>
          <PeopleExportBar
            count={selected.length}
            photoCount={selectedPhotos}
            visibleCount={sorted.length}
            onSelectVisible={() => setSelectedIds(new Set(sorted.map((p) => p.id)))}
            onClear={() => setSelectedIds(new Set())}
            onExport={() => setExporting({ personIds: selected.map((p) => p.id), count: selectedPhotos })}
          />
        </>
      )}

      {!libraryEmpty && (
        <Link to="/review" className="mt-6 inline-flex items-center gap-2 text-sm font-semibold text-action hover:underline">
          <ScanFace className="size-4" aria-hidden /> ตั้งชื่อใบหน้าที่พบใหม่
        </Link>
      )}

      {exporting && (
        <ExportDialog open onOpenChange={(open) => !open && setExporting(null)} people={{ personIds: exporting.personIds }} count={exporting.count} />
      )}
      <PersonEditorDialog open={creating} onOpenChange={setCreating} onSaved={(person) => navigate(`/people/${person.id}`)} />
    </Page>
  );
}
