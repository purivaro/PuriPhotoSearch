import { describe, expect, it } from 'vitest';
import type { EventRootFolder, EventRootYear } from '@/lib/ipc/types';
import { countNew, folderOn, initialSkipped, isYearName, toggleFolder, toggleYear, yearOn } from './eventRootLogic';

const folder = (key: string, state: EventRootFolder['state'], skipped = false): EventRootFolder => ({ key, name: key.split('/')[1] ?? '', photos: 1, raws: 0, unsupported: 0, state, skipped });
const year: EventRootYear = { name: '2570', skipped: false, folders: [folder('2570/ก', 'new'), folder('2570/ข', 'new'), folder('2570/ค', 'in_library')] };
const [a, b] = year.folders as [EventRootFolder, EventRootFolder, EventRootFolder];

describe('โฟลเดอร์กิจกรรม', () => {
  it('ชื่อปีตรงกับที่ core อ่าน', () => {
    expect(['2570', '2026'].every(isYearName)).toBe(true);
    expect(['700101', '257', '0000', '2570 เก่า'].some(isYearName)).toBe(false);
  });

  it('เอาโฟลเดอร์เดียวออก ปีเป็นเลือกบางส่วน · กดปีอีกครั้งได้ครบ', () => {
    const some = toggleFolder(year, a, false, new Set());
    expect(yearOn(year, some)).toBe('indeterminate');
    expect(countNew([year], some)).toBe(1);
    expect([...toggleYear(year, true, some)]).toEqual([]);
  });

  it('ไม่เลือกทั้งปี แล้วเลือกโฟลเดอร์เดียว = ได้แค่โฟลเดอร์นั้น', () => {
    const none = toggleYear(year, false, new Set());
    expect([...none]).toEqual(['2570']);
    expect(countNew([year], none)).toBe(0);
    const one = toggleFolder(year, b, true, none);
    expect([folderOn(year, a, one), folderOn(year, b, one)]).toEqual([false, true]);
    expect(yearOn(year, one)).toBe('indeterminate');
  });

  it('เปิดอีกครั้งเห็นที่เคยไม่เลือกไว้', () => {
    const saved = [{ ...year, folders: [folder('2570/ก', 'new', true)] }, { ...year, name: '2569', skipped: true, folders: [] }];
    expect([...initialSkipped(saved)].sort()).toEqual(['2569', '2570/ก']);
  });
});
