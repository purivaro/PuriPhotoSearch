import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useSearchParams } from 'react-router';
import { rememberView, withRememberedView, type ViewSpec } from '@/lib/viewMemory';
import { useViewerOpen } from './navigation';

export type ViewPatch = Record<string, string | null | undefined>;

/**
 * ตัวกรอง การเรียง แท็บ และคำค้นของหน้าหนึ่ง: อยู่ใน URL (ย้อนกลับ/โหลดใหม่แล้วยังอยู่) และจำไว้ใช้เมื่อกลับเข้ามาด้วยทางอื่น
 * (DECISIONS ข้อ 84) — ทุกหน้าใช้ตัวนี้แทน `useSearchParams` เพื่อให้จำเหมือนกันหมด
 *
 * `patch({ key: ค่า })` เปลี่ยนเฉพาะที่ระบุ · `null` = กลับเป็นค่าเริ่มต้น · แทนที่ history เดิม Back จึงไม่ติดทีละตัวกรอง
 * `spec` ต้องเป็นค่าคงที่นอก component
 */
export function useViewParams(scope: string, spec: ViewSpec): [URLSearchParams, (patch: ViewPatch, options?: { push?: boolean }) => void] {
  const [url, setUrl] = useSearchParams();
  const viewerOpen = useViewerOpen();
  const params = useMemo(() => withRememberedView(scope, url, spec), [scope, url, spec]);

  // สั่งเปลี่ยนสองครั้งก่อนที่ React จะวาดครั้งแรกเสร็จ: ครั้งที่สองต้องนับจากผลของครั้งแรก ไม่ใช่จาก URL เก่า
  const seen = useRef(params);
  const latest = useRef(params);
  if (seen.current !== params) {
    seen.current = params;
    latest.current = params;
  }

  // ใส่สิ่งที่จำไว้ลง URL เหมือนเลือกเอง (ไม่ทำขณะตัวดูภาพเปิดอยู่: หน้านี้เป็นพื้นหลัง การเปลี่ยน URL จะปิดตัวดูภาพ)
  const setUrlNow = useRef(setUrl);
  setUrlNow.current = setUrl;
  useEffect(() => {
    if (viewerOpen) return;
    if (params !== url) setUrlNow.current(params, { replace: true });
    else if (spec.followLinks && url.size > 0) rememberView(scope, url, spec);
  }, [params, url, viewerOpen, scope, spec]);

  const patch = useCallback(
    (changes: ViewPatch, options?: { push?: boolean }) => {
      const next = new URLSearchParams(latest.current);
      for (const [key, value] of Object.entries(changes)) {
        if (value) next.set(key, value);
        else if (value !== undefined) next.delete(key);
      }
      latest.current = next;
      // จำก่อนเปลี่ยน URL: URL ที่ว่างหลังล้างตัวกรองต้องไม่ถูกเติมของเก่ากลับมา
      rememberView(scope, next, spec);
      setUrlNow.current(next, { replace: !options?.push });
    },
    [scope, spec],
  );
  return [params, patch];
}

/**
 * ช่องพิมพ์ที่ผูกกับพารามิเตอร์ใน URL: ตัวอักษรขึ้นทันที ส่วน URL ตามหลังเมื่อหยุดพิมพ์
 * (เปลี่ยน URL ทุกตัวอักษรทำให้พิมพ์สะดุด และ WebKit จำกัดจำนวนครั้งที่เปลี่ยน history ได้ในช่วงเวลาสั้น ๆ)
 */
export function useTextParam(value: string, commit: (text: string) => void): [string, (text: string) => void] {
  const [text, setText] = useState(value);
  const commitNow = useRef(commit);
  commitNow.current = commit;
  // URL เปลี่ยนจากที่อื่น (ล้างตัวกรอง ย้อนกลับ เลือกจาก ⌘K): ช่องพิมพ์ตามให้ตรง
  // · ถ้าเป็นคำที่ช่องนี้เพิ่งส่งไปเอง ไม่ต้องทำอะไร — ผู้ใช้อาจพิมพ์ต่อไปแล้ว การตั้งกลับจะกลืนตัวอักษรที่เพิ่งพิมพ์
  const sent = useRef<string | null>(null);
  useEffect(() => {
    if (sent.current !== value) setText((current) => (current.trim() === value ? current : value));
    sent.current = null;
  }, [value]);
  useEffect(() => {
    if (text.trim() === value) return;
    const timer = window.setTimeout(() => {
      sent.current = text.trim();
      commitNow.current(sent.current);
    }, 280);
    return () => window.clearTimeout(timer);
  }, [text, value]);
  return [text, setText];
}
