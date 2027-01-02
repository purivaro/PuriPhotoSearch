import { useEffect, useRef, useState } from 'react';
import { Link, useNavigate } from 'react-router';
import { toast } from 'sonner';
import { ArrowLeftRight, Calendar, CircleAlert, CircleCheck, CloudOff, Copy, EllipsisVertical, ExternalLink, Eye, EyeOff, FolderOpen, Image as ImageIcon, Pencil, ScanFace, ScanSearch, SlidersHorizontal, Sparkles, UserRound, UserRoundPen, X } from 'lucide-react';
import { LevelBadge } from '@/features/faces/LevelBadge';
import { suggestedName } from '@/features/review/reviewModel';
import { Button, IconButton } from '@/components/ui/Button';
import { ConfirmDialog } from '@/components/ui/Dialog';
import { InlineNotice, StatusBadge } from '@/components/ui/Feedback';
import { eventPath, KIND } from '@/features/events/eventKind';
import { HelpLink } from '@/components/ui/HelpLink';
import { Menu, MenuContent, MenuItem, MenuTrigger, Popover, PopoverContent, PopoverTrigger } from '@/components/ui/Overlay';
import { FaceAvatar } from '@/features/people/FaceAvatar';
import { PersonEditorDialog } from '@/features/people/PersonEditorDialog';
import { PersonPicker } from '@/features/people/PersonPicker';
import { cn } from '@/lib/cn';
import { formatBytes, formatCount, formatTakenAt, formatThaiDate } from '@/lib/format';
import type { FaceBox, Id, PhotoDetails } from '@/lib/ipc/types';
import { useViewer } from '@/app/navigation';
import { faceSearchPath } from '@/features/search/FaceSearchPage';
import { useCapabilities } from '@/lib/queries';
import { isUnclear, isUnnamed, shownFaces } from './unclearFaces';
import { useFaceMutations } from './useFaceMutations';
import { FILE_MANAGER } from '@/lib/platform';

interface ViewerInspectorProps {
  details: PhotoDetails;
  selectedFaceId: Id | null;
  onSelectFace: (faceId: Id | null) => void;
  /** แสดงใบหน้าที่เห็นไม่ชัดด้วย (DECISIONS ข้อ 91) */
  showUnclear: boolean;
  onShowUnclearChange: (on: boolean) => void;
  drawMode: boolean;
  onDrawModeChange: (on: boolean) => void;
  onReveal: () => void;
  onOpenOriginal: () => void;
  /** ใช้รูปนี้เป็นภาพปกของกิจกรรม (คำสั่งเดียวกับในเมนู ⋯ ของตัวดูภาพ) */
  onSetCover: () => void;
  settingCover: boolean;
  onGenerate: () => void;
}

