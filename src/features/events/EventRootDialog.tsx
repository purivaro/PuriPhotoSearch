import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { Check, ChevronRight, Folder, FolderSearch } from 'lucide-react';
import { useFolderChooser } from '@/app/FolderChooser';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { EmptyState, ErrorState, LoadingBlock } from '@/components/ui/Feedback';
import { Checkbox } from '@/components/ui/Form';
import { cn } from '@/lib/cn';
import { errorMessage, formatCount, middleEllipsis } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { EventRootFolder, EventRootYear } from '@/lib/ipc/types';
import { useEventRoot } from '@/lib/queries';
import { countNew, folderOn, initialSkipped, toggleFolder, toggleYear, yearOn, type Skipped } from './eventRootLogic';
import { useSyncNotices } from './useSourceSync';

/** เลือกหรือเปลี่ยนโฟลเดอร์กิจกรรม (DECISIONS ข้อ 103) — วาง `dialog` ไว้ในหน้าที่เรียก */
export function useEventRootDialog({ onSaved }: { onSaved?: () => void } = {}) {
  const choose = useFolderChooser();
  const [path, setPath] = useState<string | null>(null);
  const pick = async () => {
    const picked = await choose({ title: 'เลือกโฟลเดอร์กิจกรรม', hint: 'โฟลเดอร์ที่ข้างในแยกเป็นปี เช่น 2569 และ 2570' });
    if (picked) setPath(picked);
  };
  const dialog = path !== null && (
    <EventRootDialog
      key={path}
      path={path}
      onPick={() => void pick()}
      onClose={(saved) => {
        setPath(null);
        if (saved) onSaved?.();
      }}
    />
  );
  return { pick: () => void pick(), open: setPath, dialog };
}

function EventRootDialog({ path, onPick, onClose }: { path: string; onPick: () => void; onClose: (saved: boolean) => void }) {
  const qc = useQueryClient();
  const bound = useEventRoot();
  const announce = useSyncNotices();
  const preview = useQuery({
    queryKey: ['event-root-preview', path],
    queryFn: () => call('preview_event_root', { path }),
    staleTime: Infinity,
    gcTime: 0,
    refetchOnWindowFocus: false,
  });
  // null = ตามที่บันทึกไว้ ยังไม่ได้แตะ
  const [edited, setSkipped] = useState<Skipped | null>(null);
  const years = preview.data?.years ?? [];
  const skipped = edited ?? initialSkipped(years);
  const adding = countNew(years, skipped);
  const isBound = Boolean(preview.data && bound.data?.path === preview.data.path);

  const save = useMutation({
    mutationFn: (root: string) => call('set_event_root', { path: root, skipped: [...skipped] }),
    onSuccess: (result) => {
      void qc.invalidateQueries({ queryKey: ['events'] });
      if (result.added.length === 0) toast.success(isBound ? 'บันทึกแล้ว' : 'ผูกโฟลเดอร์กิจกรรมแล้ว');
      announce(result);
      onClose(true);
    },
    onError: (error) => toast.error(errorMessage(error)),
  });
  const clear = useMutation({
    mutationFn: () => call('clear_event_root', {}),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: ['events'] });
      toast.success('เลิกผูกแล้ว กิจกรรมในคลังอยู่ครบ');
      onClose(true);
    },
    onError: (error) => toast.error(errorMessage(error)),
  });
  const busy = save.isPending || clear.isPending;

  return (
    <Dialog
      open
      onOpenChange={(open) => !open && !busy && onClose(false)}
      title="โฟลเดอร์กิจกรรม"
      description="โฟลเดอร์งานใหม่ในโฟลเดอร์ปี เข้าคลังเองทุกครั้งที่เปิดแอป"
      size="lg"
      footer={
        preview.data && years.length > 0 ? (
          <>
            {isBound && (
              <Button variant="ghost" busy={clear.isPending} disabled={busy} onClick={() => clear.mutate()} className="mr-auto" data-testid="event-root-clear">
                เลิกผูก
              </Button>
            )}
            <p className="text-sm text-muted" data-testid="event-root-count">
              {adding > 0 ? `จะเพิ่ม ${formatCount(adding)} กิจกรรม` : 'ไม่มีกิจกรรมใหม่'}
            </p>
            <Button variant="primary" busy={save.isPending} disabled={busy} onClick={() => preview.data && save.mutate(preview.data.path)} data-testid="event-root-save">
              {isBound ? 'บันทึก' : 'ผูกโฟลเดอร์นี้'}
            </Button>
          </>
        ) : undefined
      }
    >
      <div className="mb-3 flex items-center gap-3 rounded-control border border-line bg-sunken px-3 py-2">
        <Folder className="size-[18px] shrink-0 text-muted" aria-hidden />
        <p className="min-w-0 flex-1 truncate text-sm font-semibold text-ink" title={preview.data?.path ?? path} data-testid="event-root-path">
          {middleEllipsis(preview.data?.path ?? path, 72)}
        </p>
        <Button size="sm" disabled={busy} onClick={onPick} data-testid="event-root-change">
          เปลี่ยน
        </Button>
      </div>
      {preview.isPending ? (
        <LoadingBlock label="กำลังดูโฟลเดอร์…" />
      ) : preview.isError ? (
        <ErrorState compact error={preview.error} title="เปิดโฟลเดอร์ไม่ได้" onRetry={() => void preview.refetch()} />
      ) : years.length === 0 ? (
        <EmptyState
          compact
          icon={<FolderSearch aria-hidden />}
          title="ไม่พบโฟลเดอร์ปีข้างใน"
          description="เลือกโฟลเดอร์ที่ข้างในมีโฟลเดอร์ชื่อปี เช่น 2570"
          action={
            <Button onClick={onPick} data-testid="event-root-empty-pick">
              เลือกโฟลเดอร์อื่น
            </Button>
          }
        />
      ) : (
        <YearList years={years} skipped={skipped} onChange={setSkipped} />
      )}
    </Dialog>
  );
}

