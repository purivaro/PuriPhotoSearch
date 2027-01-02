import { useCallback, useEffect, useId, useMemo, useRef, useState, type ReactNode } from 'react';
import { useMutation } from '@tanstack/react-query';
import { useLocation } from 'react-router';
import { toast } from 'sonner';
import { ListChecks, Upload, X } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { errorMessage, formatCount } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import { useSelectAll, useViewer, useViewingPhotoId, type PickedPhotos } from '@/app/navigation';
import type { EditSource } from '@/stores/editClipboard';
import { useUi } from '@/stores/ui';
import { ErrorState, LoadingBlock } from '@/components/ui/Feedback';
import { ExportDialog } from '@/features/export/ExportDialog';
import { ShrinkDialog } from '@/features/export/ShrinkDialog';
import { ApplyPresetDialog } from './ApplyPresetDialog';
import { GenerateDialog } from '@/features/assistant/GenerateDialog';
import { MatchStyleDialog } from '@/features/assistant/MatchStyleDialog';
import { PasteEditDialog } from './PasteEditDialog';
import type { Coverage, Id, PhotoFlag, PhotoResult } from '@/lib/ipc/types';
import { usePhotoList, type PhotoQuery } from '@/lib/queries';
import { PhotoGrid } from './PhotoGrid';
import { FLAG_LABEL, useSetPhotoFlags } from './PhotoFlags';
import { SelectionBar } from './SelectionBar';
import { ThumbSizeSlider } from './ThumbSizeSlider';
import { ViewToggle } from './ViewToggle';
import { EMPTY_SELECTION, isSelected, selectBetween, selectSnapshot, selectionCount, togglePicked, toSelectionSpec, without, type Selection } from './selection';

export interface PhotoResultsMeta {
  total: number;
  loaded: number;
  coverage: Coverage | null;
  /** กำลังโหลดผลของเงื่อนไขใหม่/รีเฟรช */
  refreshing: boolean;
  /** แต่งทีละรูป: เปิดรูปแรกของผลในหน้าแต่งภาพ แล้วไปทีละรูปตามลำดับนี้ (null = ไม่มีรูป) */
  startEditing: (() => void) | null;
}

interface PhotoResultsProps {
  query: PhotoQuery;
  /** ชื่อชุดผลสำหรับ screen reader */
  label: string;
  /** ข้อความปุ่มย้อนกลับในตัวดูภาพ */
  originLabel: string;
  showEvent?: boolean;
  /** ตัวแทนของ "เงื่อนไข": เมื่อเปลี่ยน ชุดที่เลือกไว้จะถูกล้างพร้อมแจ้งผู้ใช้ */
  selectionKey: string;
  /** แสดงเมื่อไม่มีรูปตามเงื่อนไข */
  empty: ReactNode;
  /** แถวสรุปเหนือ grid (จำนวนผล, ความครบถ้วน) */
  summary?: (meta: PhotoResultsMeta) => ReactNode;
  /** ปุ่มเพิ่มในแถบเลือกหลายรูป; `photos` คือรูปที่ติ๊กเลือกเอง หรือ null เมื่อเลือกแบบ "ผลทั้งหมด" (ไม่ได้โหลดครบ) */
  selectionActions?: (ctx: { photos: PhotoResult[] | null; clear: () => void }) => ReactNode;
  /** แสดงแถบปรับขนาดรูปในแถวหัว (ปิดได้เมื่อหน้านั้นวางแถบไว้ในแถบเครื่องมือของตัวเอง) */
  sizeControl?: boolean;
  /** secondary = หน้านั้นมีปุ่มหลักของตัวเองแล้ว (งานแต่งภาพ: ส่งออกเป็นกิจกรรม) */
  exportVariant?: 'primary' | 'secondary';
  /** "แต่งรูปของคนนี้": เมื่อผลของเงื่อนไขปัจจุบันโหลดเสร็จ เปิดรูปแรกในหน้าแต่งภาพ แล้วแจ้งว่าเปิดได้หรือไม่ (ไม่มีรูปเหลือ) */
  autoEdit?: boolean;
  onAutoEditHandled?: (opened: boolean) => void;
}