/** วันที่ตามเวลาท้องถิ่นของเครื่อง (YYYY-MM-DD) จากเวลา UTC ที่ Rust บันทึก */
function localDate(utc: string): string {
  const d = new Date(utc);
  if (Number.isNaN(d.getTime())) return utc.slice(0, 10);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

/** ภาพที่ผู้ช่วย AI สร้าง: บอกที่มา (รูปต้นทาง คำสั่ง) และเปิดรูปต้นทางได้ */
function AiOriginNote({ origin }: { origin: NonNullable<PhotoDetails['aiOrigin']> }) {
  const viewer = useViewer();
  const provider = origin.provider === 'codex' ? 'ChatGPT' : origin.provider;
  return (
    <div className="mt-3 space-y-1.5 rounded-xl border border-brand-line bg-brand-soft px-3 py-2.5 text-[13px]" data-testid="viewer-ai-origin">
      <p className="flex items-center gap-1.5 font-semibold text-action">
        <Sparkles className="size-4" aria-hidden /> ภาพที่ AI สร้าง ({provider})
      </p>
      <p className="text-ink">
        จาก{' '}
        {origin.sourcePhotoId ? (
          <button type="button" className="font-semibold text-action hover:underline" onClick={() => viewer.open(origin.sourcePhotoId!, { ids: [origin.sourcePhotoId!], originLabel: 'กลับ' })}>
            {origin.sourceFilename}
          </button>
        ) : (
          <span className="font-semibold">{origin.sourceFilename}</span>
        )}
        {!origin.sourcePhotoId && <span className="text-muted"> (ไม่อยู่ในคลังแล้ว)</span>}
        {origin.template && <span className="text-muted"> · แม่แบบ “{origin.template}”</span>}
      </p>
      <p className="whitespace-pre-wrap text-muted select-text" data-selectable>
        “{origin.prompt}”
      </p>
      <p className="text-[12px] text-muted">{formatThaiDate(localDate(origin.createdAt))}</p>
    </div>
  );
}

/** แผงรายละเอียดภาพ: ข้อมูลไฟล์ สถานะต้นฉบับ และคนในรูปพร้อมคำสั่งแก้ระดับใบหน้า */
export function ViewerInspector({ details, selectedFaceId, onSelectFace, showUnclear, onShowUnclearChange, drawMode, onDrawModeChange, onReveal, onOpenOriginal, onSetCover, settingCover, onGenerate }: ViewerInspectorProps) {
  const taken = formatTakenAt(details.takenAt);
  const faces = shownFaces(details.faces, showUnclear, selectedFaceId);
  const unclear = details.faces.filter(isUnclear).length;
  // เฉพาะใบที่เห็นอยู่ในรายการ: ใบที่ซ่อนไว้ไม่ถูกเอาออกโดยผู้ใช้ไม่เห็น
  const unnamed = faces.filter(isUnnamed);
  const { ignore } = useFaceMutations(details.id);
  const eventDate = formatThaiDate(details.eventDate);
  // ขนาดหลังแต่งบอกเฉพาะเมื่อถูกตัดจริง (หมุน 90° ไม่นับ)
  const { edit } = details;
  const cropped = edit && edit.width * edit.height < details.width * details.height ? edit : null;
  const copyPath = async () => {
    try {
      await navigator.clipboard.writeText(details.path);
      toast.success('คัดลอกตำแหน่งไฟล์แล้ว');
    } catch {
      toast.error('คัดลอกไม่สำเร็จ เลือกข้อความแล้วคัดลอกเองได้');
    }
  };

  return (
    <div className="scroll-thin flex h-full flex-col gap-4 overflow-y-auto p-5">
      <section aria-labelledby="vi-title">
        <h2 id="vi-title" className="mb-2.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-base font-bold break-all text-ink select-text" data-selectable>
          {details.filename}
          {details.edit && (
            <StatusBadge tone="neutral" icon={<SlidersHorizontal aria-hidden />}>
              <span data-testid="viewer-edited">แต่งแล้ว</span>
            </StatusBadge>
          )}
        </h2>
        <dl className="space-y-1.5 text-sm">
          <div className="flex items-start gap-2">
            <FolderOpen className="mt-0.5 size-4 shrink-0 text-muted" aria-hidden />
            <dt className="sr-only">{KIND[details.eventKind].noun}</dt>
            <dd className="min-w-0">
              <Link to={eventPath({ id: details.eventId, kind: details.eventKind })} className="font-semibold text-action hover:underline">
                {details.eventTitle}
              </Link>
              {/* วันกิจกรรมบอกเฉพาะเมื่อไม่ตรงกับวันถ่าย (หรือไม่รู้วันถ่าย) — ตรงกันแล้วเป็นข้อมูลซ้ำ */}
              {eventDate && details.eventDate?.slice(0, 10) !== details.takenAt?.slice(0, 10) && <span className="block text-[13px] text-muted">วันกิจกรรม {eventDate}</span>}
            </dd>
          </div>
          <div className="flex items-start gap-2">
            <Calendar className="mt-0.5 size-4 shrink-0 text-muted" aria-hidden />
            <dt className="sr-only">วันถ่าย</dt>
            <dd title={taken ? 'วันถ่ายจากข้อมูลในไฟล์ (EXIF)' : 'ไฟล์ไม่มีข้อมูลวันถ่าย'}>{taken ?? <span className="text-muted">ไม่ทราบวันถ่าย</span>}</dd>
          </div>
          <div className="flex items-start gap-2">
            <ImageIcon className="mt-0.5 size-4 shrink-0 text-muted" aria-hidden />
            <dt className="sr-only">ขนาดภาพ</dt>
            <dd>
              {details.width > 0 ? `${formatCount(details.width)} × ${formatCount(details.height)}` : 'ยังไม่ทราบขนาดภาพ'}
              {details.fileSize > 0 ? ` · ${formatBytes(details.fileSize)}` : ''}
              {cropped && (
                <span className="block text-[13px] text-muted" data-testid="viewer-edited-size">
                  ตัดเหลือ {formatCount(cropped.width)} × {formatCount(cropped.height)}
                </span>
              )}
              {details.rawPairInfo && (
                <span className="block text-[13px] text-muted" data-testid="viewer-raw-pair" title={details.rawPairInfo.filename}>
                  {details.rawPairInfo.problem ?? (details.edit && details.rawPairInfo.editFromRaw ? 'แต่งจากไฟล์ RAW คู่' : 'มีไฟล์ RAW คู่')}
                </span>
              )}
            </dd>
          </div>
          {/* ต้นฉบับพร้อม = เรื่องปกติ ไม่ต้องบอก */}
          {!details.originalAvailable && (
            <div className="flex items-start gap-2">
              <CloudOff className="mt-0.5 size-4 shrink-0 text-warn" aria-hidden />
              <dt className="sr-only">สถานะต้นฉบับ</dt>
              <dd className="text-warn">ภาพต้นฉบับไม่พร้อม</dd>
            </div>
          )}
        </dl>

        {details.aiOrigin && <AiOriginNote origin={details.aiOrigin} />}

        {!details.originalAvailable && (
          <InlineNotice tone="warn" className="mt-3">
            ไม่พบไฟล์ต้นฉบับของรูปนี้ ถ้าอยู่ในไดรฟ์ภายนอก เชื่อมต่อไดรฟ์แล้วเปิดรูปนี้อีกครั้ง ระหว่างนี้ดูภาพย่อและชื่อบุคคลได้ แต่เปิดหรือส่งออกไฟล์ต้นฉบับไม่ได้ ·
            ถ้าลบไฟล์ไปแล้ว{' '}
            <Link to={eventPath({ id: details.eventId, kind: details.eventKind })} className="font-semibold text-action hover:underline" data-testid="viewer-missing-event">
              เปิด{KIND[details.eventKind].noun}ของรูปนี้
            </Link>{' '}
            แล้วนำรูปที่ไฟล์หายหรือทั้ง{KIND[details.eventKind].noun}ออกจากคลังได้
            <HelpLink topic="folder-missing" className="mt-1.5 flex w-fit" />
          </InlineNotice>
        )}
        {details.decodeError && (
          <InlineNotice tone="danger" icon={<CircleAlert aria-hidden />} className="mt-3">
            อ่านไฟล์รูปนี้ไม่สำเร็จ: {details.decodeError}
          </InlineNotice>
        )}

        {/* บรรทัดเดียว ตัดที่ต้นทาง: ส่วนท้ายคือโฟลเดอร์งานและชื่อไฟล์ · ชี้ดูเต็มหรือกดคัดลอกได้ */}
        <div className="mt-3 flex items-center gap-1.5 rounded-xl bg-sunken py-1 pr-1 pl-3">
          <p dir="rtl" title={details.path} className="min-w-0 flex-1 truncate text-left text-[12.5px] text-muted select-text" data-selectable data-testid="viewer-path">
            <bdi dir="ltr">{details.path}</bdi>
          </p>
          <IconButton label="คัดลอกตำแหน่งไฟล์" size="sm" onClick={() => void copyPath()}>
            <Copy className="size-4" aria-hidden />
          </IconButton>
        </div>

        <div className="mt-3 grid grid-cols-2 gap-2">
          <Button size="sm" icon={<FolderOpen className="size-4" aria-hidden />} onClick={onReveal} disabled={!details.originalAvailable} data-testid="viewer-reveal">
            เปิดใน {FILE_MANAGER}
          </Button>
          <Button size="sm" icon={<ExternalLink className="size-4" aria-hidden />} onClick={onOpenOriginal} disabled={!details.originalAvailable} data-testid="viewer-open-original">
            เปิดต้นฉบับ
          </Button>
          <Button size="sm" icon={<ImageIcon className="size-4" aria-hidden />} onClick={onSetCover} disabled={settingCover} data-testid="viewer-set-cover">
            ตั้งเป็นภาพปก
          </Button>
          <Button size="sm" icon={<Sparkles className="size-4" aria-hidden />} onClick={onGenerate} data-testid="viewer-generate">
            สร้างภาพด้วย AI
          </Button>
        </div>
      </section>

      <section aria-labelledby="vi-people" className="border-t border-line pt-4">
        <h2 id="vi-people" className="mb-2 text-lg font-bold text-ink">
          คนในรูป ({formatCount(faces.length)})
        </h2>
        {details.faces.length === 0 ? (
          <p className="mb-3 text-[13.5px] text-muted">ยังไม่พบใบหน้าในรูปนี้</p>
        ) : (
          <ul className="mb-3 space-y-1.5">
            {faces.map((face) => (
              <FaceRow key={face.id} face={face} photoId={details.id} selected={face.id === selectedFaceId} onSelect={() => onSelectFace(face.id === selectedFaceId ? null : face.id)} onRemoved={() => face.id === selectedFaceId && onSelectFace(null)} />
            ))}
          </ul>
        )}
        {unclear > 0 && (
          <button
            type="button"
            title="หน้าที่เบลอ เกือบหันหลัง หรือถูกบัง แอปไม่ชวนให้ตั้งชื่อ"
            aria-pressed={showUnclear}
            onClick={() => onShowUnclearChange(!showUnclear)}
            className="mb-3 inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-[13px] text-muted hover:bg-sunken hover:text-ink"
            data-testid="viewer-unclear-faces"
          >
            {showUnclear ? <EyeOff className="size-4" aria-hidden /> : <Eye className="size-4" aria-hidden />}
            {showUnclear ? 'ซ่อน' : 'แสดง'}หน้าที่เห็นไม่ชัด ({formatCount(unclear)})
          </button>
        )}
        <Button
          className="w-full"
          variant={drawMode ? 'on' : 'secondary'}
          icon={drawMode ? <X className="size-4" aria-hidden /> : <ScanFace className="size-[18px]" aria-hidden />}
          onClick={() => onDrawModeChange(!drawMode)}
          aria-pressed={drawMode}
          data-testid="viewer-add-face"
        >
          {drawMode ? 'ยกเลิกการเพิ่มกรอบ' : 'เพิ่มกรอบใบหน้า'}
        </Button>
        {unnamed.length > 0 && (
          <Button
            className="mt-2 w-full"
            icon={<X className="size-4" aria-hidden />}
            title="ใบหน้าที่มีชื่อ และใบที่ AI เสนอชื่อไว้ ยังอยู่"
            busy={ignore.isPending}
            onClick={() => ignore.mutate(unnamed, { onSuccess: () => unnamed.some((face) => face.id === selectedFaceId) && onSelectFace(null) })}
            data-testid="viewer-remove-unnamed"
          >
            เอากรอบที่ไม่มีชื่อออก ({formatCount(unnamed.length)})
          </Button>
        )}
      </section>
    </div>
  );
}

function FaceRow({ face, photoId, selected, onSelect, onRemoved }: { face: FaceBox; photoId: Id; selected: boolean; onSelect: () => void; onRemoved: () => void }) {
  const { assign, confirmSuggestion, rejectSuggestion, unassign, ignore, setPersonCover } = useFaceMutations(photoId);
  const [picking, setPicking] = useState(false);
  const [confirmIgnore, setConfirmIgnore] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const rowRef = useRef<HTMLLIElement>(null);
  const navigate = useNavigate();
  // ค้นรูปที่มีหน้านี้ (S07): แสดงเมื่อมีตัววิเคราะห์ใบหน้าพร้อมใช้เท่านั้น — ไม่มีปุ่มที่กดแล้วใช้ไม่ได้
  const canSearchByFace = useCapabilities().data?.faceAnalysis.available ?? false;
  const person = face.person;
  // ข้อเสนอของ AI แสดงเฉพาะเมื่อยังไม่มีคนที่ผู้ใช้ยืนยัน
  const suggestion = person ? null : face.suggestion;
  // ใบที่ไม่มีชื่อเอาออกได้ทันที (เลิกทำได้) · ใบที่มีชื่อถามก่อน เพราะคนนั้นจะหายจากรูปนี้ด้วย
  const remove = () => ignore.mutate([face], { onSuccess: onRemoved, onSettled: () => setConfirmIgnore(false) });
  const busy = assign.isPending || unassign.isPending || ignore.isPending || confirmSuggestion.isPending || rejectSuggestion.isPending;

  useEffect(() => {
    if (selected) rowRef.current?.scrollIntoView({ block: 'nearest' });
  }, [selected]);

  return (
    <li
      ref={rowRef}
      data-testid="face-row"
      data-face-id={face.id}
      data-face-state={face.person ? 'confirmed' : face.suggestion ? 'suggested' : 'unknown'}
      className={cn('rounded-xl border transition-colors', selected ? 'border-brand-line bg-brand-soft' : 'border-transparent hover:bg-sunken')}
    >
      <div className="flex items-center">
        <button type="button" onClick={onSelect} aria-expanded={selected} className="flex min-w-0 flex-1 items-center gap-3 rounded-xl px-2.5 py-2 text-left">
          {/* ครอปของใบหน้านี้เอง ไม่ใช่ภาพตัวแทนของบุคคล */}
          <FaceAvatar asset={`face/${face.id}`} name={person?.displayName ?? ''} decorative className="size-11" />
          <span className="min-w-0 flex-1">
            <span className="flex items-center gap-1.5 text-[15px] font-bold text-ink">
              <span className="truncate">{person ? person.displayName : suggestion ? suggestedName(suggestion.level, suggestion.person.displayName) : 'ยังไม่ทราบชื่อ'}</span>
              {person && <CircleCheck className="size-4 shrink-0 text-ok" aria-label="ยืนยันแล้ว" />}
            </span>
            {suggestion ? (
              <span className="flex flex-wrap items-center gap-1">
                <StatusBadge tone="neutral" icon={<ScanFace aria-hidden />}>
                  ยังไม่ยืนยัน
                </StatusBadge>
                <LevelBadge level={suggestion.level} />
              </span>
            ) : null}
            {face.outsideCrop && <span className="mt-0.5 block text-[12.5px] text-muted">อยู่นอกกรอบที่ตัดไว้ (ไม่แสดงบนภาพ)</span>}
          </span>
        </button>
        {isUnnamed(face) && !selected && (
          <IconButton label="เอากรอบออก" size="sm" className="mr-2 shrink-0" disabled={busy} onClick={remove} data-testid="face-remove-quick">
            <X className="size-4" aria-hidden />
          </IconButton>
        )}
      </div>

      {selected && (
        <div className="flex flex-wrap items-center gap-1.5 px-2.5 pb-2.5">
          {person && (
            <Link
              to={`/people/${person.id}`}
              className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-line-strong bg-surface px-2.5 text-[13px] font-semibold text-ink hover:bg-sunken"
            >
              <UserRound className="size-3.5" aria-hidden /> ดูบุคคล
            </Link>
          )}
          {suggestion && (
            <>
              <Button size="sm" variant="primary" icon={<CircleCheck className="size-3.5" aria-hidden />} busy={confirmSuggestion.isPending} disabled={busy} onClick={() => confirmSuggestion.mutate(face)} data-testid="face-suggestion-accept">
                ใช่
              </Button>
              <Button size="sm" variant="danger" icon={<X className="size-3.5" aria-hidden />} busy={rejectSuggestion.isPending} disabled={busy} onClick={() => rejectSuggestion.mutate(face)} data-testid="face-suggestion-reject">
                ไม่ใช่
              </Button>
            </>
          )}
          <Popover open={picking} onOpenChange={setPicking}>
            <PopoverTrigger asChild>
              <Button size="sm" icon={person ? <ArrowLeftRight className="size-3.5" aria-hidden /> : <UserRoundPen className="size-3.5" aria-hidden />} disabled={busy} data-testid="face-assign">
                {person ? 'เปลี่ยนบุคคล' : suggestion ? 'คนอื่น…' : 'ระบุชื่อ'}
              </Button>
            </PopoverTrigger>
            <PopoverContent align="end" aria-label={person ? 'เปลี่ยนบุคคลของใบหน้านี้' : 'ระบุชื่อใบหน้านี้'}>
              <PersonPicker
                busy={assign.isPending}
                excludeIds={person ? [person.id] : suggestion ? [suggestion.person.id] : []}
                onPick={(choice) => assign.mutate({ faceId: face.id, choice }, { onSuccess: () => setPicking(false) })}
              />
            </PopoverContent>
          </Popover>
          {person && (
            <Button size="sm" variant="danger" icon={<X className="size-3.5" aria-hidden />} busy={unassign.isPending} disabled={busy} onClick={() => unassign.mutate(face)} data-testid="face-unassign">
              ไม่ใช่บุคคลนี้
            </Button>
          )}
          {!person && (
            <Button size="sm" icon={<X className="size-3.5" aria-hidden />} busy={ignore.isPending} disabled={busy} onClick={remove} data-testid="face-remove">
              เอากรอบออก
            </Button>
          )}
          {(person || canSearchByFace) && (
            <Menu>
              <MenuTrigger asChild>
                <IconButton label="คำสั่งเพิ่มเติมของใบหน้านี้" size="sm" disabled={busy}>
                  <EllipsisVertical className="size-4" aria-hidden />
                </IconButton>
              </MenuTrigger>
              <MenuContent>
                {person && (
                  <MenuItem icon={<Pencil />} onSelect={() => setRenaming(true)} data-testid="face-rename-person">
                    แก้ไขชื่อ
                  </MenuItem>
                )}
                {person && (
                  <MenuItem icon={<ImageIcon />} onSelect={() => setPersonCover.mutate({ personId: person.id, faceId: face.id })}>
                    ใช้เป็นรูปหลักของ {person.displayName}
                  </MenuItem>
                )}
                {canSearchByFace && (
                  <MenuItem icon={<ScanSearch />} onSelect={() => navigate(faceSearchPath(face.id))} data-testid="face-search-similar">
                    ค้นรูปที่มีหน้านี้
                  </MenuItem>
                )}
                {person && (
                  <MenuItem tone="danger" icon={<X />} onSelect={() => setConfirmIgnore(true)}>
                    เอากรอบออก
                  </MenuItem>
                )}
              </MenuContent>
            </Menu>
          )}
        </div>
      )}

      {person && <PersonEditorDialog open={renaming} onOpenChange={setRenaming} personId={person.id} />}
      {person && (
        <ConfirmDialog
          open={confirmIgnore}
          onOpenChange={setConfirmIgnore}
          title={`เอากรอบของ ${person.displayName} ออก?`}
          description={`กรอบนี้จะไม่แสดงอีก และ ${person.displayName} จะไม่ถูกนับว่าอยู่ในรูปนี้จากกรอบนี้ รูปต้นฉบับและบุคคลไม่ถูกลบ · เอาออกผิดกด “เลิกทำ” ในแถบแจ้งผล หรือย้อนทีหลังที่ งานและประวัติ › การแก้ข้อมูล`}
          confirmLabel="เอากรอบออก"
          tone="danger"
          busy={ignore.isPending}
          onConfirm={remove}
        />
      )}
    </li>
  );
}
