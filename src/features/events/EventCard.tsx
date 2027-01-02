import { useState } from 'react';
import { Link } from 'react-router';
import { Calendar, Check, CircleCheck, CloudOff, Image as ImageIcon, ImageOff, ScanFace, TriangleAlert } from 'lucide-react';
import { Spinner, StatusBadge } from '@/components/ui/Feedback';
import { cn } from '@/lib/cn';
import { formatCount, formatInstant, formatThaiDate } from '@/lib/format';
import { assetUrl } from '@/lib/ipc/client';
import type { CoverFocus, EventSummary, Id } from '@/lib/ipc/types';
import { useCapabilities } from '@/lib/queries';
import { CARD_COVER_ASPECT, coverPosition } from './coverFocus';
import { eventPath } from './eventKind';
import { TagPills } from './EventTags';
import { EventCardMenu, hasMissingPhotos } from './RemoveFromLibrary';

/** สิ่งที่ยังไม่เรียบร้อยของกิจกรรม — แยกจากความพร้อมของโฟลเดอร์ต้นทาง · พร้อมครบแล้วไม่ขึ้นอะไร */
function EventStatus({ event }: { event: EventSummary }) {
  const faceReady = useCapabilities().data?.faceAnalysis.available ?? false;
  if (event.activeJobId) {
    // ภาพย่อครบแล้วแต่งานยังเดิน = กำลังวิเคราะห์ใบหน้า (เป็นคนละสถานะกับ "ข้อมูลรูปพร้อม")
    if (faceReady && event.photoCount > 0 && event.thumbReadyCount >= event.photoCount && event.faceAnalyzedCount < event.photoCount) {
      return (
        <StatusBadge tone="brand" icon={<Spinner className="size-3.5" />}>
          กำลังวิเคราะห์ใบหน้า {formatCount(event.faceAnalyzedCount)}/{formatCount(event.photoCount)}
        </StatusBadge>
      );
    }
    return (
      <StatusBadge tone="brand" icon={<Spinner className="size-3.5" />}>
        กำลังเตรียมรูป {formatCount(event.thumbReadyCount)}/{formatCount(event.photoCount)}
      </StatusBadge>
    );
  }
  if (event.photoCount === 0) return <StatusBadge tone="neutral">ยังไม่มีรูป</StatusBadge>;
  if (event.failedCount > 0) {
    return (
      <StatusBadge tone="warn" icon={<TriangleAlert aria-hidden />}>
        อ่านไม่ได้ {formatCount(event.failedCount)} รูป
      </StatusBadge>
    );
  }
  if (event.thumbReadyCount < event.photoCount) {
    return (
      <StatusBadge tone="neutral">
        ข้อมูลรูปพร้อม {formatCount(event.thumbReadyCount)}/{formatCount(event.photoCount)}
      </StatusBadge>
    );
  }
  return null;
}

/**
 * ภาพปกของกิจกรรมบนการ์ด · ภาพย่อโหลดไม่ได้ (cache ถูกล้างและโฟลเดอร์ต้นทางไม่อยู่ให้สร้างใหม่) → ภาพแทนพร้อมคำบอก
 * ไม่ปล่อยให้เป็นไอคอนรูปแตกของเบราว์เซอร์
 *
 * ภาพถูกตัดให้เต็มช่อง: `focus` (ใบหน้าที่สแกนพบในรูป) ใช้เลื่อนภาพให้หน้าคนอยู่ในกรอบ — `boxAspect` = กว้าง÷สูง ของช่องที่วาง
 */
export function EventCover({
  photoId,
  version,
  focus,
  boxAspect = CARD_COVER_ASPECT,
  emptyLabel,
  className,
}: {
  photoId: Id | null;
  /** รุ่นของภาพย่อ (`coverVersion`): แต่งรูปปกแล้วได้ภาพใหม่ ไม่ใช้ภาพเดิมใน cache */
  version?: string | null;
  focus?: CoverFocus | null;
  boxAspect?: number;
  emptyLabel?: string;
  className?: string;
}) {
  const [failed, setFailed] = useState<Id | null>(null);
  if (photoId && failed !== photoId) {
    return (
      <img
        src={assetUrl('thumb', photoId, version ?? undefined)}
        alt=""
        loading="lazy"
        onError={() => setFailed(photoId)}
        className={cn('size-full object-cover', className)}
        style={{ objectPosition: coverPosition(focus, boxAspect) }}
        data-testid="event-cover"
      />
    );
  }
  const Icon = photoId ? ImageOff : ImageIcon;
  const label = photoId ? 'ไม่พบภาพปก' : emptyLabel;
  return (
    <div className="flex size-full flex-col items-center justify-center gap-1 text-faint" data-testid={photoId ? 'event-cover-missing' : undefined}>
      <Icon className="size-8" aria-hidden />
      {label && <span className="text-[12.5px] text-muted">{label}</span>}
    </div>
  );
}

