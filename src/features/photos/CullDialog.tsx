import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { Ban, Check, Columns2, Download, Eye, Flag, Sparkles, Trash2 } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { ConfirmDialog, Dialog } from '@/components/ui/Dialog';
import { ErrorState, InlineNotice, LoadingBlock, ProgressBar, Spinner } from '@/components/ui/Feedback';
import { Select, Tabs } from '@/components/ui/Form';
import { cn } from '@/lib/cn';
import { errorMessage, formatCount } from '@/lib/format';
import { assetUrl, call } from '@/lib/ipc/client';
import { CullCompare } from './CullCompare';
import { grouped, setIndex, setsOf, toggled, withChanges } from './cullLogic';
import type { CullPreview, CullStatus, Id } from '@/lib/ipc/types';
import { isJobActive, qk } from '@/lib/queries';
import { useRemembered } from '@/lib/useRemembered';
import { NO_CULL_DRAFT, useCullDraft } from '@/stores/cullDraft';
import { useSettings, type CullView } from '@/stores/settings';

/** ระดับการคัด 1–5 (DECISIONS ข้อ 37) — ค่าตั้งต้น 2 เก็บใกล้กับที่หลวงพี่คัดเองที่สุด */
export const CULL_LEVELS = [
  { level: 1, label: 'เบามาก', hint: 'ไม่เอาเฉพาะรูปที่แทบเหมือนกันและรูปที่เบลอชัด ๆ' },
  { level: 2, label: 'เบา', hint: 'ช่วงที่กดถ่ายต่อกันเก็บใบที่ดีที่สุด' },
  { level: 3, label: 'ปานกลาง', hint: 'รวมรูปที่คล้ายกันในไม่กี่วินาทีเป็นช่วงเดียว' },
  { level: 4, label: 'เข้ม', hint: 'รูปฉากเดียวกันในช่วงนาทีเดียวกันเก็บใบเดียว' },
  { level: 5, label: 'เข้มมาก', hint: 'เก็บน้อยที่สุด เฉพาะรูปเด่นของแต่ละฉาก' },
] as const;
export const DEFAULT_CULL_LEVEL = 2;

const MAX_GROUPS = 24;

interface CullDialogProps {
  eventId: Id;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** หลังใช้ผล: ให้หน้ากิจกรรมกรองดูรูปที่เลือกไว้ได้ */
  onShowPicked?: () => void;
}

