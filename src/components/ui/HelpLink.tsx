import { createContext, useContext, type ReactNode } from 'react';
import { Link } from 'react-router';
import { CircleHelp } from 'lucide-react';
import { cn } from '@/lib/cn';
import { helpTopicPath, type HelpReturnState, type HelpTopic } from '@/lib/helpTopics';

const HelpLinksOff = createContext(false);

/**
 * ไม่แสดงลิงก์ "วิธีแก้" ภายในส่วนนี้: หน้าต่างซ้อน (Dialog · Sheet · ⌘K) และหน้าแต่งภาพ —
 * ออกไปหน้าวิธีใช้แล้วสิ่งที่ตั้งไว้ในหน้าต่างหรือการแต่งที่ยังไม่บันทึกจะหาย (DECISIONS ข้อ 56)
 */
export function WithoutHelpLinks({ children }: { children: ReactNode }) {
  return <HelpLinksOff.Provider value={true}>{children}</HelpLinksOff.Provider>;
}

/** อยู่ในส่วนที่ไม่แสดงลิงก์ "วิธีแก้" หรือไม่ (ให้กล่องที่มีลิงก์ไม่เว้นที่ว่างไว้ให้ลิงก์ที่ไม่แสดง) */
export function useHelpLinksOff(): boolean {
  return useContext(HelpLinksOff);
}

/**
 * ลิงก์ "วิธีแก้" ไปหัวข้อในหน้าวิธีใช้ จากจุดที่ผู้ใช้เจอปัญหา (S22 contextual help)
 * เปิดเป็นหน้าใหม่ใน history: หน้าวิธีใช้มีปุ่มกลับมาที่เดิม รวมตัวดูภาพและตำแหน่งเลื่อนเดิม
 */
export function HelpLink({ topic, children = 'วิธีแก้', className }: { topic: HelpTopic; children?: ReactNode; className?: string }) {
  const off = useHelpLinksOff();
  if (off) return null;
  const state: HelpReturnState = { helpReturn: true };
  return (
    <Link
      to={helpTopicPath(topic)}
      state={state}
      data-testid={`help-link-${topic}`}
      className={cn('inline-flex items-center gap-1 rounded text-sm font-semibold text-action hover:underline', className)}
    >
      <CircleHelp className="size-4 shrink-0" aria-hidden />
      {children}
    </Link>
  );
}