/** ป้ายที่มุมล่างซ้ายของภาพปก (มุมบนเป็นของช่องเลือกและเมนู): โฟลเดอร์ต้นทางเข้าถึงไม่ได้ตอนนี้ (ถูกลบ ย้าย หรือไดรฟ์ถอดอยู่) */
/** `offline` = ไดรฟ์ไม่ได้ต่อ (หรือตรวจไม่ได้) — ไม่อย่างนั้นคือโฟลเดอร์ไม่อยู่ที่เดิมแล้ว (DECISIONS ข้อ 68) */
export function SourceMissingBadge({ offline = false }: { offline?: boolean }) {
  return (
    <span
      className="absolute bottom-2 left-2 inline-flex items-center gap-1 rounded-md bg-black/70 px-2 py-1 text-[12px] font-semibold text-white"
      data-testid="event-source-missing"
      data-offline={offline || undefined}
    >
      <CloudOff className="size-3.5" aria-hidden /> {offline ? 'ไดรฟ์ไม่ได้ต่อ' : 'ไม่พบโฟลเดอร์'}
    </span>
  );
}

/** ป้ายตำแหน่งเดียวกับ "โฟลเดอร์ไม่พร้อม": โฟลเดอร์ยังอยู่ แต่มีรูปที่ไม่พบไฟล์ (ถูกลบหรือย้าย) — นำเฉพาะรูปเหล่านั้นออกได้จากเมนูบนการ์ด */
export function PhotosMissingBadge() {
  return (
    <span className="absolute bottom-2 left-2 inline-flex items-center gap-1 rounded-md bg-black/70 px-2 py-1 text-[12px] font-semibold text-white" data-testid="event-photos-missing">
      <ImageOff className="size-3.5" aria-hidden /> มีรูปที่ไฟล์หาย
    </span>
  );
}

/** การเลือกหลายกิจกรรม (เฉพาะหน้ารายการกิจกรรม): ช่องเลือกที่มุมซ้ายบน แบบเดียวกับการ์ดรูป */
export interface EventCardSelection {
  selected: boolean;
  /** มีกิจกรรมใดถูกเลือกอยู่: ช่องเลือกของทุกการ์ดแสดงค้าง ไม่ต้องชี้ก่อน */
  anySelected: boolean;
  onToggle: () => void;
}

