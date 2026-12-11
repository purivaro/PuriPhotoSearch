import { useMemo, useRef, useState } from 'react';
import { keepPreviousData, useMutation, useQuery, useQueryClient, type QueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { ArrowRightLeft, Check, Sparkles, TriangleAlert, UserRoundSearch } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { ErrorState, InlineNotice, LoadingBlock } from '@/components/ui/Feedback';
import { cn } from '@/lib/cn';
import { errorMessage, formatCount, isErrorCode, newRequestId } from '@/lib/format';
import { assetUrl, call } from '@/lib/ipc/client';
import type { Id, PersonRef, PersonSummary, SplitDestination, SplitResult } from '@/lib/ipc/types';
import { invalidatePeopleData } from '@/lib/queries';
import { FaceAvatar } from './FaceAvatar';
import { PersonPicker } from './PersonPicker';

/** รูปที่ย้ายได้ต่อครั้ง (ตรงกับฝั่ง Rust) */
export const SPLIT_MAX_PHOTOS = 500;

type Choice = { kind: 'person'; person: PersonSummary } | { kind: 'newPerson'; name: string } | { kind: 'unnamed' };

interface SplitFacesDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** บุคคลที่ใบหน้าเหล่านี้ถูกจัดให้ผิด */
  person: PersonRef;
  photoIds: Id[];
  /** ย้ายสำเร็จ (เช่น ล้างรูปที่เลือก) */
  onDone: () => void;
}

/** ย้อนการย้ายจากปุ่ม "เลิกทำ" ของ toast — ไม่ผูกกับ component ที่อาจปิดไปแล้ว */
function undoSplit(qc: QueryClient, result: SplitResult, from: string) {
  void call('undo_operation', { operationId: result.operationId })
    .then((undone) => {
      invalidatePeopleData(qc);
      toast.success(`คืน ${formatCount(undone.restored)} ใบหน้าให้ ${from} แล้ว${undone.removedPerson && result.destination ? ` และนำ ${result.destination.displayName} ที่เพิ่งสร้างออก` : ''}`);
    })
    .catch((error: unknown) => {
      invalidatePeopleData(qc);
      toast.error(errorMessage(error));
    });
}

/**
 * S17 — แยกใบหน้าที่ผิดออกจากบุคคล: ดูใบหน้าที่จะย้าย (ตัดใบที่ไม่ได้ตั้งใจออกได้) → เลือกว่าเป็นใคร → ย้ายในขั้นเดียว
 * ใบหน้าที่ย้ายออกถูกจำว่า "ไม่ใช่คนนี้" (AI ไม่จัดกลับ) · เลิกทำได้ทั้งชุดจาก toast และจากแท็บ "การแก้ข้อมูล" (DECISIONS ข้อ 59)
 */
