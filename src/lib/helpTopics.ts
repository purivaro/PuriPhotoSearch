import type { ErrorCode } from '@/lib/ipc/types';

/** หัวข้อคำถามที่พบบ่อยในหน้าวิธีใช้ (S22) — เปิดตรงหัวข้อได้ด้วย `/help?topic=<id>` */
export type HelpTopic = 'folder-missing' | 'new-photos' | 'edit-jobs' | 'no-faces' | 'wrong-person' | 'same-name' | 'slow-scan' | 'restore-backup' | 'shortcuts';

/** ข้อผิดพลาดที่มีหัวข้อวิธีแก้ในหน้าวิธีใช้ */
const TOPIC_FOR_ERROR: Partial<Record<ErrorCode, HelpTopic>> = {
  SOURCE_UNAVAILABLE: 'folder-missing',
  ACCESS_DENIED: 'folder-missing',
  MODEL_NOT_READY: 'no-faces',
  DATABASE_CORRUPT: 'restore-backup',
};

export function helpTopicForError(code: string | undefined): HelpTopic | undefined {
  return code ? TOPIC_FOR_ERROR[code as ErrorCode] : undefined;
}

/** state ที่ติดไปกับลิงก์วิธีใช้จากหน้าที่กำลังทำงาน: หน้าวิธีใช้จึงมีปุ่ม "กลับไปที่ทำงานอยู่" (ย้อน history หนึ่งขั้น) */
export interface HelpReturnState {
  helpReturn: true;
}

export function isHelpReturn(state: unknown): boolean {
  return typeof state === 'object' && state !== null && (state as Partial<HelpReturnState>).helpReturn === true;
}

export function helpTopicPath(topic: HelpTopic): string {
  return `/help?topic=${topic}`;
}