export function EventCard({ event, highlighted, selection }: { event: EventSummary; highlighted?: boolean; selection?: EventCardSelection }) {
  const date = formatThaiDate(event.eventDate);
  // แสดงเฉพาะเมื่อวิเคราะห์ได้จริงและยังไม่ครบ: "ข้อมูลรูปพร้อม" ไม่ได้แปลว่าวิเคราะห์ใบหน้าแล้ว
  const faceReady = useCapabilities().data?.faceAnalysis.available ?? false;
  const facePending = faceReady && event.photoCount > 0 && event.faceAnalyzedCount < event.photoCount;
  return (
    // ปุ่มเมนูอยู่นอก Link (ปุ่มซ้อนในลิงก์ไม่ได้) วางทับมุมภาพปก
    <div className="group relative h-full">
      <Link
        to={eventPath(event)}
        data-testid="event-card"
        data-event-id={event.id}
        data-kind={event.kind}
        title={event.folderPath}
        className={cn(
          'block h-full overflow-hidden rounded-card border bg-surface shadow-card transition-shadow hover:shadow-raised',
          selection?.selected ? 'border-action ring-2 ring-action/50' : highlighted ? 'border-brand ring-2 ring-brand/40' : 'border-line',
        )}
      >
        <div className="relative aspect-[16/9.5] overflow-hidden bg-sunken">
          <EventCover
            photoId={event.coverPhotoId}
            version={event.coverVersion}
            focus={event.coverFocus}
            emptyLabel={event.photoCount === 0 ? 'ยังไม่มีรูป' : 'กำลังเตรียมภาพปก'}
            className="transition-transform duration-300 group-hover:scale-[1.02]"
          />
          {!event.sourceAvailable ? <SourceMissingBadge offline={event.sourceOffline} /> : hasMissingPhotos(event) && <PhotosMissingBadge />}
          {event.rawOnly && (
            <span
              title="มีแต่ไฟล์ RAW จากกล้อง"
              data-testid="event-card-raw"
              className="absolute right-2 bottom-2 rounded-md bg-black/65 px-1.5 py-0.5 text-[11px] font-bold tracking-wide text-white"
            >
              RAW
            </span>
          )}
        </div>
        <div className="px-4 pt-3 pb-3.5">
          <div className="flex items-start justify-between gap-2">
            <h3 className="line-clamp-2 min-w-0 text-[17px] font-bold text-ink">{event.title}</h3>
            <span className="shrink-0">
              <EventStatus event={event} />
            </span>
          </div>
          <p className="mt-1 flex items-center gap-x-3 text-[13.5px] text-muted">
            <span className="inline-flex items-center gap-1.5">
              <Calendar className="size-4" aria-hidden />
              {date ?? 'ยังไม่ระบุวันที่'}
            </span>
            <span className="h-3.5 w-px bg-line-strong" aria-hidden />
            <span className="inline-flex items-center gap-1.5">
              <ImageIcon className="size-4" aria-hidden />
              {formatCount(event.photoCount)} รูป
            </span>
          </p>
          {event.kind === 'event' && <TagPills tags={event.tags} className="mt-2" />}
          {event.kind === 'edit' && event.photoCount > 0 && <JobProgress event={event} />}
          {facePending && event.kind === 'event' && (
            <p className="mt-1 flex items-center gap-1.5 text-[13px] text-muted" data-testid="event-face-progress">
              <ScanFace className="size-4" aria-hidden />
              วิเคราะห์ใบหน้า {formatCount(event.faceAnalyzedCount)}/{formatCount(event.photoCount)}
            </p>
          )}
        </div>
      </Link>
      {/* ช่องเลือกอยู่นอก Link เหมือนเมนู: กดแล้วไม่เปิดกิจกรรม */}
      {selection && (
        <button
          type="button"
          role="checkbox"
          aria-checked={selection.selected}
          aria-label={`เลือก ${event.title}`}
          data-testid="event-card-select"
          onClick={selection.onToggle}
          className={cn(
            'absolute top-2 left-2 flex size-7 items-center justify-center rounded-md border-2 shadow-card transition-opacity',
            selection.selected ? 'border-action bg-action text-on-action' : 'border-white bg-black/30 text-transparent hover:bg-black/45',
            !selection.selected && !selection.anySelected && 'opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 focus-visible:opacity-100',
          )}
        >
          <Check className="size-4" strokeWidth={3} aria-hidden />
        </button>
      )}
      <EventCardMenu event={event} />
    </div>
  );
}

/** งานแต่งภาพทำไปถึงไหน: แต่งแล้วกี่รูป หรือเสร็จเมื่อไร */
function JobProgress({ event }: { event: EventSummary }) {
  if (event.finishedAt) {
    return (
      <p className="mt-2 flex items-center gap-1.5 text-[13px] text-muted" data-testid="job-card-finished">
        <CircleCheck className="size-4 text-ok" aria-hidden /> เสร็จเมื่อ {formatInstant(event.finishedAt)}
      </p>
    );
  }
  return (
    <div className="mt-2.5 flex items-center gap-2.5 text-[13px] text-muted" data-testid="job-card-progress">
      <span className="h-1.5 flex-1 overflow-hidden rounded-full bg-sunken" aria-hidden>
        <span className="block h-full rounded-full bg-line-strong" style={{ width: `${(event.editedPhotoCount / event.photoCount) * 100}%` }} />
      </span>
      แต่งแล้ว {formatCount(event.editedPhotoCount)}/{formatCount(event.photoCount)}
    </div>
  );
}

export const EVENT_GRID = 'grid grid-cols-[repeat(auto-fill,minmax(280px,1fr))] gap-4';
