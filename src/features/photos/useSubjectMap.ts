import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { errorMessage } from '@/lib/format';
import { call } from '@/lib/ipc/client';
import type { ModelStatus, Retouch, SubjectStatus } from '@/lib/ipc/types';

/**
 * Mask ตัวคน (DECISIONS ข้อ 40) และตัวผอม (ข้อ 41) ฝั่งหน้าแต่งภาพ: สถานะของตัวแยกตัวคน/ตัวเติมฉากหลัง + ภาพน้ำหนักของรูปที่เปิดอยู่
 * Rust คิดภาพน้ำหนักครั้งแรกราว 7 วินาที (ตัวผอมเติมฉากหลังอีกราว 2 วินาที) แล้วเก็บไว้ ตัวอย่างสดใช้ที่คิดแล้ว —
 * คิดเสร็จ `token` เปลี่ยนให้วาดใหม่
 */
export const SUBJECT_STATUS_KEY = ['subject-status'] as const;

export type SubjectPhase =
  /** รูปนี้ไม่มี Mask ตัวคนหรือตัวผอม */
  | 'idle'
  /** ต้องดาวน์โหลดก่อน (หรือเครื่องนี้ใช้ไม่ได้ — ดู status.state / status.fill.state) */
  | 'needs_model'
  | 'preparing'
  | 'ready'
  | 'failed';

export interface SubjectNeeds {
  /** มี Mask ตัวคน */
  mask: boolean;
  /** มีตัวผอม (ต้องใช้ตัวเติมฉากหลังด้วย) */
  body: boolean;
  /** แต่งจากภาพ RAW คู่ (ฉากหลังที่เติมต้องเป็นสีของภาพนั้น) */
  fromRaw: boolean;
  /** มี Mask ส่วนของคน (ต้องใช้ตัวแยกส่วนของคนด้วย) */
  parts?: boolean;
  /** มี Mask ท้องฟ้า (ต้องใช้ตัวแยกท้องฟ้าด้วย) */
  sky?: boolean;
}

export interface SubjectMapState {
  status: SubjectStatus | undefined;
  phase: SubjectPhase;
  /** รูปนี้มี Mask ตัวคน */
  mask: boolean;
  /** รูปนี้ใช้ตัวผอม (ข้อความและการดาวน์โหลดรวมตัวเติมฉากหลัง) */
  body: boolean;
  /** รูปนี้มี Mask ส่วนของคน (ข้อความและการดาวน์โหลดรวมตัวแยกส่วนของคน) */
  parts: boolean;
  /** รูปนี้มี Mask ท้องฟ้า */
  sky: boolean;
  /** พบท้องฟ้าในรูป (null = ยังไม่รู้หรือไม่ได้หา) */
  skyFound: boolean | null;
  /** พบตัวคนในรูป (null = ยังไม่รู้) */
  found: boolean | null;
  error: string | null;
  /** เปลี่ยนเมื่อภาพน้ำหนักพร้อม */
  token: number;
  /** ดาวน์โหลดสิ่งที่รูปนี้ต้องใช้ */
  install: () => void;
  /** ดาวน์โหลดตัวแยกตัวคน + ตัวเติมฉากหลัง (ก่อนตั้งตัวผอม) */
  installBody: () => void;
  /** ดาวน์โหลดตัวแยกตัวคน + ตัวแยกส่วนของคน (ก่อนเพิ่ม Mask ส่วนของคน) */
  installParts: () => void;
  /** ดาวน์โหลดตัวแยกตัวคน + ตัวแยกท้องฟ้า (ก่อนเพิ่ม Mask ท้องฟ้า) */
  installSky: () => void;
  /** ดาวน์โหลดตัวหาจุดบนใบหน้า (ก่อนแต่งหน้า) */
  installEyes: () => void;
  installing: boolean;
  retry: () => void;
}

