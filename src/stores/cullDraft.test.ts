import { beforeEach, describe, expect, it } from 'vitest';
import { useCullDraft } from './cullDraft';

const changesOf = (eventId: string) => [...(useCullDraft.getState().drafts[eventId]?.changes ?? [])];

describe('งานคัดที่ค้างไว้', () => {
  beforeEach(() => useCullDraft.setState({ drafts: {} }));

  it('แยกตามกิจกรรม และหายเมื่อใช้ผลแล้ว', () => {
    const { update, clear } = useCullDraft.getState();
    update('a', { changes: new Map([['1', true]]) });
    update('a', { at: '1' });
    update('b', { changes: new Map([['2', false]]) });
    expect(useCullDraft.getState().drafts.a).toEqual({ changes: new Map([['1', true]]), at: '1' });
    clear('a');
    expect(useCullDraft.getState().drafts.a).toBeUndefined();
    expect(changesOf('b')).toEqual([['2', false]]);
  });

  it('คัดรูปนั้นเองทีหลัง: ของที่ค้างไว้ไม่กลับมาทับ', () => {
    const { update, forget } = useCullDraft.getState();
    update('a', { changes: new Map([['1', true], ['2', false]]), at: '1' });
    forget(['1']);
    expect(changesOf('a')).toEqual([['2', false]]);
    expect(useCullDraft.getState().drafts.a?.at).toBe('1');
    forget(null);
    expect(changesOf('a')).toEqual([]);
  });
});