const STATE_TEXT = { in_library: 'อยู่ในคลังแล้ว', removed: 'นำออกไว้', new: '', no_photos: '' } as const satisfies Record<EventRootFolder['state'], string>;

function YearList({ years, skipped, onChange }: { years: EventRootYear[]; skipped: Skipped; onChange: (next: Skipped) => void }) {
  // ปีล่าสุดอยู่บนและกางไว้ให้ — ปีอื่นเปิดดูได้
  const sorted = [...years].sort((a, b) => b.name.localeCompare(a.name));
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set(sorted.slice(0, 1).map((year) => year.name)));
  const toggleOpen = (name: string) => {
    const next = new Set(open);
    if (!next.delete(name)) next.add(name);
    setOpen(next);
  };
  return (
    <ul className="divide-y divide-line rounded-card border border-line" data-testid="event-root-years">
      {sorted.map((year) => {
        const expanded = open.has(year.name);
        const fresh = year.folders.filter((folder) => folder.state === 'new').length;
        return (
          <li key={year.name} data-testid="event-root-year" data-year={year.name}>
            <div className="flex h-12 items-center gap-3 px-3">
              <Checkbox checked={yearOn(year, skipped)} onCheckedChange={(on) => onChange(toggleYear(year, on, skipped))} label={`ปี ${year.name}`} />
              <button type="button" aria-expanded={expanded} onClick={() => toggleOpen(year.name)} className="flex h-full min-w-0 flex-1 items-center gap-2 text-left">
                <span className="text-[15px] font-bold text-ink">{year.name}</span>
                <span className="min-w-0 flex-1 truncate text-sm text-muted">
                  {formatCount(year.folders.length)} โฟลเดอร์{fresh > 0 ? ` · ใหม่ ${formatCount(fresh)}` : ''}
                </span>
                <ChevronRight className={cn('size-[18px] shrink-0 text-muted transition-transform', expanded && 'rotate-90')} aria-hidden />
              </button>
            </div>
            {expanded && year.folders.length > 0 && (
              <ul className="pb-2">
                {year.folders.map((folder) => (
                  <FolderRow key={folder.key} folder={folder} on={folderOn(year, folder, skipped)} onToggle={(on) => onChange(toggleFolder(year, folder, on, skipped))} />
                ))}
              </ul>
            )}
          </li>
        );
      })}
    </ul>
  );
}

function FolderRow({ folder, on, onToggle }: { folder: EventRootFolder; on: boolean; onToggle: (on: boolean) => void }) {
  const isNew = folder.state === 'new';
  const unsupported = folder.unsupported > 0 && folder.state !== 'removed' ? `ยังเปิดไม่ได้ ${formatCount(folder.unsupported)} ไฟล์` : '';
  const empty = folder.state === 'no_photos' && (folder.raws > 0 ? 'มีแต่ RAW' : !unsupported && 'ไม่มีรูป');
  return (
    <li className="flex h-9 items-center gap-3 pr-3 pl-9" data-testid="event-root-folder" data-state={folder.state}>
      {isNew ? (
        <Checkbox checked={on} onCheckedChange={onToggle} label={folder.name} />
      ) : (
        <span className="flex size-5 shrink-0 items-center justify-center text-muted">{folder.state === 'in_library' && <Check className="size-4" aria-hidden />}</span>
      )}
      <span className={cn('min-w-0 flex-1 truncate text-sm', isNew && on ? 'text-ink' : 'text-muted')} title={folder.name}>
        {folder.name}
      </span>
      <span className="shrink-0 text-[13px] text-muted tabular-nums">
        {[STATE_TEXT[folder.state], empty, folder.photos > 0 && `${formatCount(folder.photos)} รูป`, unsupported].filter(Boolean).join(' · ')}
      </span>
    </li>
  );
}