export function CullDialog({ eventId, open, onOpenChange, onShowPicked }: CullDialogProps) {
  const qc = useQueryClient();
  const [level, setLevel] = useRemembered<number>('cull.level', DEFAULT_CULL_LEVEL, (v) => CULL_LEVELS.some((l) => l.level === v));
  // รูปที่กดเปลี่ยนเองในหน้าต่างนี้ — อยู่ข้ามการเลื่อนระดับและการปิดหน้าต่าง บันทึกเป็นการคัดของผู้ใช้เมื่อกดใช้ผล
  const { changes, at } = useCullDraft((st) => st.drafts[eventId]) ?? NO_CULL_DRAFT;
  const updateDraft = useCullDraft((st) => st.update);
  const [confirmClear, setConfirmClear] = useState(false);
  const status = useQuery({
    queryKey: ['cull-status', eventId],
    queryFn: () => call('get_cull_status', { eventId }),
    enabled: open,
    refetchInterval: (q) => {
      if (q.state.data?.job && isJobActive(q.state.data.job)) return 800;
      return q.state.data?.eyes.state === 'installing' ? 1500 : false;
    },
  });
  const measuring = Boolean(status.data?.job && isJobActive(status.data.job));

  // เปิดหน้าต่างนี้ = อยากให้คัด: สั่งดูรูปที่ยังไม่ได้ดู (ครั้งเดียวต่อการเปิด) · `run.at` = เวลาที่สั่ง — สถานะที่อ่านก่อนเวลานั้นยังไม่รู้ว่ามีงาน
  // จึงยังไม่แสดงผลการคัด (ไม่ให้ผลที่ยังวัดไม่ครบโผล่ขึ้นมาแวบหนึ่ง)
  const [run, setRun] = useState<{ at: number; job: boolean } | null>(null);
  // ตัวดูตาเพิ่งดาวน์โหลดเสร็จระหว่างที่หน้าต่างเปิดอยู่ = สั่งอีกครั้ง (รูปที่มีใบหน้ายังไม่ได้ดูตา)
  const asked = useRef<'no' | 'without-eyes' | 'with-eyes'>('no');
  const analyze = useMutation({
    mutationFn: () => call('start_cull_analysis', { eventId }),
    onSuccess: (job) => {
      setRun({ at: Date.now(), job: job !== null });
      void qc.invalidateQueries({ queryKey: ['cull-status', eventId] });
      void qc.invalidateQueries({ queryKey: qk.jobsActive });
    },
    onError: (e) => toast.error(errorMessage(e)),
  });
  useEffect(() => {
    if (!open) {
      asked.current = 'no';
      setRun(null);
      return;
    }
    const s = status.data;
    const ask = s?.eyes.state === 'ready' ? 'with-eyes' : 'without-eyes';
    if (s && asked.current !== ask && !s.job && s.measured < s.total) {
      asked.current = ask;
      analyze.mutate();
    }
  }, [open, status.data, analyze]);
  const settled = Boolean(
    status.data && (status.data.measured >= status.data.total || (run && (!run.job || status.dataUpdatedAt > run.at))),
  );
  const ready = Boolean(status.data && status.data.total > 0 && !measuring && !analyze.isPending && settled);

  const preview = useQuery({
    queryKey: ['cull-preview', eventId, level, status.data?.measured, status.data?.eyes.state, run?.at],
    queryFn: () => call('preview_cull', { eventId, level }),
    enabled: open && ready,
    placeholderData: (prev) => prev,
  });

  const apply = useMutation({
    mutationFn: () => {
      const ids = (keep: boolean) => [...changes].filter(([, k]) => k === keep).map(([id]) => id);
      return call('apply_cull', { eventId, level, keep: ids(true), drop: ids(false) });
    },
    onSuccess: (r) => {
      void qc.invalidateQueries({ queryKey: ['photos'] });
      void qc.invalidateQueries({ queryKey: ['photo'] });
      void qc.invalidateQueries({ queryKey: ['cull-status', eventId] });
      useCullDraft.getState().clear(eventId);
      onOpenChange(false);
      toast.success(`คัดแล้ว: เลือกไว้ ${formatCount(r.picked)} รูป · ไม่เอา ${formatCount(r.rejected)} รูป`, {
        description: 'รูปที่ไม่เอายังอยู่ครบ ไฟล์ไม่ถูกลบ · กด P / X / U ในตัวดูภาพเพื่อเปลี่ยนเองได้',
        action: onShowPicked ? { label: 'ดูรูปที่เลือก', onClick: onShowPicked } : undefined,
      });
    },
    onError: (e) => toast.error(errorMessage(e)),
  });
  const clear = useMutation({
    mutationFn: () => call('clear_ai_picks', { eventId }),
    onSuccess: (r) => {
      void qc.invalidateQueries({ queryKey: ['photos'] });
      void qc.invalidateQueries({ queryKey: ['photo'] });
      void qc.invalidateQueries({ queryKey: ['cull-status', eventId] });
      setConfirmClear(false);
      toast.success(`ล้างการคัดของ AI แล้ว ${formatCount(r.cleared)} รูป — การคัดที่ทำเองอยู่ครบ`);
    },
    onError: (e) => toast.error(errorMessage(e)),
  });

  const installEyes = useMutation({
    mutationFn: () => call('install_subject_model', { eyes: true }),
    onSettled: () => void qc.invalidateQueries({ queryKey: ['cull-status', eventId] }),
    onError: (e) => toast.error(errorMessage(e)),
  });

  const s = status.data;
  const p = preview.data;
  const view = useSettings((st) => st.cullView);
  // รูปใหญ่ใช้พื้นที่ทั้งหน้าต่าง — เฉพาะเมื่อมีผลให้ดูแล้ว
  const wide = view === 'compare' && ready && Boolean(p);
  return (
    <>
      <Dialog
        open={open}
        onOpenChange={onOpenChange}
        size={wide ? 'full' : 'xl'}
        title="AI ช่วยคัดภาพ"
        description={wide ? undefined : "ดูความคมและหารูปที่ถ่ายซ้ำในงานนี้ แล้วเลือกรูปที่ดีที่สุดของแต่ละช่วงให้ — ทำในเครื่อง ไม่ส่งรูปออกไปไหน รูปที่คัดเองแล้วไม่ถูกแตะ และไม่มีไฟล์ถูกลบหรือย้าย"}
        footer={
          <>
            {s && s.aiFlagged > 0 && (
              <Button
                variant="ghost"
                className="mr-auto"
                icon={<Trash2 className="size-4" aria-hidden />}
                onClick={() => setConfirmClear(true)}
                data-testid="cull-clear"
              >
                ล้างการคัดของ AI ({formatCount(s.aiFlagged)})
              </Button>
            )}
            <Button onClick={() => onOpenChange(false)}>{measuring ? 'ปิด (ทำต่อเบื้องหลัง)' : 'ปิด'}</Button>
            <Button
              variant="primary"
              icon={<Sparkles className="size-4" aria-hidden />}
              disabled={!ready || !p || p.decisions.length === 0}
              busy={apply.isPending}
              onClick={() => apply.mutate()}
              data-testid="cull-apply"
            >
              ใช้ผลการคัดนี้
            </Button>
          </>
        }
      >
        {status.isError ? (
          <ErrorState title="อ่านสถานะของงานนี้ไม่ได้" error={status.error} onRetry={() => void status.refetch()} compact />
        ) : !s ? (
          <LoadingBlock label="กำลังเตรียม…" />
        ) : s.total === 0 ? (
          <InlineNotice tone="warn">ยังไม่มีรูปที่เปิดได้ในงานนี้ (ไฟล์อาจย้ายไปแล้ว) จึงยังคัดไม่ได้</InlineNotice>
        ) : measuring && s.job ? (
          <div className="flex flex-col gap-3 py-6" data-testid="cull-measuring">
            <p className="text-[15px] font-semibold text-ink">กำลังดูความคมและหารูปที่ถ่ายซ้ำ…</p>
            <ProgressBar
              value={s.job.counts.done + s.job.counts.failed}
              max={s.job.counts.total}
              label="ความคืบหน้าการดูรูป"
            />
            <p className="text-sm text-muted">
              ดูแล้ว {formatCount(s.job.counts.done + s.job.counts.failed)} จาก {formatCount(s.job.counts.total)} รูป · ปิดหน้าต่างนี้ได้ งานทำต่อเบื้องหลัง
              แล้วกลับมากด “AI ช่วยคัด” อีกครั้งเมื่อเสร็จ
            </p>
          </div>
        ) : !ready ? (
          <LoadingBlock label="กำลังเริ่มดูรูปของงานนี้…" />
        ) : !p ? (
          preview.isError ? (
            <ErrorState title="คิดผลการคัดไม่สำเร็จ" error={preview.error} onRetry={() => void preview.refetch()} compact />
          ) : (
            <LoadingBlock label="กำลังคิดผลการคัด…" />
          )
        ) : (
          <CullResult
            notice={<EyesNotice status={s} busy={installEyes.isPending} onInstall={() => installEyes.mutate()} />}
            preview={p}
            level={level}
            onLevel={setLevel}
            userFlagged={s.userFlagged}
            changes={changes}
            onToggle={(id, keep) => updateDraft(eventId, { changes: toggled(useCullDraft.getState().drafts[eventId]?.changes ?? NO_CULL_DRAFT.changes, id, keep) })}
            onResetChanges={() => updateDraft(eventId, { changes: NO_CULL_DRAFT.changes })}
            at={at}
            onAt={(id) => updateDraft(eventId, { at: id })}
          />
        )}
      </Dialog>
      <ConfirmDialog
        open={confirmClear}
        onOpenChange={setConfirmClear}
        title="ล้างการคัดของ AI ในงานนี้?"
        description={`รูป ${formatCount(s?.aiFlagged ?? 0)} รูปที่ AI เลือกไว้หรือไม่เอาจะกลับเป็น “ยังไม่คัด” · รูปที่คัดเองอยู่ครบ`}
        confirmLabel="ล้างการคัดของ AI"
        cancelLabel="ไม่ล้าง"
        busy={clear.isPending}
        onConfirm={() => clear.mutate()}
      />
    </>
  );
}

