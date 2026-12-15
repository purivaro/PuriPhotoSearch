import { useEffect } from 'react';
import { useNavigate } from 'react-router';
import { toast } from 'sonner';
import { call } from '@/lib/ipc/client';
import { syncNotices } from './sourceSyncLogic';

/** ไม่ตรวจถี่กว่านี้: สลับหน้าต่างไปมาเร็ว ๆ ไม่ต้องถามระบบไฟล์ทุกครั้ง */
const MIN_GAP_MS = 5000;

/**
 * ตรวจโฟลเดอร์ของทุกกิจกรรมตอนเปิดแอปและทุกครั้งที่กลับมาที่หน้าต่าง (DECISIONS ข้อ 68):
 * โฟลเดอร์ที่ถูกลบ → แอปนำกิจกรรมออกจากคลังเอง · โฟลเดอร์กลับมา → นำกลับเอง · ไดรฟ์ที่ไม่ได้ต่อ → ซ่อนใบหน้าจากคิวตรวจสอบไว้ก่อน
 * หน้าจอโหลดข้อมูลใหม่เองจากสัญญาณ data-changed ของคำสั่ง — ที่นี่แค่สั่งตรวจและแจ้งผลที่ผู้ใช้ต้องรู้
 */
export function useSourceSync() {
  const navigate = useNavigate();
  useEffect(() => {
    let running = false;
    let last = 0;
    const run = () => {
      if (running || document.visibilityState === 'hidden' || Date.now() - last < MIN_GAP_MS) return;
      running = true;
      last = Date.now();
      call('sync_source_availability', {})
        .then((result) => {
          for (const notice of syncNotices(result)) {
            if (notice.kind === 'removed') {
              // แอปทำเองโดยผู้ใช้ไม่ได้สั่ง: ข้อความอยู่จนกว่าผู้ใช้จะปิด
              toast.info(notice.title, {
                description: notice.description,
                duration: Infinity,
                action: { label: 'ดูรายการ', onClick: () => void navigate('/events?removed=1') },
              });
            } else {
              toast.success(notice.title, { description: notice.description, duration: 10_000 });
            }
          }
        })
        // การตรวจเบื้องหลังที่ล้มเหลวไม่กระทบการใช้งาน: รอบถัดไป (กลับมาที่หน้าต่าง) ตรวจใหม่
        .catch((error: unknown) => console.warn('sync_source_availability', error))
        .finally(() => {
          running = false;
        });
    };
    run();
    window.addEventListener('focus', run);
    document.addEventListener('visibilitychange', run);
    return () => {
      window.removeEventListener('focus', run);
      document.removeEventListener('visibilitychange', run);
    };
  }, [navigate]);
}
