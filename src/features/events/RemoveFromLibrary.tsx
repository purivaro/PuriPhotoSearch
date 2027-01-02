import { useState, type ReactNode } from 'react';
import { useMutation, useQueryClient, type QueryClient } from '@tanstack/react-query';
import { useNavigate } from 'react-router';
import { toast } from 'sonner';
import { CircleCheck, EllipsisVertical, Folder, FolderMinus, Image as ImageIcon, ImageMinus, RotateCcw, SlidersHorizontal, Tag } from 'lucide-react';
import { IconButton } from '@/components/ui/Button';
import { cn } from '@/lib/cn';
import { ConfirmDialog } from '@/components/ui/Dialog';
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from '@/components/ui/Overlay';
import { errorMessage, formatCount } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { EventSummary, Id } from '@/lib/ipc/types';
import { invalidatePeopleData } from '@/lib/queries';
import { CoverPickerDialog } from './CoverPicker';
import { KIND } from './eventKind';
import { EventTagsDialog } from './EventTags';
import { useFinishJob, useMoveEvents } from './moveEvents';

/**
 * โฟลเดอร์ยังเปิดได้ แต่รู้ว่ามีรูปที่ไฟล์ไม่อยู่ที่เดิม: ไฟล์รูปปกหาย (ตรวจตอนโหลดรายการ) หรือการตรวจรูปครั้งล่าสุดไม่พบไฟล์บางรูป
 * เป็นคนละสถานะกับ "โฟลเดอร์ไม่พร้อม" — กรณีนี้นำเฉพาะรูปที่ไม่พบไฟล์ออกได้ ไม่ต้องนำทั้งกิจกรรมออก
 */
export function hasMissingPhotos(event: EventSummary): boolean {
  return event.sourceAvailable && (event.coverFileMissing || event.unavailablePhotoCount > 0);
}

/** นำกิจกรรมกลับเข้าคลัง — ใช้จากปุ่ม "เลิกทำ" ของแถบแจ้งผลและจากรายการกิจกรรมที่นำออก (ไม่ผูกกับ component ที่อาจปิดไปแล้ว) */
export function restoreEvent(qc: QueryClient, eventId: Id, title: string) {
  return call('set_event_archived', { eventId, archived: false })
    .then((result) => {
      invalidatePeopleData(qc);
      toast.success(`นำ “${title}” กลับเข้าคลังแล้ว ${formatCount(result.photoCount)} รูปกลับมาพร้อมชื่อบุคคลเดิม`);
    })
    .catch((error: unknown) => {
      invalidatePeopleData(qc);
      toast.error(errorMessage(error));
    });
}

/**
 * นำออกจากคลัง (DECISIONS ข้อ 62) สำหรับรูปที่ไฟล์ถูกลบไปแล้ว: ทั้งกิจกรรม หรือเฉพาะรูปที่ไม่พบไฟล์
 * ไม่ลบไฟล์ ไม่ลบชื่อบุคคล · กิจกรรมนำกลับได้จากรายการ "กิจกรรมที่นำออก" หรือเพิ่มโฟลเดอร์เดิมอีกครั้ง
 */