/** ตัวดูตายังไม่พร้อม: ชวนดาวน์โหลด / กำลังดาวน์โหลด / โหลดไม่ได้ — งานที่ไม่มีใบหน้าไม่ต้องถาม */
function EyesNotice({ status, busy, onInstall }: { status: CullStatus; busy: boolean; onInstall: () => void }) {
  const { eyes } = status;
  if (status.withFaces === 0 || eyes.state === 'ready' || eyes.state === 'unsupported') return null;
  if (eyes.state === 'installing') {
    return (
      <InlineNotice icon={<Spinner />}>
        <span data-testid="cull-eyes-installing">กำลังดาวน์โหลดตัวดูตา ({formatCount(eyes.downloadSizeMb)} MB) — เสร็จแล้วจะดูตาของรูปในงานนี้ให้เอง</span>
      </InlineNotice>
    );
  }
  if (eyes.state === 'failed') return <InlineNotice tone="warn">{eyes.reason} — คัดได้ตามปกติ แต่ยังไม่ดูตาหลับ</InlineNotice>;
  return (
    <InlineNotice
      tone="brand"
      icon={<Eye aria-hidden />}
      action={
        <Button size="sm" icon={<Download className="size-4" aria-hidden />} busy={busy} onClick={onInstall} data-testid="cull-eyes-install">
          ดาวน์โหลด
        </Button>
      }
    >
      <p className="font-semibold">เลี่ยงรูปที่ตาหลับ</p>
      <p className="text-[13px] text-muted">
        ในช่วงที่กดถ่ายต่อกัน AI จะเลือกใบที่ลืมตา · ดาวน์โหลดตัวดูตาครั้งเดียว {formatCount(eyes.downloadSizeMb)} MB · {eyes.licenseNote}
      </p>
    </InlineNotice>
  );
}

