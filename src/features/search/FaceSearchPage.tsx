import { useEffect, useMemo, type ReactNode } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Link, useSearchParams } from 'react-router';
import { CircleCheck, ImageUp, Info, RefreshCw, ScanFace, ScanSearch, SearchX, Sparkles, TriangleAlert } from 'lucide-react';
import { useFolderChooser } from '@/app/FolderChooser';
import { Page, PageHeader, useDocumentTitle } from '@/app/PageLayout';
import { Button } from '@/components/ui/Button';
import { EmptyState, ErrorState, InlineNotice, LoadingBlock, Spinner, StatusBadge } from '@/components/ui/Feedback';
import { FaceModelNotice } from '@/features/faces/FaceModelNotice';
import { FaceAvatar } from '@/features/people/FaceAvatar';
import { PhotoResults } from '@/features/photos/PhotoResults';
import { cn } from '@/lib/cn';
import { formatCount } from '@/lib/format';
import { assetPath, call, IpcError } from '@/lib/ipc/client';
import type { FaceQuery, FaceSearch } from '@/lib/ipc/types';
import { PHOTO_PAGE_SIZE, useCapabilities, type PhotoQuery } from '@/lib/queries';
import { DateFilter, EventChips, EventFilter } from './SearchPage';
import { hasDateFilter, parseFilters, type SearchFilters } from './searchParams';

/** สิ่งที่ใช้ค้น: ใบหน้าหนึ่งใบในภาพตัวอย่างนอกคลัง หรือใบหน้าหนึ่งใบในคลัง */
type Target = { queryId: string; faceIndex: number } | { faceId: string };

const SCOPE_KEYS = ['e', 'df', 'from', 'to', 'unk'] as const;

/** ลิงก์ค้นรูปที่มีใบหน้าคล้ายใบหน้าในคลังใบนี้ */
export function faceSearchPath(faceId: string): string {
  return `/search/face?face=${encodeURIComponent(faceId)}`;
}

/**
 * S07 — ค้นด้วยใบหน้าตัวอย่าง (DECISIONS ข้อ 47): หารูปที่มีใบหน้าคล้ายตัวอย่าง เมื่อยังไม่รู้ชื่อหรือยังไม่ได้ตั้งชื่อบุคคล
 * สิ่งที่ค้นอยู่ใน URL (`q` + `f` = ภาพตัวอย่างกับใบหน้าที่เลือก, `face` = ใบหน้าในคลัง) — ภาพตัวอย่างเองอยู่ในหน่วยความจำของแอปเท่านั้น
 */