export function useRemoveFromLibrary(event: EventSummary, options: { stay?: boolean } = {}) {
  const { noun, list } = KIND[event.kind];
  const qc = useQueryClient();
  const navigate = useNavigate();
  const [asking, setAsking] = useState<'event' | 'missing' | null>(null);

  const removeEvent = useMutation({
    mutationFn: () => call('set_event_archived', { eventId: event.id, archived: true }),
    onSuccess: (result) => {
      setAsking(null);
      invalidatePeopleData(qc);
      toast.success(`นำ “${result.title}” ออกจากคลังแล้ว ไฟล์ในเครื่องไม่ถูกแตะ`, {
        duration: 10_000,
        action: { label: 'เลิกทำ', onClick: () => void restoreEvent(qc, result.eventId, result.title) },
      });
      // นำออกจากการ์ดในรายการ: อยู่หน้าเดิม (การ์ดหายไปเอง) · นำออกจากหน้าของกิจกรรมนั้น: หน้านั้นไม่มีแล้ว จึงกลับไปรายการกิจกรรม
      // (แทนที่ history ของหน้านั้น — ย้อนกลับแล้วไม่ไปเจอหน้าของกิจกรรมที่เพิ่งนำออก)
      if (!options.stay) void navigate(list, { replace: true });
    },
    onError: (error) => toast.error(errorMessage(error)),
  });

  const removeMissing = useMutation({
    mutationFn: () => call('remove_missing_photos', { eventId: event.id }),
    onSuccess: (result) => {
      setAsking(null);
      invalidatePeopleData(qc);
      const found = result.foundAgain > 0 ? ` · พบไฟล์ของอีก ${formatCount(result.foundAgain)} รูปแล้ว จึงไม่ได้นำออก` : '';
      // อ่านไม่ได้ ≠ ไม่มีไฟล์: บอกให้รู้ว่ามีรูปที่แอปตรวจไม่ได้และไม่ได้แตะ
      const unchecked = result.unchecked > 0 ? ` · ตรวจไฟล์ของ ${formatCount(result.unchecked)} รูปไม่ได้ (อาจไม่มีสิทธิ์อ่าน) จึงไม่ได้นำออก` : '';
      if (result.removed > 0) toast.success(`นำ ${formatCount(result.removed)} รูปที่ไม่พบไฟล์ออกจากคลังแล้ว เหลือ ${formatCount(result.remaining)} รูป${found}${unchecked}`);
      else if (result.unchecked > 0) toast.warning(`ไม่ได้นำรูปใดออก${unchecked}${found}`);
      else toast.info(`ไม่มีรูปที่ไฟล์หาย ไฟล์ของทุกรูปใน${noun}นี้อยู่ครบ${found}`);
    },
    onError: (error) => {
      setAsking(null);
      toast.error(errorMessage(error));
    },
  });

  const dialogs = (
    <>
      <ConfirmDialog
        open={asking === 'event'}
        onOpenChange={(open) => !open && !removeEvent.isPending && setAsking(null)}
        title={`นำ “${event.title}” ออกจากคลัง?`}
        description={
          <ul className="list-disc space-y-1.5 pl-5" data-testid="event-remove-effects">
            {event.kind === 'event' ? (
              <>
                <li>รูป {formatCount(event.photoCount)} รูปของกิจกรรมนี้จะไม่อยู่ในผลค้นหา หน้าบุคคล และคิวตรวจสอบใบหน้า</li>
                <li>ไม่ลบไฟล์ในเครื่อง และชื่อบุคคลที่ตั้งไว้บนรูปเหล่านี้ถูกเก็บไว้</li>
                <li>นำกลับได้ที่ กิจกรรม › กิจกรรมที่นำออก หรือเพิ่มโฟลเดอร์เดิมอีกครั้ง</li>
              </>
            ) : (
              <>
                <li>ไม่ลบไฟล์ในเครื่อง การคัดและการแต่งที่ทำไว้ถูกเก็บไว้</li>
                <li>นำกลับได้ที่ งานแต่งภาพ › ที่นำออก หรือเปิดโฟลเดอร์เดิมอีกครั้ง</li>
              </>
            )}
            {event.sourceOffline && <li>โฟลเดอร์นี้อยู่ในไดรฟ์ที่ไม่ได้ต่ออยู่ ไม่ต้องนำออก — ต่อไดรฟ์กลับแล้วใช้ได้ตามเดิม</li>}
          </ul>
        }
        confirmLabel="นำออกจากคลัง"
        tone="danger"
        busy={removeEvent.isPending}
        onConfirm={() => removeEvent.mutate()}
      />
      <ConfirmDialog
        open={asking === 'missing'}
        onOpenChange={(open) => !open && !removeMissing.isPending && setAsking(null)}
        title="นำรูปที่ไม่พบไฟล์ออกจากคลัง?"
        description={
          <ul className="list-disc space-y-1.5 pl-5" data-testid="event-remove-missing-effects">
            <li>แอปจะตรวจไฟล์ของทุกรูปใน{noun}นี้ตอนนี้ แล้วนำออกเฉพาะรูปที่ไม่พบไฟล์ รูปที่ยังมีไฟล์ไม่ถูกแตะ</li>
            <li>ไม่ลบไฟล์ใด และชื่อบุคคลบนรูปที่นำออกถูกเก็บไว้</li>
            <li>ถ้าไฟล์กลับมาที่เดิม กด “ตรวจรูปใหม่” รูปจะกลับเข้าคลังพร้อมชื่อบุคคลเดิม</li>
          </ul>
        }
        confirmLabel="ตรวจแล้วนำออก"
        tone="danger"
        busy={removeMissing.isPending}
        onConfirm={() => removeMissing.mutate()}
      />
    </>
  );

  return { askRemoveEvent: () => setAsking('event'), askRemoveMissing: () => setAsking('missing'), dialogs };
}

