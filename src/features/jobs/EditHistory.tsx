import { useState } from 'react';
import { useInfiniteQuery, useMutation, useQueryClient } from '@tanstack/react-query';
import { Link } from 'react-router';
import { toast } from 'sonner';
import { ArrowRightLeft, CircleCheck, FolderSync, History, Merge, ScanFace, Undo2, UserCheck, UserX } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { ConfirmDialog } from '@/components/ui/Dialog';
import { EmptyState, ErrorState, LoadingBlock, StatusBadge } from '@/components/ui/Feedback';
import { errorMessage, formatCount, formatInstant } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { Id, OperationEntry } from '@/lib/ipc/types';
import { invalidatePeopleData, qk } from '@/lib/queries';
import { operationTitle, undoPrompt } from './operationText';

const PAGE_SIZE = 50;

function kindIcon(kind: string) {
  switch (kind) {
    case 'merge_persons':
      return Merge;
    case 'split_faces':
      return ArrowRightLeft;
    case 'undo_operation':
      return Undo2;
    case 'assign_faces':
    case 'create_manual_face':
    case 'restore_suggestions':
      return UserCheck;
    case 'unassign_faces':
    case 'reject_suggestions':
      return UserX;
    case 'ignore_faces':
      return ScanFace;
    case 'relink':
      return FolderSync;
    default:
      return History;
  }
}

/** S19 แท็บ "การแก้ข้อมูล": สิ่งที่แก้กับใบหน้าและบุคคล ใหม่ไปเก่า — ย้อนการย้ายใบหน้าและการรวมบุคคลได้จากที่นี่ (DECISIONS ข้อ 59) */
export function EditHistory() {
  const qc = useQueryClient();
  const [undoableOnly, setUndoableOnly] = useState(false);
  // รายการที่ถามค้างไว้แม้หน้าต่างปิดแล้ว ให้ข้อความไม่หายระหว่างหน้าต่างเลื่อนปิด
  const [asking, setAsking] = useState<OperationEntry | null>(null);
  const [confirming, setConfirming] = useState(false);
  const history = useInfiniteQuery({
    queryKey: qk.operations(undoableOnly),
    queryFn: ({ pageParam }) => call('list_operations', { limit: PAGE_SIZE, undoableOnly, ...(pageParam ? { before: pageParam } : {}) }),
    initialPageParam: null as Id | null,
    getNextPageParam: (last) => last.nextBefore,
    // การแก้ทุกชนิดเพิ่มรายการที่นี่ (ยืนยันใบหน้า แจ้งว่าไม่ใช่ ฯลฯ): กลับมาที่แท็บต้องเห็นของล่าสุดเสมอ
    staleTime: 0,
  });
  const undo = useMutation({
    mutationFn: (entry: OperationEntry) => call('undo_operation', { operationId: entry.id }),
    onSuccess: (result, entry) => {
      invalidatePeopleData(qc);
      setConfirming(false);
      const created = result.removedPerson ? entry.others[0]?.name : null;
      toast.success(
        entry.kind === 'merge_persons'
          ? `แยก ${formatCount(result.restoredPeople)} คนกลับออกจาก ${entry.person?.name ?? 'บุคคลนี้'} แล้ว`
          : `คืน ${formatCount(result.restored)} ใบหน้าให้ ${entry.person?.name ?? 'บุคคลเดิม'} แล้ว${created ? ` · นำ ${created} ออกจากรายชื่อ` : ''}`,
      );
    },
    // ย้อนไม่ได้เพราะข้อมูลถูกแก้ต่อ: รายการอาจเปลี่ยนสถานะไปแล้ว โหลดใหม่ให้ตรง
    onError: () => invalidatePeopleData(qc),
  });
  const ask = (entry: OperationEntry) => {
    undo.reset();
    setAsking(entry);
    setConfirming(true);
  };

  const items = (history.data?.pages ?? []).flatMap((page) => page.items);
  const prompt = asking ? undoPrompt(asking) : null;

  return (
    <div data-testid="edit-history">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-x-6 gap-y-2">
        <p className="max-w-[720px] text-[13.5px] text-muted">
          เรียงจากใหม่ไปเก่า · การเปลี่ยนชื่อ กลุ่ม หมุด และการเก็บออกจากรายชื่อยังไม่อยู่ในรายการนี้
        </p>
        <label className="flex h-10 cursor-pointer items-center gap-2 px-1 text-sm text-muted">
          <input type="checkbox" checked={undoableOnly} onChange={(e) => setUndoableOnly(e.target.checked)} className="size-4 accent-[var(--action)]" data-testid="edit-history-undoable" />
          เฉพาะรายการที่ย้อนได้
        </label>
      </div>

      {history.isPending ? (
        <LoadingBlock label="กำลังโหลดรายการแก้ข้อมูล…" />
      ) : history.isError && items.length === 0 ? (
        <ErrorState error={history.error} title="โหลดรายการแก้ข้อมูลไม่สำเร็จ" onRetry={() => void history.refetch()} />
      ) : items.length === 0 ? (
        undoableOnly ? (
          <EmptyState icon={<Undo2 aria-hidden />} title="ไม่มีรายการที่ย้อนได้" description="การย้ายใบหน้าและการรวมบุคคลที่ยังไม่ได้ย้อนจะอยู่ที่นี่ เอาเครื่องหมายออกเพื่อดูการแก้ทั้งหมด" />
        ) : (
          <EmptyState icon={<History aria-hidden />} title="ยังไม่มีการแก้ข้อมูล" description="เมื่อยืนยันใบหน้า แจ้งว่าไม่ใช่ ย้ายใบหน้า หรือรวมบุคคล รายการจะอยู่ที่นี่ การย้ายใบหน้าและการรวมบุคคลย้อนได้จากรายการ" />
        )
      ) : (
        <>
          <ul className="space-y-2.5" data-testid="edit-history-list">
            {items.map((entry) => (
              <EditRow key={entry.id} entry={entry} onUndo={() => ask(entry)} />
            ))}
          </ul>
          {history.isError && (
            <div className="mt-3">
              <ErrorState compact error={history.error} title="โหลดรายการล่าสุดไม่สำเร็จ รายการที่เห็นอาจไม่ครบหรือไม่ใช่ปัจจุบัน" onRetry={() => void (history.isFetchNextPageError ? history.fetchNextPage() : history.refetch())} />
            </div>
          )}
          {history.hasNextPage && (
            <div className="mt-4 flex justify-center">
              <Button busy={history.isFetchingNextPage} onClick={() => void history.fetchNextPage()} data-testid="edit-history-more">
                แสดงรายการที่เก่ากว่า
              </Button>
            </div>
          )}
        </>
      )}

      <ConfirmDialog
        open={confirming && prompt !== null}
        onOpenChange={(open) => !open && !undo.isPending && setConfirming(false)}
        title={prompt?.title ?? ''}
        description={
          <>
            <ul className="list-disc space-y-1.5 pl-5">
              {prompt?.effects.map((line) => (
                <li key={line}>{line}</li>
              ))}
            </ul>
            {undo.isError && (
              <p role="alert" className="mt-3 font-semibold text-danger" data-testid="edit-history-refused">
                ย้อนไม่ได้: {errorMessage(undo.error)} — ไม่มีอะไรถูกเปลี่ยน
              </p>
            )}
          </>
        }
        confirmLabel={prompt?.confirmLabel ?? 'ย้อน'}
        busy={undo.isPending}
        onConfirm={() => asking && undo.mutate(asking)}
      />
    </div>
  );
}