export function FaceSearchPage() {
  useDocumentTitle('ค้นด้วยใบหน้า');
  const qc = useQueryClient();
  const choose = useFolderChooser();
  const capabilities = useCapabilities();
  const engine = capabilities.data?.faceAnalysis;
  const [params, setParams] = useSearchParams();

  const queryId = params.get('q');
  const faceId = params.get('face');
  const rawIndex = params.get('f');
  const faceIndex = rawIndex !== null && /^\d+$/.test(rawIndex) ? Number(rawIndex) : null;
  const target = useMemo<Target | null>(
    () => (faceId ? { faceId } : queryId && faceIndex !== null ? { queryId, faceIndex } : null),
    [faceId, queryId, faceIndex],
  );
  const scope = useMemo(() => parseFilters(params), [params]);

  /** เปลี่ยนสิ่งที่ค้น (คงตัวกรองกิจกรรม/วันที่ไว้) */
  const go = (next: Target | { queryId: string } | null, replace = false) => {
    const out = new URLSearchParams();
    for (const key of SCOPE_KEYS) {
      const value = params.get(key);
      if (value) out.set(key, value);
    }
    if (next && 'faceId' in next) out.set('face', next.faceId);
    if (next && 'queryId' in next) {
      out.set('q', next.queryId);
      if ('faceIndex' in next) out.set('f', String(next.faceIndex));
    }
    setParams(out, { replace });
  };
  const updateScope = (patch: Partial<SearchFilters>) => {
    const next = { ...scope, ...patch };
    const out = new URLSearchParams(params);
    for (const key of SCOPE_KEYS) out.delete(key);
    if (next.eventIds.length) out.set('e', next.eventIds.join(','));
    if (hasDateFilter(next)) {
      if (next.dateField === 'event_date') out.set('df', 'event_date');
      if (next.from) out.set('from', next.from);
      if (next.to) out.set('to', next.to);
      if (next.includeUnknownDate) out.set('unk', '1');
    }
    setParams(out, { replace: true });
  };
  const scoped = scope.eventIds.length > 0 || hasDateFilter(scope);

  const prepare = useMutation({
    mutationFn: (path: string) => call('prepare_face_query', { path }),
    onSuccess: (found) => {
      qc.setQueryData(['face-query', found.queryId], found);
      // ภาพที่มีใบหน้าเดียวค้นได้เลย; หลายใบหน้าต้องให้ผู้ใช้เลือกเอง (ไม่เลือกคนที่ใหญ่ที่สุดให้)
      go(found.faces.length === 1 ? { queryId: found.queryId, faceIndex: 0 } : { queryId: found.queryId });
    },
  });
  // ข้อความ "ใช้ภาพนี้ไม่ได้" เป็นของการเลือกครั้งนั้น: เมื่อสิ่งที่ค้นเปลี่ยนไปแล้ว ต้องไม่ค้างอยู่ใต้ตัวอย่างอื่น
  const resetPrepare = prepare.reset;
  useEffect(() => resetPrepare(), [resetPrepare, queryId, faceId, faceIndex]);
  const pick = async () => {
    const path = await choose({ title: 'เลือกภาพตัวอย่าง', hint: 'ไฟล์ JPEG หรือ PNG ที่เห็นใบหน้าของคนที่ต้องการหา', kind: 'image' });
    if (path) prepare.mutate(path);
  };

  const sample = useQuery({
    queryKey: ['face-query', queryId],
    queryFn: () => call('get_face_query', { queryId: queryId as string }),
    enabled: Boolean(queryId),
    staleTime: Infinity,
    retry: false,
  });
  // ผลค้นอยู่กับแอปครั้งละชุดเดียว: ไม่เก็บผลเก่าไว้ใช้ซ้ำ (gcTime 0) และไม่ค้นใหม่เองเมื่อสลับหน้าต่าง (token เปลี่ยน = ชุดที่เลือกไว้ถูกล้าง)
  const search = useQuery({
    queryKey: ['face-search', target],
    queryFn: () => call('run_face_search', target as Target),
    enabled: Boolean(target),
    staleTime: Infinity,
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });

  const expired = [sample.error, search.error].some((e) => e instanceof IpcError && e.code === 'QUERY_EXPIRED');
  const pickButton = (label: string, primary = false) => (
    <Button variant={primary ? 'primary' : 'secondary'} size={primary ? 'lg' : 'md'} icon={<ImageUp className="size-4" aria-hidden />} busy={prepare.isPending} onClick={() => void pick()} data-testid="face-search-pick">
      {label}
    </Button>
  );

  const token = search.data?.token;
  const query = useMemo<PhotoQuery | null>(() => {
    if (!token) return null;
    const out: PhotoQuery = { personIds: [], personMode: 'all', eventIds: scope.eventIds, faceFilter: 'any', sort: 'similarity', limit: PHOTO_PAGE_SIZE, faceSearch: token };
    if (hasDateFilter(scope)) {
      out.date = { field: scope.dateField, includeUnknown: scope.includeUnknownDate };
      if (scope.from) out.date.from = scope.from;
      if (scope.to) out.date.to = scope.to;
    }
    return out;
  }, [token, scope]);

  let body: ReactNode;
  if (capabilities.isPending) {
    body = <LoadingBlock />;
  } else if (engine && !engine.available && !target) {
    // ยังไม่มีตัววิเคราะห์ใบหน้า: บอกเหตุและให้ติดตั้งจากตรงนี้ ไม่แสดงปุ่มที่กดแล้วใช้ไม่ได้
    body = (
      <div className="space-y-4" data-testid="face-search-unavailable">
        <InlineNotice tone="info" icon={<Info aria-hidden />}>
          ค้นด้วยใบหน้าต้องใช้ตัววิเคราะห์ใบหน้า — {engine.reason}
        </InlineNotice>
        {engine.state !== 'unsupported' && <FaceModelNotice variant="card" />}
      </div>
    );
  } else if (expired || (!target && !queryId)) {
    body = (
      <div className="rounded-card border border-line bg-surface shadow-card" data-testid="face-search-start">
        {expired && (
          <InlineNotice tone="warn" icon={<TriangleAlert aria-hidden />} className="m-4 mb-0">
            ภาพตัวอย่างก่อนหน้านี้ไม่อยู่แล้ว — แอปเก็บภาพตัวอย่างไว้เฉพาะระหว่างที่ค้น ไม่บันทึกลงคลัง เลือกภาพอีกครั้งได้เลย
          </InlineNotice>
        )}
        <EmptyState
          icon={<ScanSearch aria-hidden />}
          title="เลือกภาพที่เห็นใบหน้าของคนที่ต้องการหา"
          description="ใช้ไฟล์ JPEG หรือ PNG จากที่ใดก็ได้ในเครื่อง แอปจะหารูปในคลังที่มีใบหน้าคล้ายกัน ภาพตัวอย่างใช้เฉพาะตอนค้น ไม่ถูกเพิ่มเข้าคลังและไม่ถูกส่งออกนอกเครื่อง"
          action={pickButton('เลือกภาพตัวอย่าง', true)}
        />
        {prepare.isError && <PrepareError error={prepare.error} path={prepare.variables} className="px-4 pb-4" />}
        <p className="border-t border-line px-5 py-3 text-center text-[13.5px] text-muted">
          หรือเปิดรูปในคลัง เลือกใบหน้าในแผงด้านขวา แล้วเลือก “ค้นรูปที่มีหน้านี้” จากเมนู ⋮ ของใบหน้านั้น
        </p>
      </div>
    );
  } else {
    body = (
      <>
        <div className="mb-3 rounded-card border border-line bg-surface p-4 shadow-card" data-testid="face-search-sample">
          {faceId ? (
            <CatalogSample search={search.data} faceId={faceId} action={pickButton('ใช้ภาพตัวอย่างอื่น')} />
          ) : sample.isPending ? (
            <LoadingBlock label="กำลังเปิดภาพตัวอย่าง…" />
          ) : sample.isError ? (
            <ErrorState compact error={sample.error} title="เปิดภาพตัวอย่างไม่สำเร็จ" onRetry={() => void sample.refetch()} />
          ) : (
            <OutsideSample sample={sample.data} chosen={faceIndex} onChoose={(index) => go({ queryId: sample.data.queryId, faceIndex: index })} action={pickButton('ใช้ภาพตัวอย่างอื่น')} />
          )}
          {prepare.isError && <PrepareError error={prepare.error} path={prepare.variables} className="mt-4" />}
        </div>

        {target && search.isPending && <LoadingBlock label="กำลังเทียบกับใบหน้าในคลัง…" />}
        {target && search.isError && !expired && <ErrorState error={search.error} title="ค้นด้วยใบหน้านี้ไม่สำเร็จ" onRetry={() => void search.refetch()} />}
        {search.data && query && (
          <>
            <Findings search={search.data} scoped={scoped} refreshing={search.isFetching} onRefresh={() => void search.refetch()} />
            <div className="mb-3 flex flex-wrap items-center gap-2" role="group" aria-label="ขอบเขตของผล">
              <span className="text-sm text-muted">ดูเฉพาะ</span>
              <EventChips selected={scope.eventIds} onChange={(eventIds) => updateScope({ eventIds })} />
              <EventFilter selected={scope.eventIds} onChange={(eventIds) => updateScope({ eventIds })} />
              <DateFilter filters={scope} onChange={updateScope} />
              {scoped && (
                <Button size="sm" variant="ghost" className="h-9" onClick={() => updateScope({ eventIds: [], from: '', to: '', includeUnknownDate: false })} data-testid="face-search-clear-scope">
                  ล้างตัวกรอง
                </Button>
              )}
            </div>
            <PhotoResults
              query={query}
              label="รูปที่มีใบหน้าคล้ายตัวอย่าง"
              originLabel="กลับไปผลค้นด้วยใบหน้า"
              showEvent
              // ค้นซ้ำด้วยตัวอย่างเดิม (token ใหม่) ไม่ถือว่าเงื่อนไขเปลี่ยน
              selectionKey={JSON.stringify([target, scope.eventIds, scope.dateField, scope.from, scope.to, scope.includeUnknownDate])}
              summary={(meta) => (
                <div className="flex flex-wrap items-baseline gap-x-4 gap-y-1">
                  <p className="text-[16px] font-bold text-ink" aria-live="polite" data-testid="face-search-total">
                    {meta.refreshing && meta.total === 0 ? 'กำลังค้นหา…' : `พบ ${formatCount(meta.total)} รูปที่มีใบหน้าคล้ายตัวอย่าง`}
                  </p>
                  <p className="min-w-0 flex-1 text-[13.5px] text-muted">เรียงจากคล้ายมากไปน้อย · ป้ายบนรูปบอกระดับความใกล้เคียง ไม่ใช่โอกาสที่จะเป็นคนเดียวกัน</p>
                </div>
              )}
              empty={
                <EmptyState
                  icon={<SearchX aria-hidden />}
                  title={scoped ? 'ไม่พบใบหน้าที่ใกล้เคียงในขอบเขตนี้' : 'ไม่พบใบหน้าที่ใกล้เคียงในคลัง'}
                  description={
                    scoped
                      ? 'ลองเอาตัวกรองกิจกรรมหรือช่วงวันที่ออก หรือใช้ภาพตัวอย่างที่เห็นหน้าตรงและชัดกว่านี้'
                      : 'ลองใช้ภาพตัวอย่างที่เห็นหน้าตรงและชัดกว่านี้ แอปไม่สร้างชื่อบุคคลให้เองจากภาพตัวอย่าง'
                  }
                  action={
                    <>
                      {scoped && <Button onClick={() => updateScope({ eventIds: [], from: '', to: '', includeUnknownDate: false })}>ล้างตัวกรอง</Button>}
                      {pickButton('ใช้ภาพตัวอย่างอื่น')}
                    </>
                  }
                />
              }
            />
          </>
        )}
      </>
    );
  }

  return (
    <Page>
      <PageHeader title="ค้นด้วยใบหน้า" subtitle="หารูปที่มีใบหน้าคล้ายภาพตัวอย่าง แม้ยังไม่รู้ชื่อหรือยังไม่ได้ตั้งชื่อบุคคล" breadcrumb={[{ label: 'ค้นหารูป', to: '/search' }, { label: 'ค้นด้วยใบหน้า' }]} />
      {body}
    </Page>
  );
}