export type RemovalApi = ReturnType<typeof useRemoveFromLibrary>;

/** ห่อหน้ากิจกรรมหลังโหลดข้อมูลแล้ว: ให้ปุ่มในหน้าและกล่องยืนยันใช้สถานะชุดเดียวกัน (hook เรียกหลัง early return ไม่ได้) */
export function RemoveFromLibrary({ event, children }: { event: EventSummary; children: (removal: RemovalApi) => ReactNode }) {
  const removal = useRemoveFromLibrary(event);
  return (
    <>
      {children(removal)}
      {removal.dialogs}
    </>
  );
}

/** คำสั่งที่เปลี่ยนว่าโฟลเดอร์นี้เป็นกิจกรรมหรืองานแต่งภาพ และงานเสร็จหรือยัง — ใช้ทั้งเมนูของหน้าและของการ์ด */
function KindItems({ event }: { event: EventSummary }) {
  const move = useMoveEvents();
  const finish = useFinishJob();
  if (event.kind === 'event') {
    return (
      <MenuItem icon={<SlidersHorizontal />} onSelect={() => move.mutate({ events: [event], kind: 'edit' })} data-testid="event-to-job">
        ย้ายไปงานแต่งภาพ
      </MenuItem>
    );
  }
  const finished = event.finishedAt !== null;
  return (
    <>
      <MenuItem icon={finished ? <RotateCcw /> : <CircleCheck />} onSelect={() => finish.mutate({ event, finished: !finished })} data-testid="job-finish">
        {finished ? 'กลับมาทำต่อ' : 'ทำเสร็จแล้ว'}
      </MenuItem>
      <MenuItem icon={<Folder />} onSelect={() => move.mutate({ events: [event], kind: 'event' })} data-testid="job-to-event">
        ย้ายไปกิจกรรม
      </MenuItem>
    </>
  );
}

/** เมนู ⋮ ของหน้ากิจกรรม: คำสั่งที่ใช้ไม่บ่อยและเอาของออกจากคลัง */
export function EventMoreMenu({ event, onRemoveEvent, onRemoveMissing }: { event: EventSummary; onRemoveEvent: () => void; onRemoveMissing: () => void }) {
  const noun = KIND[event.kind].noun;
  return (
    <Menu>
      <MenuTrigger asChild>
        <IconButton label={`คำสั่งเพิ่มเติมของ${noun}นี้`} data-testid="event-more">
          <EllipsisVertical className="size-[18px]" aria-hidden />
        </IconButton>
      </MenuTrigger>
      <MenuContent align="end">
        <KindItems event={event} />
        <MenuSeparator />
        {event.sourceAvailable && (
          <MenuItem icon={<ImageMinus />} onSelect={onRemoveMissing} data-testid="event-remove-missing">
            นำรูปที่ไม่พบไฟล์ออก…
          </MenuItem>
        )}
        <MenuItem tone="danger" icon={<FolderMinus />} onSelect={onRemoveEvent} data-testid="event-remove">
          นำ{noun}ออกจากคลัง…
        </MenuItem>
      </MenuContent>
    </Menu>
  );
}

