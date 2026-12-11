import type { ReactNode } from 'react';
import { Link } from 'react-router';
import { CircleHelp } from 'lucide-react';
import { cn } from '@/lib/cn';
import { helpTopicPath, type HelpReturnState, type HelpTopic } from '@/lib/helpTopics';

/**
 * ลิงก์ "วิธีแก้" ไปหัวข้อในหน้าวิธีใช้ จากจุดที่ผู้ใช้เจอปัญหา (S22 contextual help)
 * เปิดเป็นหน้าใหม่ใน history: หน้าวิธีใช้มีปุ่มกลับมาที่เดิม รวมตัวดูภาพและตำแหน่งเลื่อนเดิม
 */
export function HelpLink({ topic, children = 'วิธีแก้', className }: { topic: HelpTopic; children?: ReactNode; className?: string }) {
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
