import { describe, expect, it } from 'vitest';
import type { EventTag } from '@/lib/ipc/types';
import { filterByTags, matchTags, nextColor, tagState } from './tagLogic';

const tag = (id: string, name = id, color: EventTag['color'] = 'blue'): EventTag => ({ id, name, color });
const event = (id: string, ...tags: EventTag[]) => ({ id, tags });

describe('ป้ายกิจกรรม', () => {
  const [training, ordain] = [tag('t', 'อบรม'), tag('o', 'บวช', 'amber')];
  const events = [event('a', training, ordain), event('b', training), event('c')];

  it('บอกว่ากิจกรรมที่เลือกติดป้ายครบ บางส่วน หรือไม่มีเลย', () => {
    expect(tagState(events.slice(0, 2), 't')).toBe('all');
    expect(tagState(events, 't')).toBe('some');
    expect(tagState(events, 'x')).toBe('none');
    expect(tagState([], 't')).toBe('none');
  });

  it('กรอง: ติดป้ายใดป้ายหนึ่งที่เลือก · รวมที่ยังไม่มีป้ายเมื่อสั่ง · ไม่เลือก = ไม่กรอง', () => {
    const ids = (list: { id: string }[]) => list.map((e) => e.id);
    expect(ids(filterByTags(events, [], false))).toEqual(['a', 'b', 'c']);
    expect(ids(filterByTags(events, ['o'], false))).toEqual(['a']);
    expect(ids(filterByTags(events, ['o', 't'], false))).toEqual(['a', 'b']);
    expect(ids(filterByTags(events, [], true))).toEqual(['c']);
    expect(ids(filterByTags(events, ['o'], true))).toEqual(['a', 'c']);
    // ป้ายที่ถูกลบไปแล้วแต่ยังค้างในตัวกรอง: ไม่มีกิจกรรมไหนตรง
    expect(filterByTags(events, ['gone'], false)).toEqual([]);
  });

  it('สีตั้งต้นของป้ายใหม่เป็นสีที่ยังไม่ถูกใช้ก่อน', () => {
    expect(nextColor([])).toBe('red');
    expect(nextColor([tag('1', '1', 'red'), tag('2', '2', 'orange')])).toBe('amber');
    const all = ['red', 'orange', 'amber', 'green', 'teal', 'blue', 'indigo', 'purple', 'pink', 'gray'] as const;
    // ใช้ครบทุกสีแล้ว และสีแดงถูกใช้สองครั้ง → สีถัดไปที่ใช้น้อยที่สุด
    expect(nextColor([...all.map((color, i) => tag(String(i), String(i), color)), tag('x', 'x', 'red')])).toBe('orange');
  });

  it('ค้นป้ายจากคำที่พิมพ์ และรู้ว่ามีป้ายชื่อนี้อยู่แล้ว', () => {
    const tags = [training, ordain, tag('m', 'อบรม AI')];
    expect(matchTags(tags, '').shown).toHaveLength(3);
    expect(matchTags(tags, ' อบ ').shown.map((t) => t.id)).toEqual(['t', 'm']);
    expect(matchTags(tags, 'อบรม ai').exact).toBe(true);
    expect(matchTags(tags, 'อบรม a').exact).toBe(false);
    expect(matchTags(tags, 'ประชุม')).toEqual({ shown: [], exact: false });
  });
});