/**
 * เมนู ⋮ บนการ์ดกิจกรรม (รายการกิจกรรม · หน้าหลัก · แท็บกิจกรรมของบุคคล): นำกิจกรรมออกจากคลังได้โดยไม่ต้องเปิดเข้าไปก่อน
 * วางทับมุมขวาบนของภาพปก — พ่อของมันต้องเป็น `group relative` · เห็นตลอดเมื่อโฟลเดอร์ต้นทางไม่อยู่หรือมีรูปที่ไฟล์หาย
 * (คือการ์ดที่ผู้ใช้มักอยากนำออก · `attention` = ผู้เรียกรู้เพิ่มว่าการ์ดนี้ต้องจัดการ เช่นรูปปกของบุคคลในกิจกรรมนี้หาย)
 * การ์ดอื่นเห็นเมื่อชี้หรือ focus เพื่อไม่ให้ทั้งหน้ารกด้วยปุ่มเดียวกันทุกใบ
 *
 * `cover` = การ์ดนี้แสดงภาพปกของกิจกรรม จึงเปลี่ยนภาพปกจากเมนูได้ (การ์ดในหน้าบุคคลใช้รูปของคนนั้นเป็นปก ไม่ใช่ภาพปกของกิจกรรม)
 */
export function EventCardMenu({ event, attention, cover = true }: { event: EventSummary; attention?: boolean; cover?: boolean }) {
  const removal = useRemoveFromLibrary(event, { stay: true });
  const [pickingCover, setPickingCover] = useState(false);
  const [tagging, setTagging] = useState(false);
  const always = attention || !event.sourceAvailable || hasMissingPhotos(event);
  return (
    <>
      <div
        className={cn(
          'absolute top-2 right-2 transition-opacity',
          !always && 'opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 has-[[data-state=open]]:opacity-100',
        )}
      >
        <Menu>
          <MenuTrigger asChild>
            <IconButton
              label={`คำสั่งของ${KIND[event.kind].noun} ${event.title}`}
              size="sm"
              data-testid="event-card-more"
              className="bg-black/60 text-white backdrop-blur-sm hover:bg-black/80 hover:text-white"
            >
              <EllipsisVertical className="size-[18px]" aria-hidden />
            </IconButton>
          </MenuTrigger>
          <MenuContent align="end">
            {cover && event.photoCount > 0 && (
              <MenuItem icon={<ImageIcon />} onSelect={() => setPickingCover(true)} data-testid="event-card-cover">
                เปลี่ยนภาพปก…
              </MenuItem>
            )}
            {event.kind === 'event' && (
              <MenuItem icon={<Tag />} onSelect={() => setTagging(true)} data-testid="event-card-tags">
                ป้าย…
              </MenuItem>
            )}
            <KindItems event={event} />
            <MenuSeparator />
            {/* โฟลเดอร์ยังอยู่แต่บางรูปถูกลบ (ภาพปกหายทั้งที่ไม่มีป้าย "โฟลเดอร์ไม่พร้อม"): นำเฉพาะรูปที่ไม่พบไฟล์ออก */}
            {event.sourceAvailable && (
              <MenuItem icon={<ImageMinus />} onSelect={removal.askRemoveMissing} data-testid="event-card-remove-missing">
                นำรูปที่ไม่พบไฟล์ออก…
              </MenuItem>
            )}
            <MenuItem tone="danger" icon={<FolderMinus />} onSelect={removal.askRemoveEvent} data-testid="event-card-remove">
              นำ{KIND[event.kind].noun}ออกจากคลัง…
            </MenuItem>
          </MenuContent>
        </Menu>
      </div>
      {removal.dialogs}
      <CoverPickerDialog event={event} open={pickingCover} onOpenChange={setPickingCover} />
      <EventTagsDialog event={event} open={tagging} onOpenChange={setTagging} />
    </>
  );
}