export function SplitFacesDialog({ open, onOpenChange, person, photoIds, onDone }: SplitFacesDialogProps) {
  const qc = useQueryClient();
  const [choice, setChoice] = useState<Choice | null>(null);
  const [excluded, setExcluded] = useState<ReadonlySet<Id>>(new Set());
  const [lastOpen, setLastOpen] = useState(open);
  // เปิดใหม่ทุกครั้งเริ่มจากเลือกทุกใบ ยังไม่เลือกปลายทาง
  if (open !== lastOpen) {
    setLastOpen(open);
    if (open) {
      setChoice(null);
      setExcluded(new Set());
    }
  }
  const destinationId = choice?.kind === 'person' ? choice.person.id : null;
  const preview = useQuery({
    queryKey: ['people', 'split-preview', person.id, photoIds, destinationId],
    queryFn: () => call('preview_split_faces', { personId: person.id, photoIds, destinationId }),
    enabled: open && photoIds.length > 0,
    placeholderData: keepPreviousData,
  });
  const faces = useMemo(() => preview.data?.faces ?? [], [preview.data]);
  const chosen = faces.filter((f) => !excluded.has(f.faceId));
  const present = new Set(preview.data?.destinationPresentPhotoIds ?? []);
  const perPhoto = useMemo(() => {
    const map = new Map<Id, number>();
    for (const f of faces) map.set(f.photoId, (map.get(f.photoId) ?? 0) + 1);
    return map;
  }, [faces]);
  const chosenPresent = new Set(chosen.filter((f) => present.has(f.photoId)).map((f) => f.photoId)).size;
  const chosenPhotos = new Set(chosen.map((f) => f.photoId)).size;

  const requestId = useRef<string | null>(null);
  const split = useMutation({
    mutationFn: () => {
      if (!choice) throw new Error('ยังไม่ได้เลือกว่าเป็นใคร');
      const destination: SplitDestination =
        choice.kind === 'person' ? { kind: 'person', personId: choice.person.id } : choice.kind === 'newPerson' ? { kind: 'newPerson', name: choice.name } : { kind: 'unnamed' };
      requestId.current ??= newRequestId();
      return call('split_faces', { requestId: requestId.current, personId: person.id, faceIds: chosen.map((f) => f.faceId), destination });
    },
    onSuccess: (result) => {
      requestId.current = null;
      invalidatePeopleData(qc);
      onDone();
      onOpenChange(false);
      const where = result.destination ? `เป็น ${result.destination.displayName}${result.createdPerson ? ' (บุคคลใหม่)' : ''}` : 'ไปรอตั้งชื่อในหน้าตรวจสอบใบหน้า';
      toast.success(`ย้าย ${formatCount(result.moved)} ใบหน้าออกจาก ${person.displayName} ${where} แล้ว`, {
        duration: 10_000,
        action: { label: 'เลิกทำ', onClick: () => undoSplit(qc, result, person.displayName) },
      });
    },
    onError: (error) => {
      requestId.current = null;
      // มีการแก้จากที่อื่นระหว่างเปิดหน้าต่าง: โหลดรายการล่าสุดให้ตรวจอีกครั้ง
      if (isErrorCode(error, 'VERSION_CONFLICT') || isErrorCode(error, 'NOT_FOUND')) void preview.refetch();
    },
  });

  const toggle = (faceId: Id) =>
    setExcluded((prev) => {
      const next = new Set(prev);
      if (next.has(faceId)) next.delete(faceId);
      else next.add(faceId);
      return next;
    });
  const busy = split.isPending;
  const destinationName = choice?.kind === 'person' ? choice.person.displayName : choice?.kind === 'newPerson' ? choice.name : null;

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => !busy && onOpenChange(next)}
      dismissible={!busy}
      size="lg"
      title={`ย้ายใบหน้าออกจาก ${person.displayName}`}
      description="ใช้เมื่อรูปที่เลือกเป็นคนอื่น เลือกว่าเป็นใคร แอปจะย้ายเฉพาะใบหน้าที่ติ๊กไว้ และจำว่าใบหน้าเหล่านี้ไม่ใช่คนนี้"
      footer={
        <>
          <Button variant="secondary" onClick={() => onOpenChange(false)} disabled={busy}>
            ยกเลิก
          </Button>
          <Button
            variant="primary"
            icon={<ArrowRightLeft className="size-[18px]" aria-hidden />}
            disabled={!choice || chosen.length === 0 || preview.isFetching}
            busy={busy}
            onClick={() => split.mutate()}
            data-testid="split-confirm"
          >
            {chosen.length ? `ย้าย ${formatCount(chosen.length)} ใบหน้า` : 'ย้ายใบหน้า'}
          </Button>
        </>
      }
    >
      <div className="space-y-4" data-testid="split-dialog">
        {preview.isError ? (
          <ErrorState compact error={preview.error} title="โหลดใบหน้าที่จะย้ายไม่สำเร็จ" onRetry={() => void preview.refetch()} />
        ) : !preview.data ? (
          <LoadingBlock label="กำลังหาใบหน้าในรูปที่เลือก…" />
        ) : faces.length === 0 ? (
          <InlineNotice tone="info">รูปที่เลือกไม่มีใบหน้าของ {person.displayName} แล้ว อาจถูกแก้จากที่อื่นไปก่อน</InlineNotice>
        ) : (
          <section aria-labelledby="split-faces-title">
            <div className="mb-2 flex flex-wrap items-baseline justify-between gap-2">
              <h3 id="split-faces-title" className="text-sm font-semibold text-ink">
                ใบหน้าที่จะย้าย <span className="font-normal text-muted">— เลือก {formatCount(chosen.length)} จาก {formatCount(faces.length)} ใบ · {formatCount(chosenPhotos)} รูป</span>
              </h3>
              {excluded.size > 0 ? (
                <Button size="sm" variant="ghost" onClick={() => setExcluded(new Set())} disabled={busy}>
                  เลือกทุกใบ
                </Button>
              ) : (
                <p className="text-[12.5px] text-muted">คลิกใบหน้าเพื่อไม่ย้ายใบนั้น</p>
              )}
            </div>
            <ul className="scroll-thin grid max-h-[300px] grid-cols-[repeat(auto-fill,minmax(92px,1fr))] gap-2.5 overflow-y-auto pr-1" data-testid="split-faces">
              {faces.map((face) => {
                const on = !excluded.has(face.faceId);
                const warn = present.has(face.photoId);
                const many = (perPhoto.get(face.photoId) ?? 0) > 1;
                return (
                  <li key={face.faceId}>
                    <button
                      type="button"
                      role="checkbox"
                      aria-checked={on}
                      aria-label={`${face.filename}${face.confirmed ? '' : ' (AI จัดให้)'}${warn && destinationName ? ` — ในรูปนี้มี ${destinationName} อยู่แล้ว` : ''}`}
                      title={`${face.filename} · ${face.eventTitle}`}
                      disabled={busy}
                      onClick={() => toggle(face.faceId)}
                      className={cn(
                        'group relative block w-full overflow-hidden rounded-xl border-2 bg-sunken text-left transition-[opacity,border-color] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-focus',
                        on ? (warn ? 'border-warn' : 'border-action') : 'border-line opacity-45',
                      )}
                      data-testid="split-face"
                      data-face-id={face.faceId}
                    >
                      <img src={assetUrl('face', face.faceId)} alt="" loading="lazy" decoding="async" className="aspect-square w-full object-cover" />
                      <span className={cn('absolute top-1.5 right-1.5 flex size-5 items-center justify-center rounded-md border-2', on ? 'border-action bg-action text-on-action' : 'border-line-strong bg-surface')}>
                        {on && <Check className="size-3.5" strokeWidth={3} aria-hidden />}
                      </span>
                      <span className="absolute top-1.5 left-1.5 flex gap-1" aria-hidden>
                        {warn && (
                          <span className="flex size-5 items-center justify-center rounded-md bg-warn text-on-action" data-testid="split-face-warn">
                            <TriangleAlert className="size-3.5" />
                          </span>
                        )}
                        {!face.confirmed && (
                          <span className="flex size-5 items-center justify-center rounded-md bg-surface/90 text-action">
                            <Sparkles className="size-3.5" />
                          </span>
                        )}
                      </span>
                      <span className="block truncate px-1.5 py-1 text-[11.5px] text-muted">{many ? `${face.filename} · ${perPhoto.get(face.photoId)} ใบ` : face.filename}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
            {preview.data.faces.some((face) => !face.confirmed) && (
              <p className="mt-2 text-[12.5px] text-muted">
                <Sparkles className="inline size-3.5 align-[-2px] text-action" aria-hidden /> = AI จัดให้ (ยังไม่มีคนตรวจ) · ใบอื่นเป็นใบที่ยืนยันแล้ว
              </p>
            )}
            {preview.data.missingPhotoCount > 0 && (
              <p className="mt-1 text-[12.5px] text-muted">{formatCount(preview.data.missingPhotoCount)} รูปที่เลือกไม่มีใบหน้าของ {person.displayName} จึงไม่อยู่ในรายการ</p>
            )}
          </section>
        )}

        <section aria-labelledby="split-destination-title">
          <h3 id="split-destination-title" className="mb-2 text-sm font-semibold text-ink">
            ใบหน้าเหล่านี้คือ
          </h3>
          {choice ? (
            <div className="flex items-center gap-3 rounded-xl border border-brand-line bg-brand-soft px-3.5 py-3" data-testid="split-destination">
              {choice.kind === 'person' ? (
                <FaceAvatar asset={choice.person.coverAsset} name={choice.person.displayName} className="size-11" />
              ) : (
                <span className="flex size-11 shrink-0 items-center justify-center rounded-full bg-surface text-action">
                  <UserRoundSearch className="size-5" aria-hidden />
                </span>
              )}
              <div className="min-w-0 flex-1">
                <p className="truncate text-[15px] font-bold text-ink">{choice.kind === 'unnamed' ? 'ยังไม่รู้ว่าเป็นใคร' : destinationName}</p>
                <p className="text-[13px] text-muted">
                  {choice.kind === 'person'
                    ? `คนในรายชื่อ · ${formatCount(choice.person.confirmedPhotoCount)} รูป`
                    : choice.kind === 'newPerson'
                      ? 'สร้างเป็นบุคคลใหม่'
                      : 'ใบหน้าไปรอตั้งชื่อในหน้าตรวจสอบใบหน้า'}
                </p>
              </div>
              <Button size="sm" variant="outline" onClick={() => setChoice(null)} disabled={busy} data-testid="split-change-destination">
                เปลี่ยน
              </Button>
            </div>
          ) : (
            <div className="space-y-2.5">
              <div className="overflow-hidden rounded-xl border border-line-strong bg-surface">
                <PersonPicker
                  className="w-full max-w-none"
                  excludeIds={[person.id]}
                  busy={busy}
                  placeholder="พิมพ์ชื่อคนที่ถูกต้อง หรือชื่อใหม่"
                  onPick={(picked) => setChoice(picked.kind === 'existing' ? { kind: 'person', person: picked.person } : { kind: 'newPerson', name: picked.name })}
                />
              </div>
              <Button size="sm" variant="outline" icon={<UserRoundSearch className="size-4" aria-hidden />} onClick={() => setChoice({ kind: 'unnamed' })} disabled={busy} data-testid="split-unnamed">
                ยังไม่รู้ว่าเป็นใคร
              </Button>
            </div>
          )}
        </section>

        {chosenPresent > 0 && destinationName && (
          <InlineNotice tone="warn" icon={<TriangleAlert aria-hidden />} className="[&_strong]:font-semibold" >
            <span data-testid="split-conflict">
              <strong>{formatCount(chosenPresent)} รูป</strong>มี {destinationName} อยู่แล้ว (ใบหน้าที่มีเครื่องหมาย <TriangleAlert className="inline size-3.5 align-[-2px]" aria-hidden />) คนเดียวกันไม่น่าอยู่สองที่ในรูปเดียว ตรวจใบหน้าเหล่านั้นก่อนย้าย
            </span>
          </InlineNotice>
        )}

        <ul className="list-disc space-y-1 pl-5 text-[13px] text-muted">
          <li>แอปจะจำว่าใบหน้าที่ย้ายไม่ใช่ {person.displayName} และ AI จะไม่จัดกลับมาให้อีก</li>
          <li>ใบหน้าที่ไม่ได้ติ๊กและรูปอื่นของ {person.displayName} อยู่ที่เดิม · รูปต้นฉบับไม่ถูกแตะ</li>
          <li>ย้ายผิดคืนทั้งชุดได้: กด “เลิกทำ” ที่แถบแจ้งผล หรือทีหลังที่ งานและประวัติ › การแก้ข้อมูล</li>
        </ul>
        {split.isError && (
          <p role="alert" className="text-sm text-danger" data-testid="split-failed">
            ย้ายไม่สำเร็จ: {errorMessage(split.error)} — ข้อมูลยังเหมือนเดิม
          </p>
        )}
      </div>
    </Dialog>
  );
}