interface CullResultProps {
  notice: ReactNode;
  preview: CullPreview;
  level: number;
  onLevel: (l: number) => void;
  userFlagged: number;
  changes: ReadonlyMap<Id, boolean>;
  /** `keep` = สถานะที่ AI เสนอไว้ของรูปที่กด */
  onToggle: (id: Id, keep: boolean) => void;
  onResetChanges: () => void;
  /** รูปในชุดที่ดูอยู่ในมุมมองเทียบ จำด้วยรูป ไม่ใช่ลำดับ: เลื่อนระดับแล้วชุดเปลี่ยนจำนวน ยังอยู่ที่รูปเดิม */
  at: Id | null;
  onAt: (id: Id) => void;
}

function CullResult({ notice, preview, level, onLevel, userFlagged, changes, onToggle, onResetChanges, at, onAt }: CullResultProps) {
  const [shown, setShown] = useState(MAX_GROUPS);
  const view = useSettings((st) => st.cullView);
  const setView = useSettings((st) => st.setCullView);
  const counts = preview.levels.find((l) => l.level === preview.level);
  const total = preview.decisions.length;
  // ตัวเลขสรุปรวมที่กดเปลี่ยนเอง · เลขบนปุ่มระดับเป็นของ AI ล้วน
  const { keep, changed } = useMemo(() => withChanges(preview.decisions, changes), [preview.decisions, changes]);
  const rejected = total - keep;
  const { groups, blurry } = useMemo(() => grouped(preview.decisions), [preview.decisions]);
  const sets = useMemo(() => setsOf({ groups, blurry }), [groups, blurry]);
  const last = useRef(0);
  const levelByPointer = useRef(false);
  const index = setIndex(sets, at, last.current);
  useEffect(() => {
    last.current = index;
  }, [index]);
  const current = CULL_LEVELS.find((l) => l.level === level);

  const tabs = (
    <Tabs<CullView>
      variant="pill"
      label="มุมมอง"
      testId="cull-view"
      value={view}
      onChange={setView}
      items={[
        { value: 'overview', label: 'ภาพรวม' },
        { value: 'compare', label: 'เทียบรูปใหญ่' },
      ]}
    />
  );
  const summary = (
    <div className="flex flex-wrap items-center gap-x-5 gap-y-1.5 rounded-xl bg-sunken px-4 py-3 text-[14px]" data-testid="cull-summary" aria-live="polite">
      <span className="inline-flex items-center gap-1.5 font-semibold text-ink">
        <Flag className="size-4 text-ok" fill="currentColor" aria-hidden />
        เก็บ {formatCount(keep)} รูป
      </span>
      <span className="inline-flex items-center gap-1.5 text-ink">
        <Ban className="size-4" aria-hidden />
        ไม่เอา {formatCount(rejected)} รูป
        <span className="text-muted">
          (AI: ซ้ำ {formatCount(counts?.duplicates ?? 0)}
          {counts && counts.eyesShut > 0 ? ` · ตาหลับ ${formatCount(counts.eyesShut)}` : ''} · เบลอ {formatCount(counts?.blurry ?? 0)})
        </span>
      </span>
      {changed > 0 && (
        <span className="text-action" data-testid="cull-changed">
          เปลี่ยนเอง {formatCount(changed)} รูป{' '}
          <button type="button" onClick={onResetChanges} className="ml-1 rounded font-semibold underline underline-offset-2 hover:no-underline" data-testid="cull-changed-reset">
            คืนตาม AI
          </button>
        </span>
      )}
      {userFlagged > 0 && <span className="text-muted">รูปที่คัดเองแล้ว {formatCount(userFlagged)} รูป AI ไม่แตะ</span>}
      {preview.unmeasured > 0 && <span className="text-warn">ยังดูไม่ได้ {formatCount(preview.unmeasured)} รูป (ไม่ถูกคัด)</span>}
    </div>
  );
  const nothing = total > 0 && sets.length === 0 && (
    <InlineNotice tone="info">ไม่พบรูปซ้ำหรือรูปที่เบลอในระดับนี้ — AI จะเลือกไว้ทุกรูปที่ยังไม่ได้คัด ลองเลื่อนไปทาง “เข้ม” ถ้าอยากได้รูปน้อยลง</InlineNotice>
  );

  if (view === 'compare') {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          {tabs}
          <label className="flex items-center gap-2 text-sm font-semibold text-ink">
            ระดับการคัด
            <span className="w-52">
              <Select
                value={level}
                onPointerDown={() => (levelByPointer.current = true)}
                onKeyDown={() => (levelByPointer.current = false)}
                onChange={(e) => {
                  onLevel(Number(e.target.value));
                  // เลือกด้วยเมาส์แล้วคืนแป้นลูกศรให้การเปลี่ยนชุด · เลือกด้วยแป้นพิมพ์ยังอยู่ที่ช่องนี้
                  if (levelByPointer.current) e.target.blur();
                }}
                data-testid="cull-level-select"
              >
                {CULL_LEVELS.map((l) => (
                  <option key={l.level} value={l.level}>
                    {l.label} (เก็บ {formatCount(preview.levels.find((x) => x.level === l.level)?.keep ?? 0)})
                  </option>
                ))}
              </Select>
            </span>
          </label>
          <div className="ml-auto">{summary}</div>
        </div>
        {notice}
        {nothing}
        {sets.length > 0 && <CullCompare sets={sets} filenames={preview.filenames} index={index} onGo={onAt} changes={changes} onToggle={onToggle} />}
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-5">
      {notice}
      <div className="self-start">{tabs}</div>
      <fieldset>
        <legend className="mb-2 text-sm font-semibold text-ink">ระดับการคัด</legend>
        <div role="radiogroup" aria-label="ระดับการคัด" className="grid grid-cols-5 gap-1.5" data-testid="cull-levels">
          {CULL_LEVELS.map((l) => {
            const c = preview.levels.find((x) => x.level === l.level);
            const active = l.level === level;
            return (
              <button
                key={l.level}
                type="button"
                role="radio"
                aria-checked={active}
                onClick={() => onLevel(l.level)}
                onKeyDown={(e) => {
                  if (e.key === 'ArrowRight' || e.key === 'ArrowDown') onLevel(Math.min(5, level + 1));
                  if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') onLevel(Math.max(1, level - 1));
                }}
                tabIndex={active ? 0 : -1}
                data-testid={`cull-level-${l.level}`}
                className={cn(
                  'flex flex-col items-center gap-0.5 rounded-xl border px-2 py-2.5 text-center transition-colors',
                  active ? 'border-action bg-brand-soft text-action' : 'border-line bg-surface text-ink hover:bg-sunken',
                )}
              >
                <span className="text-[14px] font-bold">{l.label}</span>
                <span className={cn('text-[12.5px]', active ? 'text-action' : 'text-muted')}>เก็บ {formatCount(c?.keep ?? 0)}</span>
              </button>
            );
          })}
        </div>
        <div className="mt-1.5 flex justify-between text-[12px] text-muted" aria-hidden>
          <span>ได้รูปมาก</span>
          <span>ได้รูปน้อย</span>
        </div>
        {current && <p className="mt-1 text-[13px] text-muted">{current.hint}</p>}
      </fieldset>

      {summary}

      {groups.length > 0 && (
        <section>
          <h3 className="text-sm font-semibold text-ink">รูปที่ถ่ายซ้ำ — เก็บใบที่มีเครื่องหมายถูก</h3>
          <p className="mb-2 text-[13px] text-muted">กดที่รูปเพื่อเปลี่ยนได้ เก็บหลายใบก็ได้</p>
          <ul className="flex flex-col gap-2" data-testid="cull-groups">
            {groups.slice(0, shown).map((g) => (
              <li key={g.keep} className="flex items-center gap-1.5 overflow-x-auto scroll-thin pb-1">
                <Thumb id={g.keep} ai changes={changes} onToggle={onToggle} />
                {g.others.map((o) => (
                  <Thumb key={o.id} id={o.id} ai={false} eyesShut={o.eyesShut} changes={changes} onToggle={onToggle} />
                ))}
                <Button
                  size="sm"
                  variant="ghost"
                  className="shrink-0"
                  icon={<Columns2 className="size-4" aria-hidden />}
                  onClick={() => {
                    onAt(g.keep);
                    setView('compare');
                  }}
                  data-testid="cull-group-compare"
                >
                  ดูใหญ่
                </Button>
              </li>
            ))}
          </ul>
          {groups.length > shown && (
            <Button className="mt-2" onClick={() => setShown((n) => n + MAX_GROUPS)} data-testid="cull-more">
              ดูอีก {formatCount(Math.min(MAX_GROUPS, groups.length - shown))} ช่วง (เหลือ {formatCount(groups.length - shown)})
            </Button>
          )}
        </section>
      )}
      {blurry.length > 0 && (
        <section>
          <h3 className="mb-2 text-sm font-semibold text-ink">รูปที่เบลอกว่ารูปอื่นในงานนี้มาก</h3>
          <div className="flex flex-wrap gap-1.5" data-testid="cull-blurry">
            {blurry.map((id) => (
              <Thumb key={id} id={id} ai={false} changes={changes} onToggle={onToggle} />
            ))}
          </div>
        </section>
      )}
      {nothing}
    </div>
  );
}

