import { describe, expect, it } from 'vitest';
import type { JobSnapshot, JobState } from '@/lib/ipc/types';
import { jobKindLabel, jobProgressText, jobResultText } from './jobText';

const job = (state: JobState, counts: Partial<JobSnapshot['counts']> = {}): JobSnapshot => ({
  id: 'j',
  kind: 'auto_edit',
  state,
  stage: 'light',
  title: 'แต่งด้วย “สดใส”: งานบุญ',
  eventId: 'e',
  counts: { total: 120, done: 0, failed: 0, skipped: 0, ...counts },
  totalKnown: true,
  recovered: false,
  blockedReason: null,
  errorSummary: [],
  createdAt: '2027-01-01T10:00:00Z',
  startedAt: null,
  finishedAt: null,
  updatedAt: '2027-01-01T10:00:00Z',
});

describe('ข้อความของงาน “แต่งให้เลย”', () => {
  it('ระหว่างทำบอกว่าคิดค่าอยู่ ไม่ใช่แต่งเสร็จแล้ว เพราะบันทึกพร้อมกันตอนจบ', () => {
    expect(jobKindLabel(job('running'))).toBe('แต่งให้เลย');
    expect(jobProgressText(job('running', { done: 40, skipped: 2 }))).toBe('คิดแสงและสีแล้ว 42 / 120 รูป');
  });

  it('ผลบอกรูปที่ข้ามและที่แต่งไม่ได้เฉพาะเมื่อมี', () => {
    expect(jobResultText(job('completed', { done: 120 }))).toBe('แต่งแล้ว 120 รูป');
    expect(jobResultText(job('completed_with_errors', { done: 100, skipped: 18, failed: 2 }))).toBe(
      'แต่งแล้ว 100 รูป · ข้าม 18 รูปที่แต่งมาจาก Lightroom แล้ว · แต่งไม่ได้ 2 รูป',
    );
  });

  it('ยกเลิก = ไม่มีรูปไหนเปลี่ยน', () => {
    expect(jobResultText(job('cancelled', { done: 40 }))).toBe('ยกเลิกแล้ว ไม่มีรูปไหนเปลี่ยน');
  });
});
