import { useEffect, useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { ChevronDown, FileUp, Info, SlidersHorizontal, Star, Undo2, WandSparkles } from 'lucide-react';
import { Button, IconButton } from '@/components/ui/Button';
import { ConfirmDialog, Dialog } from '@/components/ui/Dialog';
import { EmptyState, ErrorState, LoadingBlock } from '@/components/ui/Feedback';
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from '@/components/ui/Overlay';
import { jobResultText } from '@/features/jobs/jobText';
import { AUTO_EDIT_UNDO_EFFECTS, autoEditUndone } from '@/features/jobs/operationText';
import { errorMessage, formatCount } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { AutoEditStatus, Id, JobSnapshot } from '@/lib/ipc/types';
import { isJobActive, qk } from '@/lib/queries';
import { AUTO_EDIT_KEY, PRESETS_KEY, useImportPreset, usePresets } from './EditPresets';
import { PresetChoices } from './PresetChoices';

const statusKey = (eventId: Id) => [...AUTO_EDIT_KEY, eventId] as const;

/** ข้อความบนปุ่ม */
function buttonLabel(job: JobSnapshot | null): string {
  if (!job) return 'แต่งให้เลย';
  if (job.state === 'paused' || job.state === 'blocked') return 'แต่งต่อ';
  if (job.state !== 'running') return 'รอแต่ง…';
  const { done, failed, skipped, total } = job.counts;
  return `กำลังแต่ง ${formatCount(done + failed + skipped)}/${formatCount(total)}`;
}

/**
 * “แต่งให้เลย” (DECISIONS ข้อ 79): คลิกเดียวแต่งทุกรูปที่ยังไม่ได้แต่งของกิจกรรมด้วย preset ตัวโปรด + แสงตามใบหน้าของแต่ละรูป
 * ครั้งแรกที่ยังไม่มีตัวโปรดถามว่าใช้ preset ไหน · เปลี่ยน preset และเลิกทำทั้งชุดอยู่ในเมนูข้างปุ่ม
 */
export function AutoEditButton({ eventId }: { eventId: Id }) {
  const qc = useQueryClient();
  const [choosing, setChoosing] = useState<'start' | 'change' | null>(null);
  const [undoing, setUndoing] = useState<AutoEditStatus['last']>(null);
  const [confirmUndo, setConfirmUndo] = useState(false);
  const status = useQuery({
    queryKey: statusKey(eventId),
    queryFn: () => call('get_auto_edit_status', { eventId }),
    refetchInterval: (q) => (q.state.data?.job && isJobActive(q.state.data.job) ? 1000 : false),
  });
  const s = status.data;
  const job = s?.job && (isJobActive(s.job) || s.job.state === 'paused') ? s.job : null;
  const working = job !== null && isJobActive(job) && job.state !== 'blocked';

  const refresh = () => {
    for (const key of [['photos'], ['photo'], ['operations'], ['jobs']]) void qc.invalidateQueries({ queryKey: key });
  };

  const undo = useMutation({
    mutationFn: (operationId: Id) => call('undo_operation', { operationId }),
    onSuccess: (result) => toast.success(autoEditUndone(result)),
    onError: (e) => toast.error(errorMessage(e)),
    onSettled: () => {
      setConfirmUndo(false);
      refresh();
    },
  });

  // งานที่รอบอกผลเมื่อจบ (สั่งเองที่นี่ หรือเห็นว่ากำลังทำอยู่ตอนเปิดหน้า)
  const watched = useRef<Id | null>(null);
  const start = useMutation({
    mutationFn: () => call('start_auto_edit', { eventId }),
    onSuccess: (started) => {
      if (started) watched.current = started.id;
      else toast.info('ไม่มีรูปที่ต้องแต่งเพิ่ม', { description: '“แต่งให้เลย” แต่งเฉพาะรูปที่ยังไม่ได้แต่งและเปิดไฟล์ได้' });
      void qc.invalidateQueries({ queryKey: statusKey(eventId) });
      void qc.invalidateQueries({ queryKey: qk.jobsActive });
    },
    onError: (e) => toast.error(errorMessage(e)),
  });

  // งานจบลง = บอกผลครั้งเดียว พร้อมปุ่มเลิกทำ
  const undoNow = undo.mutate;
  useEffect(() => {
    if (!s?.job) return;
    if (isJobActive(s.job) || s.job.state === 'paused') {
      watched.current = s.job.id;
      return;
    }
    if (watched.current !== s.job.id) return;
    watched.current = null;
    void qc.invalidateQueries({ queryKey: ['photos'] });
    void qc.invalidateQueries({ queryKey: ['photo'] });
    void qc.invalidateQueries({ queryKey: ['operations'] });
    const { job: ended, last } = s;
    const message = jobResultText(ended);
    if (ended.state === 'failed') toast.error(message);
    else if (ended.state === 'cancelled') toast.info(message);
    else {
      const options = {
        duration: 12000,
        description: ended.counts.done > 0 ? 'ไฟล์ต้นฉบับไม่ถูกแตะ · เลิกทำภายหลังได้จากเมนูข้างปุ่ม “แต่งให้เลย”' : undefined,
        action: ended.counts.done > 0 && last ? { label: 'เลิกทำ', onClick: () => undoNow(last.operationId) } : undefined,
      };
      if (ended.counts.failed > 0) toast.warning(message, options);
      else toast.success(message, options);
    }
  }, [s, qc, undoNow]);

  const hint = !s?.preset
    ? 'เลือก preset ที่ชอบครั้งเดียว แล้วแต่งทั้งงานด้วยคลิกเดียว'
    : s.unedited === 0
      ? 'ไม่มีรูปที่ต้องแต่งเพิ่ม'
      : `ใช้ “${s.preset.name}” และปรับแสงตามใบหน้าของแต่ละรูป กับ ${formatCount(s.unedited)} รูปที่ยังไม่ได้แต่ง`;

  return (
    <div className="flex items-center" role="group" aria-label="แต่งให้เลย">
      <Button
        variant="outline"
        icon={<WandSparkles className="size-4" aria-hidden />}
        className="rounded-r-none border-r-0 tabular-nums"
        busy={working || start.isPending}
        disabled={!s}
        title={job ? undefined : hint}
        onClick={() => (s?.preset || job ? start.mutate() : setChoosing('start'))}
        data-testid="auto-edit"
        data-state={job?.state ?? 'idle'}
      >
        {buttonLabel(job)}
      </Button>
      <Menu>
        <MenuTrigger asChild>
          <IconButton label="ตัวเลือกของแต่งให้เลย" className="rounded-l-none border border-action/60 bg-surface text-action hover:bg-brand-soft" disabled={!s} data-testid="auto-edit-menu">
            <ChevronDown className="size-4" aria-hidden />
          </IconButton>
        </MenuTrigger>
        <MenuContent>
          <p className="max-w-[300px] px-2.5 pt-1.5 pb-2 text-[13px] text-muted">
            {s?.preset ? (
              <>
                ใช้ preset <span className="font-semibold text-ink">{s.preset.name}</span>
              </>
            ) : (
              'ยังไม่ได้เลือก preset'
            )}
          </p>
          <MenuItem icon={<SlidersHorizontal />} disabled={job !== null} onSelect={() => setChoosing('change')} data-testid="auto-edit-change">
            {s?.preset ? 'เปลี่ยน preset…' : 'เลือก preset…'}
          </MenuItem>
          {s?.last && (
            <>
              <MenuSeparator />
              <MenuItem
                icon={<Undo2 />}
                disabled={job !== null}
                onSelect={() => {
                  setUndoing(s.last);
                  setConfirmUndo(true);
                }}
                data-testid="auto-edit-undo"
              >
                เลิกทำ {formatCount(s.last.edited)} รูป…
              </MenuItem>
            </>
          )}
        </MenuContent>
      </Menu>

      <FavoritePresetDialog
        mode={choosing}
        current={s?.preset?.id ?? null}
        count={s?.unedited ?? 0}
        onClose={() => setChoosing(null)}
        onSaved={(mode) => {
          setChoosing(null);
          void qc.invalidateQueries({ queryKey: statusKey(eventId) });
          if (mode === 'start') start.mutate();
        }}
      />
      <ConfirmDialog
        open={confirmUndo}
        onOpenChange={(open) => !open && !undo.isPending && setConfirmUndo(false)}
        title={`เลิกทำการแต่ง ${formatCount(undoing?.edited ?? 0)} รูปด้วย “${undoing?.presetName ?? ''}”?`}
        description={
          <ul className="list-disc space-y-1.5 pl-5">
            {AUTO_EDIT_UNDO_EFFECTS.map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
        }
        confirmLabel="เลิกทำ"
        busy={undo.isPending}
        onConfirm={() => undoing && undo.mutate(undoing.operationId)}
      />
    </div>
  );
}

/** เลือก preset ตัวโปรดของ “แต่งให้เลย” — start = เลือกแล้วแต่งต่อทันที · change = เปลี่ยนอย่างเดียว */
function FavoritePresetDialog({
  mode,
  current,
  count,
  onClose,
  onSaved,
}: {
  mode: 'start' | 'change' | null;
  current: Id | null;
  count: number;
  onClose: () => void;
  onSaved: (mode: 'start' | 'change') => void;
}) {
  const qc = useQueryClient();
  const presets = usePresets();
  const list = presets.data ?? [];
  const [picked, setPicked] = useState<Id | null>(null);
  // ข้อความค้างไว้ระหว่างหน้าต่างเลื่อนปิด
  const [shown, setShown] = useState<'start' | 'change'>('start');
  useEffect(() => {
    if (!mode) return;
    setShown(mode);
    setPicked(current);
    // preset อาจเพิ่มหรือลบจากที่อื่นหลังเปิดหน้ากิจกรรม
    void qc.invalidateQueries({ queryKey: PRESETS_KEY });
  }, [mode, current, qc]);
  const chosen = list.find((p) => p.id === picked)?.id ?? null;

  const importer = useImportPreset((preset) => setPicked(preset.id));
  const save = useMutation({
    mutationFn: (id: Id) => call('set_favorite_preset', { id }),
    onSuccess: (saved) => {
      qc.setQueryData(PRESETS_KEY, saved);
      onSaved(shown);
    },
    onError: (e) => toast.error(errorMessage(e)),
  });

  return (
    <Dialog
      open={mode !== null}
      onOpenChange={(open) => !open && onClose()}
      title="เลือก preset ที่ชอบ"
      description="ปุ่ม “แต่งให้เลย” ใช้ตัวนี้กับทุกกิจกรรม เปลี่ยนเมื่อไรก็ได้"
      dismissible={!save.isPending}
      footer={
        <>
          <Button className="mr-auto" icon={<FileUp className="size-4" aria-hidden />} busy={importer.isPending} onClick={() => void importer.start()} data-testid="auto-edit-import">
            นำเข้า .xmp
          </Button>
          <Button onClick={onClose} disabled={save.isPending}>
            ยกเลิก
          </Button>
          <Button
            variant="primary"
            icon={shown === 'start' ? <WandSparkles className="size-4" aria-hidden /> : <Star className="size-4" aria-hidden />}
            disabled={!chosen}
            busy={save.isPending}
            onClick={() => chosen && save.mutate(chosen)}
            data-testid="auto-edit-confirm"
          >
            {shown === 'start' && count > 0 ? `แต่ง ${formatCount(count)} รูป` : 'ใช้ตัวนี้'}
          </Button>
        </>
      }
    >
      {presets.isPending ? (
        <LoadingBlock />
      ) : presets.isError ? (
        <ErrorState compact error={presets.error} onRetry={() => void presets.refetch()} />
      ) : list.length === 0 ? (
        <EmptyState
          compact
          icon={<SlidersHorizontal aria-hidden />}
          title="ยังไม่มี preset"
          description="กด “นำเข้า .xmp” เพื่อใช้ preset จาก Lightroom หรือเปิดรูปหนึ่ง แต่งให้ถูกใจ แล้วบันทึกที่แท็บ Preset"
        />
      ) : (
        <div className="space-y-3" data-testid="auto-edit-presets">
          <PresetChoices presets={list} chosen={chosen} onChoose={setPicked} testId="auto-edit-option" />
          <p className="flex items-start gap-1.5 text-[13px] text-muted">
            <Info className="mt-0.5 size-4 shrink-0" aria-hidden />
            แอปใช้ค่าของ preset แล้วปรับแสงตามใบหน้าของแต่ละรูป และลดความอุ่นของรูปกลางแดดเมื่อกล้องบอกว่าอุ่นเกิน · ข้ามรูปที่แต่งไว้แล้ว · เลิกทำทั้งชุดได้ ไฟล์ต้นฉบับไม่ถูกแตะ
          </p>
        </div>
      )}
    </Dialog>
  );
}