/** เหตุที่ใช้ภาพที่เลือกไม่ได้ พร้อมทางไปต่อ (ไม่พบหน้า · ไฟล์ไม่รองรับ · ตัววิเคราะห์ยังไม่พร้อม) */
/** ภาพที่เพิ่งเลือกใช้ไม่ได้: บอกชื่อไฟล์ด้วย เพราะตัวอย่างก่อนหน้า (ที่ยังใช้ได้) อาจยังแสดงอยู่เหนือข้อความนี้ */
function PrepareError({ error, path, className }: { error: unknown; path: string | undefined; className: string }) {
  const needsModel = error instanceof IpcError && error.code === 'MODEL_NOT_READY';
  const filename = path?.split(/[\\/]/).pop();
  return (
    <div className={cn('space-y-3', className)} data-testid="face-search-prepare-error">
      <InlineNotice tone="danger" icon={<TriangleAlert aria-hidden />}>
        {filename && <span className="font-semibold">ใช้ไฟล์ “{filename}” ไม่ได้ — </span>}
        {error instanceof Error ? error.message : 'ใช้ภาพนี้ไม่ได้ กรุณาลองภาพอื่น'}
      </InlineNotice>
      {needsModel && <FaceModelNotice variant="card" />}
    </div>
  );
}

/** ครอปของใบหน้าหนึ่งใบจากภาพตัวอย่าง (ขยายกรอบออกเล็กน้อยให้เห็นทั้งหน้า) — ตัดด้วย CSS จากภาพเดียวกัน ไม่มีไฟล์ครอปแยก */
function SampleFaceCrop({ sample, face }: { sample: FaceQuery; face: FaceQuery['faces'][number] }) {
  // กรอบสี่เหลี่ยมจัตุรัสในหน่วยพิกเซลของภาพเต็ม รอบจุดกลางใบหน้า
  const side = Math.max(face.bbox.w * sample.width, face.bbox.h * sample.height) * 1.5;
  const left = (face.bbox.x + face.bbox.w / 2) * sample.width - side / 2;
  const top = (face.bbox.y + face.bbox.h / 2) * sample.height - side / 2;
  return (
    <span className="relative block size-full overflow-hidden bg-sunken">
      <img
        src={assetPath(sample.previewAsset)}
        alt=""
        draggable={false}
        className="absolute max-w-none"
        style={{ width: `${(sample.width / side) * 100}%`, left: `${(-left / side) * 100}%`, top: `${(-top / side) * 100}%` }}
      />
    </span>
  );
}