function EditRow({ entry, onUndo }: { entry: OperationEntry; onUndo: () => void }) {
  const Icon = kindIcon(entry.kind);
  // เปิดหน้าบุคคลได้เมื่อคนนั้นยังอยู่: คนหลักก่อน แล้วคนที่เกี่ยวข้อง (เช่นคนที่เพิ่งแยกกลับมา)
  const people = [entry.person, ...entry.others, entry.original?.person ?? null, ...(entry.original?.others ?? [])].filter(
    (p, i, all): p is NonNullable<typeof p> => p !== null && p.exists && p.name !== null && all.findIndex((q) => q?.id === p.id) === i,
  );
  return (
    <li data-testid="edit-row" data-operation-id={entry.id} data-kind={entry.kind} data-undo={entry.undo} className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-card border border-line bg-surface px-5 py-3.5 shadow-card">
      <span className="flex size-9 shrink-0 items-center justify-center rounded-xl bg-sunken text-muted">
        <Icon className="size-[18px]" aria-hidden />
      </span>
      <div className="min-w-[240px] flex-1">
        <p className="text-[15px] font-semibold text-ink" data-testid="edit-row-title">
          {operationTitle(entry)}
        </p>
        <p className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-[13px] text-muted">
          <span>{formatInstant(entry.createdAt) ?? '—'}</span>
          {people.map((p) => (
            <Link key={p.id} to={`/people/${p.id}`} className="rounded font-semibold text-action underline-offset-2 hover:underline">
              เปิด {p.name}
            </Link>
          ))}
        </p>
      </div>
      <div className="flex shrink-0 items-center gap-2">
        {entry.undo === 'undone' && (
          <StatusBadge icon={<CircleCheck aria-hidden />}>ย้อนแล้ว</StatusBadge>
        )}
        {entry.undo === 'unavailable' && (
          <span className="max-w-[280px] text-right text-[13px] text-muted" data-testid="edit-row-unavailable">
            {entry.kind === 'merge_persons' ? 'รวมก่อนรุ่นที่ย้อนได้ จึงย้อนจากที่นี่ไม่ได้' : 'บุคคลในรายการนี้ไม่อยู่ในรายชื่อแล้ว จึงย้อนไม่ได้'}
          </span>
        )}
        {entry.undo === 'available' && (
          <Button size="sm" variant="outline" icon={<Undo2 className="size-4" aria-hidden />} onClick={onUndo} data-testid="edit-row-undo">
            ย้อน
          </Button>
        )}
      </div>
    </li>
  );
}