interface ThumbProps {
  id: Id;
  /** AI เสนอให้เก็บ */
  ai: boolean;
  /** AI ไม่เอาเพราะมีคนตาหลับ */
  eyesShut?: boolean;
  changes: ReadonlyMap<Id, boolean>;
  onToggle: (id: Id, keep: boolean) => void;
}

function Thumb({ id, ai, eyesShut, changes, onToggle }: ThumbProps) {
  const keep = changes.get(id) ?? ai;
  return (
    <button
      type="button"
      aria-pressed={keep}
      aria-label={`${keep ? 'เก็บรูปนี้' : 'ไม่เอารูปนี้'}${eyesShut ? ' (มีคนตาหลับ)' : ''}`}
      title={keep ? 'กดเพื่อไม่เอารูปนี้' : 'กดเพื่อเก็บรูปนี้'}
      onClick={() => onToggle(id, ai)}
      className={cn(
        'group relative h-[164px] min-w-[100px] shrink-0 overflow-hidden rounded-lg border-2 bg-sunken focus-visible:outline-2 focus-visible:outline-offset-[-4px] focus-visible:outline-action',
        keep ? 'border-ok' : 'border-transparent',
      )}
      data-testid={keep ? 'cull-keep' : 'cull-drop'}
      data-photo-id={id}
    >
      <img
        src={assetUrl('thumb', id)}
        alt=""
        loading="lazy"
        className={cn('h-full w-auto max-w-none transition-opacity', !keep && 'opacity-75 group-hover:opacity-100')}
      />
      <span
        className={cn(
          'absolute top-1 left-1 inline-flex size-6 items-center justify-center rounded-full text-white',
          keep ? 'bg-ok' : 'bg-black/65',
        )}
        aria-hidden
      >
        {keep ? <Check className="size-4" /> : <Ban className="size-3.5" />}
      </span>
      {eyesShut && (
        <span className="absolute bottom-1 left-1 rounded-md bg-black/70 px-1.5 py-0.5 text-[11.5px] font-semibold text-white" data-testid="cull-eyes-shut">
          ตาหลับ
        </span>
      )}
      {changes.has(id) && (
        <span className="absolute right-1 bottom-1 rounded-md bg-black/70 px-1.5 py-0.5 text-[11.5px] font-semibold text-white">เปลี่ยนเอง</span>
      )}
    </button>
  );
}