/** ภาพตัวอย่างนอกคลังพร้อมใบหน้าที่พบ — กดใบหน้า (กรอบบนภาพ หรือภาพครอปด้านข้าง) เพื่อเลือกใบที่จะค้น */
function OutsideSample({ sample, chosen, onChoose, action }: { sample: FaceQuery; chosen: number | null; onChoose: (index: number) => void; action: ReactNode }) {
  const many = sample.faces.length > 1;
  const weak = chosen !== null && sample.faces[chosen]?.weak;
  const portrait = sample.height > sample.width;
  return (
    <div className="flex flex-wrap items-start gap-5">
      <div className="relative max-w-full shrink-0 overflow-hidden rounded-xl bg-sunken" style={{ width: portrait ? Math.round(300 * (sample.width / sample.height)) : 360 }}>
        <img src={assetPath(sample.previewAsset)} alt={`ภาพตัวอย่าง ${sample.filename}`} className="block w-full" draggable={false} />
        {sample.faces.map((face) => {
          const active = face.index === chosen;
          return (
            <button
              key={face.index}
              type="button"
              tabIndex={-1}
              aria-hidden
              title={active ? 'ใบหน้าที่ใช้ค้นอยู่' : 'ค้นด้วยใบหน้านี้'}
              onClick={() => onChoose(face.index)}
              className={cn(
                'absolute rounded-md border-2 transition-colors',
                active ? 'border-[var(--action)] shadow-[0_0_0_2px_rgba(255,255,255,0.9)]' : chosen === null ? 'border-white shadow-[0_0_0_1px_rgba(0,0,0,0.45)] hover:border-[var(--action)]' : 'border-white/70 hover:border-[var(--action)]',
              )}
              style={{ left: `${face.bbox.x * 100}%`, top: `${face.bbox.y * 100}%`, width: `${face.bbox.w * 100}%`, height: `${face.bbox.h * 100}%` }}
            />
          );
        })}
      </div>
      <div className="min-w-[260px] flex-1 space-y-3">
        <p className="truncate text-[15px] font-bold text-ink" title={sample.filename}>
          {sample.filename}
        </p>
        <p className="text-sm text-muted" data-testid="face-search-hint">
          {many
            ? chosen === null
              ? `พบ ${formatCount(sample.faces.length)} ใบหน้าในภาพนี้ — เลือกใบหน้าของคนที่ต้องการหา`
              : `กำลังค้นด้วยใบหน้าที่ ${chosen + 1} จาก ${formatCount(sample.faces.length)} ใบหน้า · เลือกใบหน้าอื่นเพื่อเปลี่ยน`
            : 'พบหนึ่งใบหน้าในภาพนี้ และใช้ใบหน้านี้ค้น'}
        </p>
        <div className="flex flex-wrap gap-2.5" role="radiogroup" aria-label="ใบหน้าในภาพตัวอย่าง">
          {sample.faces.map((face) => {
            const active = face.index === chosen;
            return (
              <button
                key={face.index}
                type="button"
                role="radio"
                aria-checked={active}
                aria-label={`ใบหน้าที่ ${face.index + 1} จาก ${sample.faces.length}${face.weak ? ' (เล็กหรือไม่ชัด)' : ''}`}
                title={active ? 'ใบหน้าที่ใช้ค้นอยู่' : 'ค้นด้วยใบหน้านี้'}
                onClick={() => onChoose(face.index)}
                data-testid="face-search-box"
                data-active={active || undefined}
                className={cn(
                  'relative size-[76px] overflow-hidden rounded-xl outline-none transition-shadow focus-visible:ring-2 focus-visible:ring-[var(--action)] focus-visible:ring-offset-2',
                  active ? 'ring-[3px] ring-[var(--action)]' : 'ring-1 ring-line-strong hover:ring-2 hover:ring-[var(--action)]',
                )}
              >
                <SampleFaceCrop sample={sample} face={face} />
                {active && <span className="absolute inset-x-0 bottom-0 bg-[var(--action)] py-0.5 text-center text-[11px] font-bold text-on-action">ใช้ค้นอยู่</span>}
                {face.weak && !active && <span className="absolute inset-x-0 bottom-0 bg-black/65 py-0.5 text-center text-[11px] font-medium text-white">ไม่ชัด</span>}
              </button>
            );
          })}
        </div>
        {weak && (
          <InlineNotice tone="warn" icon={<TriangleAlert aria-hidden />}>
            ใบหน้านี้เล็กหรือไม่ชัด ผลอาจคลาดเคลื่อน ลองภาพที่เห็นหน้าตรงและใหญ่กว่านี้
          </InlineNotice>
        )}
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          {action}
          <p className="text-[12.5px] text-muted">ภาพตัวอย่างนี้ไม่ถูกเพิ่มเข้าคลัง และจะหายไปเมื่อเลือกภาพใหม่หรือปิดแอป</p>
        </div>
      </div>
    </div>
  );
}

