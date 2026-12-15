import { describe, expect, it } from 'vitest';
import type { PersonCount } from '@/lib/ipc/types';
import { foldName, matchEventPeople } from './EventPersonSelect';

const person = (id: string, displayName: string): PersonCount => ({
  person: { id, displayName, coverFaceId: null, coverAsset: null },
  photoCount: 1,
  aiPhotoCount: 0,
  uneditedPhotoCount: 0,
  pinned: false,
});

const people = [person('a', 'คุณภูผา'), person('b', 'คุณ มะลิ'), person('c', 'Dr. Dao')];

describe('ค้นหาบุคคลในกิจกรรม', () => {
  it('ไม่สนช่องว่างและตัวพิมพ์', () => {
    expect(foldName(' Dr.  DAO ')).toBe('dr.dao');
    expect(matchEventPeople(people, 'คุณมะลิ').map((p) => p.person.id)).toEqual(['b']);
    expect(matchEventPeople(people, 'ภู ผา').map((p) => p.person.id)).toEqual(['a']);
    expect(matchEventPeople(people, 'dao').map((p) => p.person.id)).toEqual(['c']);
  });

  it('ไม่พิมพ์อะไร = ทุกคนในงาน ตามลำดับเดิม', () => {
    expect(matchEventPeople(people, '  ')).toBe(people);
  });

  it('คนที่คลังบอกว่าชื่อเล่นตรง ถูกรวมเฉพาะเมื่ออยู่ในงานนี้', () => {
    const found = matchEventPeople(people, 'หมอดาว', new Set(['c', 'not-in-event']));
    expect(found.map((p) => p.person.id)).toEqual(['c']);
  });

  it('ไม่พบ = รายการว่าง', () => {
    expect(matchEventPeople(people, 'สมชาย')).toEqual([]);
  });
});