/** รูปที่ดูล่าสุดของแต่ละหน้า (จำจนปิดแอป): ปุ่ม "ดูรูปใหญ่" เปิดรูปนั้นต่อ */
const lastViewed = new Map<string, Id>();

/** พื้นที่ที่เห็นการ์ดได้จริง: ใต้แถบบนของหน้า และเหนือแถบเลือกหลายรูปที่ลอยอยู่ข้างล่าง */
function clearArea(inside: Element): { top: number; bottom: number } {
  const page = inside.closest('[data-page-scroll]');
  const area = page?.getBoundingClientRect() ?? { top: 0, bottom: window.innerHeight };
  const header = page?.querySelector('[data-testid="page-header"]')?.getBoundingClientRect().bottom ?? area.top;
  const bar = page?.querySelector('[data-testid="selection-bar"]')?.getBoundingClientRect().top ?? area.bottom;
  return { top: header, bottom: Math.min(area.bottom, bar) };
}

/**
 * ผลรูปหนึ่งชุด: โหลด/ผิดพลาด/ว่าง → grid → แถบเลือกหลายรูป → ส่งออก → เปิดตัวดูภาพตามลำดับผลเดิม
 * ใช้ร่วมกันในหน้ากิจกรรม บุคคล และค้นหา เพื่อให้พฤติกรรมการเลือกและเปิดรูปตรงกันทุกหน้า
 */