/** ตัวอย่างที่เป็นใบหน้าในคลัง */
function CatalogSample({ search, faceId, action }: { search: FaceSearch | undefined; faceId: string; action: ReactNode }) {
  const source = search?.source.kind === 'catalog_face' ? search.source : null;
  return (
    <div className="flex flex-wrap items-center gap-4">
      <FaceAvatar asset={`face/${faceId}`} name={source?.person?.displayName ?? ''} decorative className="size-20" />
      <div className="min-w-[240px] flex-1 space-y-1.5">
        <p className="text-[15px] font-bold text-ink">ใบหน้าจากรูปในคลัง{source ? ` · ${source.filename}` : ''}</p>
        {source?.person ? (
          <p className="flex flex-wrap items-center gap-2 text-sm text-ink">
            <StatusBadge tone="ok" icon={<CircleCheck aria-hidden />}>
              ยืนยันแล้ว
            </StatusBadge>
            <Link to={`/people/${source.person.id}`} className="font-semibold text-action hover:underline">
              {source.person.displayName}
            </Link>
          </p>
        ) : (
          source && <p className="text-sm text-muted">ใบหน้านี้ยังไม่มีชื่อที่ยืนยัน</p>
        )}
      </div>
      {action}
    </div>
  );
}

/** สิ่งที่ผู้ใช้ควรรู้ก่อนดูผล: ชื่อของใบหน้าที่พบ (ยืนยันแล้วแยกจากที่ AI เสนอ) และความครบของการค้น */
function Findings({ search, scoped, refreshing, onRefresh }: { search: FaceSearch; scoped: boolean; refreshing: boolean; onRefresh: () => void }) {
  const { coverage } = search;
  const confirmed = search.people.filter((p) => p.confirmed);
  const suggested = search.people.filter((p) => !p.confirmed);
  return (
    <div className="mb-3 space-y-2.5" data-testid="face-search-findings">
      {search.photos > 0 && (
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1.5 rounded-card border border-line bg-surface px-4 py-3 text-sm text-ink shadow-card" data-testid="face-search-people">
          {/* ตัวเลขในแถบนี้เป็นของผลค้นทั้งหมด: เมื่อกรองกิจกรรม/วันที่อยู่ต้องบอก ไม่ให้ขัดกับจำนวนรูปใต้ตัวกรอง */}
          <span className="font-semibold">{scoped ? 'ใบหน้าที่พบทั้งคลัง' : 'ใบหน้าที่พบ'}</span>
          {scoped && (
            <span className="text-muted" data-testid="face-search-people-scope">
              ({formatCount(search.photos)} รูป ก่อนกรองกิจกรรมหรือช่วงวันที่)
            </span>
          )}
          {confirmed.map((p) => (
            <Link key={`c-${p.person.id}`} to={`/people/${p.person.id}`} title={`เปิดหน้าของ ${p.person.displayName}`} className="inline-flex items-center gap-1.5 rounded-full border border-line bg-surface py-0.5 pr-2.5 pl-1 font-semibold hover:bg-sunken" data-testid="face-search-confirmed">
              <FaceAvatar asset={p.person.coverAsset} name={p.person.displayName} decorative className="size-6 text-[10px]" />
              <CircleCheck className="size-3.5 text-ok" aria-hidden />
              <span>
                ยืนยันแล้ว: {p.person.displayName} <span className="font-normal text-muted">{formatCount(p.photos)} รูป</span>
              </span>
            </Link>
          ))}
          {suggested.map((p) => (
            <Link key={`s-${p.person.id}`} to={`/people/${p.person.id}`} title="AI เสนอชื่อนี้ ยังไม่มีคนตรวจ — เปิดหน้าบุคคลเพื่อตรวจ" className="inline-flex items-center gap-1.5 rounded-full border border-dashed border-line-strong bg-surface py-0.5 pr-2.5 pl-1 hover:bg-sunken" data-testid="face-search-suggested">
              <FaceAvatar asset={p.person.coverAsset} name={p.person.displayName} decorative className="size-6 text-[10px]" />
              <Sparkles className="size-3.5 text-brand" aria-hidden />
              <span>
                AI เสนอ: {p.person.displayName} <span className="text-muted">{formatCount(p.photos)} รูป · ยังไม่มีคนตรวจ</span>
              </span>
            </Link>
          ))}
          {search.unnamedPhotos > 0 && (
            <span className="inline-flex items-center gap-1.5 text-muted">
              <ScanFace className="size-4" aria-hidden />
              ยังไม่มีชื่อ {formatCount(search.unnamedPhotos)} รูป — เปิดรูปแล้วระบุชื่อที่ใบหน้าได้
            </span>
          )}
        </div>
      )}
      {coverage.pendingPhotos > 0 && (
        <InlineNotice tone="info" icon={<Info aria-hidden />}>
          ยังมี {formatCount(coverage.pendingPhotos)} รูปที่ไม่ได้วิเคราะห์ใบหน้า การค้นนี้จึงยังไม่ถึงรูปเหล่านั้น{' '}
          <Link to="/activity" className="font-semibold underline">
            ดูงานวิเคราะห์
          </Link>
        </InlineNotice>
      )}
      {coverage.incompatibleFaces > 0 && (
        <InlineNotice tone="warn" icon={<TriangleAlert aria-hidden />}>
          มี {formatCount(coverage.incompatibleFaces)} ใบหน้าที่วิเคราะห์ไว้ด้วยตัววิเคราะห์รุ่นอื่น เทียบกับตัวอย่างนี้ไม่ได้ จึงไม่อยู่ในผล
        </InlineNotice>
      )}
      <p className="flex flex-wrap items-center gap-x-3 text-[13px] text-muted">
        <span data-testid="face-search-coverage">เทียบกับ {formatCount(coverage.searchedFaces)} ใบหน้าในคลัง</span>
        <button type="button" onClick={onRefresh} disabled={refreshing} className="inline-flex items-center gap-1 font-semibold text-action hover:underline disabled:opacity-60" data-testid="face-search-again">
          {refreshing ? <Spinner className="size-3.5" /> : <RefreshCw className="size-3.5" aria-hidden />} ค้นอีกครั้ง
        </button>
      </p>
    </div>
  );
}