/** โมเดลที่ตัวผอมต้องใช้แต่ยังไม่มี (ตัวแยกตัวคน ตัวเติมฉากหลัง) */
export function missingForBody(status: SubjectStatus | undefined): ModelStatus[] {
  if (!status) return [];
  return [status, status.fill].filter((m) => m.state !== 'ready');
}

/** โมเดลที่ต้องใช้แต่ยังไม่มี (ตัวแยกตัวคนเสมอ เว้นแต่แต่งหน้าอย่างเดียว + ตัวที่แต่ละอย่างใช้) */
export function missingFor(
  status: SubjectStatus | undefined,
  needs: { subject?: boolean; body: boolean; parts: boolean; sky?: boolean; eyes?: boolean },
): ModelStatus[] {
  if (!status) return [];
  return [
    ...(needs.subject === false ? [] : [status]),
    ...(needs.body ? [status.fill] : []),
    ...(needs.parts ? [status.parts] : []),
    ...(needs.sky ? [status.sky] : []),
    ...(needs.eyes ? [status.eyes] : []),
  ].filter((m) => m.state !== 'ready');
}

/** โมเดลที่ Mask ท้องฟ้าต้องใช้แต่ยังไม่มี (ตัวแยกตัวคน ตัวแยกท้องฟ้า) */
export const missingForSky = (status: SubjectStatus | undefined) => missingFor(status, { body: false, parts: false, sky: true });

/** Mask ท้องฟ้าใช้ได้บนเครื่องนี้ */
export const skyReady = (status: SubjectStatus | undefined) => status?.state === 'ready' && status.sky.state === 'ready';

/** กำลังดาวน์โหลดตัวใดตัวหนึ่งที่ Mask ท้องฟ้าใช้ */
export const skyInstalling = (status: SubjectStatus | undefined) => status?.state === 'installing' || status?.sky.state === 'installing';

/** โมเดลที่ Mask ส่วนของคนต้องใช้แต่ยังไม่มี (ตัวแยกตัวคน ตัวแยกส่วนของคน) */
export function missingForParts(status: SubjectStatus | undefined): ModelStatus[] {
  if (!status) return [];
  return [status, status.parts].filter((m) => m.state !== 'ready');
}

/** Mask ส่วนของคนใช้ได้บนเครื่องนี้ */
export const partsReady = (status: SubjectStatus | undefined) => status?.state === 'ready' && status.parts.state === 'ready';

/** กำลังดาวน์โหลดตัวใดตัวหนึ่งที่ Mask ส่วนของคนใช้ */
export const partsInstalling = (status: SubjectStatus | undefined) =>
  status?.state === 'installing' || status?.parts.state === 'installing';

/** กำลังดาวน์โหลดตัวใดตัวหนึ่งที่ตัวผอมใช้ */
export const bodyInstalling = (status: SubjectStatus | undefined) =>
  status?.state === 'installing' || status?.fill.state === 'installing';

/** ตัวผอมใช้ได้บนเครื่องนี้ */
export const bodyReady = (status: SubjectStatus | undefined) => status?.state === 'ready' && status.fill.state === 'ready';

export function useSubjectStatus() {
  return useQuery({
    queryKey: SUBJECT_STATUS_KEY,
    queryFn: () => call('get_subject_status', {}),
    // ระหว่างดาวน์โหลดถามซ้ำจนเสร็จ
    refetchInterval: (q) =>
      q.state.data?.state === 'installing' ||
      q.state.data?.fill.state === 'installing' ||
      q.state.data?.parts.state === 'installing' ||
      q.state.data?.sky.state === 'installing' ||
      q.state.data?.eyes.state === 'installing'
        ? 1500
        : false,
  });
}

/** ดาวน์โหลดตัวแยกตัวคน + ตัวที่ระบุ (ตัวละงาน) · `eyes` = ตัวหาจุดบนใบหน้าอย่างเดียว */
export function useInstallSubject() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (what: { fill?: boolean; parts?: boolean; sky?: boolean; eyes?: boolean }) => call('install_subject_model', what),
    onSettled: () => void qc.invalidateQueries({ queryKey: SUBJECT_STATUS_KEY }),
    onError: (e) => toast.error(errorMessage(e)),
  });
}