export function PhotoResults({ query, label, originLabel, showEvent, selectionKey, empty, summary, selectionActions, sizeControl = true, exportVariant = 'primary', autoEdit, onAutoEditHandled }: PhotoResultsProps) {
  const list = usePhotoList(query);
  const viewer = useViewer();
  const [selection, setSelection] = useState<Selection>(EMPTY_SELECTION);
  const [exporting, setExporting] = useState(false);
  // ส่งออกทั้งชุดผลจากปุ่มในแถวหัว (ไม่ต้องติ๊กเลือกก่อน) · null = ส่งออกรูปที่เลือกไว้
  const [exportAll, setExportAll] = useState<Selection | null>(null);
  const [shrinking, setShrinking] = useState(false);
  const [pasting, setPasting] = useState(false);
  // "แต่งเหมือนรูปนี้" จากตัวดูภาพ: วางการแต่งของรูปนั้นให้รูปอื่นที่เลือก · null = วางการแต่งที่คัดลอกไว้
  const [matchFrom, setMatchFrom] = useState<{ photoId: Id; source: EditSource } | null>(null);
  const [applyingPreset, setApplyingPreset] = useState(false);
  const [generating, setGenerating] = useState(false);
  const [matching, setMatching] = useState(false);
  const selectionRef = useRef(selection);
  selectionRef.current = selection;
  // คัดรูปที่เลือก (คีย์ P / X / U ใน grid หรือเมนูในแถบเลือก) — ที่เลือกไว้ยังอยู่ ส่งออกต่อได้
  const setFlags = useSetPhotoFlags();
  const flagSelected = (flag: PhotoFlag | null) => {
    const count = selectionCount(selectionRef.current);
    if (count === 0) return;
    setFlags.mutate(
      { selection: toSelectionSpec(selectionRef.current), flag },
      { onSuccess: () => toast.success(flag ? `${FLAG_LABEL[flag]} ${formatCount(count)} รูปแล้ว` : `ล้างการคัด ${formatCount(count)} รูปแล้ว`, { id: 'photo-flags' }) },
    );
  };

  // ผลทั้งหมดของเงื่อนไขปัจจุบัน ณ ตอนนี้ รวมรูปที่ยังไม่ได้โหลดในตาราง
  const snapshot = useMutation({ mutationFn: () => call('create_selection', query), onError: (error) => toast.error(errorMessage(error)) });
  const selectAll = () =>
    snapshot.mutate(undefined, {
      // แถบเลือกบอกจำนวนและขอบเขตเอง (ข้อความเด้งเคยบังปุ่มในแถบ)
      onSuccess: (r) => setSelection(selectSnapshot(r.selectionToken, r.count)),
    });
  const exportSelected = useCallback(() => {
    setExportAll(null);
    setExporting(true);
  }, []);
  const exportEverything = () =>
    snapshot.mutate(undefined, {
      onSuccess: (r) => {
        setExportAll(selectSnapshot(r.selectionToken, r.count));
        setExporting(true);
      },
    });

  // ตารางตามรูปที่กำลังดูในตัวดูภาพไปด้วย (อยู่ข้างหลัง): ปิดทางไหนก็กลับมาเห็นรูปที่ดูล่าสุด ไม่ใช่รูปที่เปิดเข้าไปตอนแรก
  const page = useLocation().pathname;
  const gridBox = useRef<HTMLDivElement>(null);
  const viewing = useViewingPhotoId();
  const viewed = useRef<Id | null>(null);
  const { returnTo } = viewer;
  useEffect(() => {
    const cardOf = (id: Id) => gridBox.current?.querySelector<HTMLElement>(`[data-photo-id="${CSS.escape(id)}"]`);
    const reveal = (id: Id) => {
      const card = cardOf(id);
      if (!card) return;
      const box = card.getBoundingClientRect();
      const area = clearArea(card);
      if (box.top < area.top || box.bottom > area.bottom) card.scrollIntoView({ block: 'center' });
    };
    if (viewing) {
      viewed.current = viewing;
      lastViewed.set(page, viewing);
      const button = cardOf(viewing)?.querySelector<HTMLElement>('[data-testid="photo-card-open"]');
      if (button) returnTo(button);
      // กด ← → รัว ๆ: เลื่อนครั้งเดียวเมื่อหยุด
      const timer = window.setTimeout(() => reveal(viewing), 200);
      return () => window.clearTimeout(timer);
    }
    if (viewed.current) reveal(viewed.current);
    viewed.current = null;
  }, [viewing, page, returnTo]);

  const lastKey = useRef(selectionKey);
  useEffect(() => {
    if (lastKey.current === selectionKey) return;
    lastKey.current = selectionKey;
    if (selectionCount(selectionRef.current) > 0) {
      // ไม่ส่งออกรูปที่ผู้ใช้มองไม่เห็นแล้วโดยไม่บอก
      setSelection(EMPTY_SELECTION);
      toast.info('ล้างรูปที่เลือกไว้แล้ว เพราะเงื่อนไขของผลเปลี่ยน');
    }
  }, [selectionKey]);

  // ตัวดูภาพที่เปิดจากชุดผลนี้เดินต่อได้เกินหน้าที่โหลดไว้: โหลดเพิ่มแล้วส่งลำดับใหม่ให้
  const owner = useId();
  const { hasNextPage, isFetchingNextPage, fetchNextPage, items, total } = list;
  const requestMore = useRef<() => void>(() => {});
  requestMore.current = () => {
    if (hasNextPage && !isFetchingNextPage) void fetchNextPage();
  };
  const flags = useMemo(() => new Map(items.flatMap((p) => (p.flag ? [[p.id, p.flag] as const] : []))), [items]);
  const versions = useMemo(() => new Map(items.map((p) => [p.id, p.editId ?? p.revisionId])), [items]);
  // รูปที่เลือกไว้ ใช้ต่อในตัวดูภาพและหน้าแต่งภาพได้ (แถวภาพย่อ) — ชุดเดียวกับที่ติ๊กในตาราง
  const order = useRef(items);
  order.current = items;
  const picked = useMemo<PickedPhotos>(
    () => ({
      count: selectionCount(selection),
      has: (id) => isSelected(selection, id),
      toggle: (id, viewing) => setSelection((s) => togglePicked(s, id, viewing)),
      range: (viewing, to) => setSelection(selectBetween(order.current.map((p) => p.id), viewing, to)),
      clear: () => setSelection(EMPTY_SELECTION),
      exportAll: exportSelected,
      matchEdit: (viewing, source) => {
        setMatchFrom({ photoId: viewing, source });
        setPasting(true);
      },
    }),
    [selection, exportSelected],
  );
  useSelectAll(() => {
    if (items.length > 0 && !snapshot.isPending) selectAll();
  }, owner);
  const sync = viewer.sync;
  useEffect(() => {
    sync(owner, { ids: items.map((p) => p.id), total, flags, versions, picked, requestMore: hasNextPage ? () => requestMore.current() : undefined });
  }, [sync, owner, items, total, flags, versions, picked, hasNextPage]);

  // เปิดรูปตามลำดับของผลชุดนี้ (edit = เปิดมาที่หน้าแต่งภาพ แล้วไปต่อด้วย ← → ได้ทั้งชุด · โหมดแต่งภาพที่ค้างไว้ก็เปิดต่อ)
  const openPhoto = (photo: PhotoResult, edit = useUi.getState().photoEditing) =>
    viewer.open(photo.id, { ids: items.map((p) => p.id), originLabel, total, owner, flags, versions, picked, requestMore: hasNextPage ? () => requestMore.current() : undefined, edit });
  // "ดูรูปใหญ่": ต่อจากรูปที่ดูล่าสุดของหน้านี้ · ยังไม่เคยดู (หรือรูปนั้นไม่อยู่ในผลแล้ว) = รูปแรก
  const openLarge = () => {
    const photo = items.find((p) => p.id === lastViewed.get(page)) ?? items[0];
    if (photo) openPhoto(photo);
  };
  const first = items[0];
  const startEditing = first ? () => openPhoto(first, true) : null;

  // "แต่งรูปของคนนี้": รอผลของเงื่อนไขใหม่ (ไม่ใช่ข้อมูลเก่าในแคช) แล้วเปิดรูปแรก
  const handled = useRef(onAutoEditHandled);
  handled.current = onAutoEditHandled;
  const settled = !list.isPending && !list.isFetching;
  useEffect(() => {
    if (!autoEdit || !settled) return;
    startEditing?.();
    handled.current?.(Boolean(startEditing));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [autoEdit, settled]);

  const meta: PhotoResultsMeta = {
    total: list.total,
    loaded: list.items.length,
    coverage: list.coverage,
    refreshing: list.isFetching && !list.isFetchingNextPage,
    startEditing,
  };

  // แถวหัว: สรุปผลของแต่ละหน้า + ขนาดรูปและสลับไปดูรูปใหญ่ (แสดงเมื่อมีรูป)
  const selected = selectionCount(selection);
  const header = (hasPhotos: boolean) => {
    const content = summary?.(meta);
    if (!hasPhotos) return content ? <div className="mb-3">{content}</div> : null;
    return (
      <div className="mb-3 flex flex-wrap items-center gap-x-4 gap-y-2">
        <div className="min-w-[min(100%,20rem)] flex-1">{content}</div>
        {/* เลือกทั้งหมดและส่งออกเห็นตั้งแต่แรก ไม่ต้องติ๊กรูปก่อนแถบเลือกจึงจะขึ้น */}
        <div className="ml-auto flex items-center gap-2">
          {selected >= list.total ? (
            <Button size="sm" icon={<X className="size-4" aria-hidden />} onClick={() => setSelection(EMPTY_SELECTION)} data-testid="results-select-none">
              ล้างที่เลือก
            </Button>
          ) : (
            <Button size="sm" icon={<ListChecks className="size-4" aria-hidden />} busy={snapshot.isPending} onClick={selectAll} data-testid="results-select-all">
              เลือกทั้งหมด
            </Button>
          )}
          <Button
            size="sm"
            variant={exportVariant}
            icon={<Upload className="size-4" aria-hidden />}
            disabled={snapshot.isPending}
            onClick={selected > 0 ? exportSelected : exportEverything}
            title={selected > 0 ? 'ส่งออกสำเนาของรูปที่เลือก' : 'ส่งออกสำเนาของทุกรูปตามตัวกรองตอนนี้'}
            data-testid="results-export"
          >
            ส่งออก {formatCount(selected || list.total)} รูป
          </Button>
        </div>
        {sizeControl && <ThumbSizeSlider />}
        <ViewToggle view="grid" onChange={openLarge} />
      </div>
    );
  };

  if (list.isPending) {
    return (
      <>
        {header(false)}
        <LoadingBlock label="กำลังโหลดรูป…" />
      </>
    );
  }
  if (list.isError && list.items.length === 0) {
    return <ErrorState error={list.error} title="โหลดรูปไม่สำเร็จ" onRetry={() => void list.refetch()} />;
  }
  if (list.items.length === 0) {
    return (
      <>
        {header(false)}
        {empty}
      </>
    );
  }

  const ids = list.items.map((p) => p.id);
  const count = selected;
  const exported = exportAll ?? selection;
  const pasteTo = matchFrom ? without(selection, matchFrom.photoId) : selection;
  // รูปแรกที่เลือกไว้ (ในลำดับที่เห็น) ใช้เป็นตัวอย่างลายน้ำ
  const previewPhotoId = list.items.find((p) => isSelected(exported, p.id))?.id ?? null;
  return (
    <>
      {header(true)}
      <div ref={gridBox}>
        <PhotoGrid
          items={list.items}
          label={label}
          selection={selection}
          onSelectionChange={setSelection}
          onOpen={(photo) => openPhoto(photo)}
          hasMore={Boolean(list.hasNextPage)}
          loadingMore={list.isFetchingNextPage}
          onLoadMore={() => requestMore.current()}
          showEvent={showEvent}
          total={list.total}
          onFlag={flagSelected}
        />
      </div>
      {list.isError && <ErrorState compact error={list.error} title="โหลดรูปเพิ่มไม่สำเร็จ" onRetry={() => void list.fetchNextPage()} />}
      <SelectionBar
        selection={selection}
        onSelectionChange={setSelection}
        loadedIds={ids}
        total={list.total}
        onSelectAll={selectAll}
        selectingAll={snapshot.isPending}
        onExport={exportSelected}
        onShrink={() => setShrinking(true)}
        onPasteEdit={() => {
          setMatchFrom(null);
          setPasting(true);
        }}
        onApplyPreset={() => setApplyingPreset(true)}
        onGenerate={() => setGenerating(true)}
        onMatchStyle={() => setMatching(true)}
        onFlag={flagSelected}
        actions={selectionActions?.({
          photos: selection.kind === 'explicit' ? list.items.filter((p) => selection.ids.has(p.id)) : null,
          clear: () => setSelection(EMPTY_SELECTION),
        })}
      />
      <ExportDialog open={exporting} onOpenChange={setExporting} selection={toSelectionSpec(exported)} count={selectionCount(exported)} previewPhotoId={previewPhotoId} />
      <ShrinkDialog open={shrinking} onOpenChange={setShrinking} selection={toSelectionSpec(selection)} count={count} />
      <PasteEditDialog open={pasting} onOpenChange={setPasting} selection={toSelectionSpec(pasteTo)} count={selectionCount(pasteTo)} source={matchFrom?.source} />
      <ApplyPresetDialog open={applyingPreset} onOpenChange={setApplyingPreset} selection={toSelectionSpec(selection)} count={count} />
      <GenerateDialog open={generating} onOpenChange={setGenerating} selection={toSelectionSpec(selection)} count={count} />
      <MatchStyleDialog open={matching} onOpenChange={setMatching} selection={toSelectionSpec(selection)} count={count} />
    </>
  );
}