export interface FacePoints {
  /** หน้าที่หาจุดได้ (ลำดับเดียวกับกรอบที่ขอ) · null = ยังไม่รู้ */
  found: boolean[] | null;
  /** เปลี่ยนเมื่อหาจุดเสร็จ: ตัวอย่างสดต้องวาดใหม่ */
  token: number;
}

/** หาจุดบนใบหน้าของรูปไว้ก่อน (แต่งหน้า — DECISIONS ข้อ 98): ครั้งแรกของรูปไม่ถึงวินาที แล้วเก็บไว้ */
export function useFacePoints(photoId: string, faces: Retouch['faces'], wanted: boolean): FacePoints {
  const status = useSubjectStatus();
  const points = useQuery({
    queryKey: ['face-points', photoId, faces],
    queryFn: () => call('prepare_faces', { photoId, faces }),
    enabled: wanted && faces.length > 0 && status.data?.eyes.state === 'ready',
    staleTime: Infinity,
    retry: false,
  });
  return { found: points.data?.found ?? null, token: points.dataUpdatedAt };
}

export function useSubjectMap(photoId: string, needs: SubjectNeeds): SubjectMapState {
  const status = useSubjectStatus();
  const parts = needs.parts ?? false;
  const sky = needs.sky ?? false;
  const needed = needs.mask || needs.body || parts || sky;
  const ready =
    (needs.body ? bodyReady(status.data) : status.data?.state === 'ready') && (!parts || partsReady(status.data)) && (!sky || skyReady(status.data));
  const map = useQuery({
    queryKey: ['subject-map', photoId, needs.body ? (needs.fromRaw ? 'fill-raw' : 'fill') : 'map', parts ? 'parts' : '', sky ? 'sky' : ''],
    queryFn: () => call('prepare_subject', { photoId, fill: needs.body, fromRaw: needs.fromRaw, parts, sky }),
    enabled: needed && ready,
    staleTime: Infinity,
    retry: false,
  });
  const install = useInstallSubject();

  let phase: SubjectPhase = 'idle';
  if (needed) {
    if (status.isPending) phase = 'preparing';
    else if (!ready) phase = 'needs_model';
    else if (map.isError) phase = 'failed';
    else if (map.data) phase = 'ready';
    else phase = 'preparing';
  }
  return {
    status: status.data,
    phase,
    mask: needs.mask,
    body: needs.body,
    parts,
    sky,
    skyFound: map.data?.skyFound ?? null,
    found: map.data?.found ?? null,
    error: map.isError ? errorMessage(map.error) : null,
    token: map.dataUpdatedAt,
    // ตัวแยกแต่ละชนิดเป็นงานดาวน์โหลดแยกกัน: ขอทีละอย่างที่ยังขาด (ตัวแยกตัวคนมาด้วยเสมอ)
    install: () => {
      if (sky && !skyReady(status.data)) install.mutate({ sky: true });
      if (parts && !partsReady(status.data)) install.mutate({ parts: true });
      if (needs.body && !bodyReady(status.data)) install.mutate({ fill: true });
      if (!sky && !parts && !needs.body) install.mutate({});
    },
    installBody: () => install.mutate({ fill: true }),
    installParts: () => install.mutate({ parts: true }),
    installSky: () => install.mutate({ sky: true }),
    installEyes: () => install.mutate({ eyes: true }),
    installing:
      install.isPending ||
      status.data?.state === 'installing' ||
      (needs.body && status.data?.fill.state === 'installing') ||
      (parts && status.data?.parts.state === 'installing') ||
      (sky && status.data?.sky.state === 'installing'),
    retry: () => void map.refetch(),
  };
}
