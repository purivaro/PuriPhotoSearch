import { beforeEach, describe, expect, it } from 'vitest';
import { rememberView, withRememberedView, type ViewSpec, type ViewStores } from './viewMemory';

const memoryStore = () => {
  const data = new Map<string, string>();
  return { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => void data.set(k, v), removeItem: (k: string) => void data.delete(k) };
};
const SPEC: ViewSpec = { always: ['sort'], kept: ['fl', 'person'], session: ['tab', 'q'] };
let stores: ViewStores;
const view = (url: string, scope = 'event:1') => withRememberedView(scope, new URLSearchParams(url), SPEC, stores).toString();
const remember = (url: string, scope = 'event:1') => rememberView(scope, new URLSearchParams(url), SPEC, stores);

beforeEach(() => {
  stores = { kept: memoryStore(), session: memoryStore() };
});

describe('ความจำของมุมมอง', () => {
  it('เข้ามาใหม่โดยไม่มีตัวกรอง = เห็นอย่างที่ตั้งไว้ครั้งก่อน', () => {
    remember('fl=picked&sort=filename&tab=people&q=abc');
    expect(view('')).toBe('sort=filename&fl=picked&tab=people&q=abc');
  });

  it('ไม่มีอะไรต้องเติม = คืน URL ตัวเดิม', () => {
    const url = new URLSearchParams('fl=picked');
    expect(withRememberedView('event:1', url, SPEC, stores)).toBe(url);
    const bare = new URLSearchParams();
    expect(withRememberedView('event:1', bare, SPEC, stores)).toBe(bare);
  });

  it('ลิงก์ที่ระบุตัวกรองมาเองไม่ถูกปนกับที่จำไว้ ยกเว้นการเรียง', () => {
    remember('fl=picked&sort=filename&tab=people');
    expect(view('person=7')).toBe('person=7&sort=filename');
    // พารามิเตอร์ที่หน้านี้ไม่ได้จำ (เช่น new= หลังเพิ่มโฟลเดอร์) ก็ถือว่าลิงก์ระบุมาเอง: รูปที่เพิ่งเพิ่มต้องไม่ถูกซ่อน
    expect(view('new=1,2')).toBe('new=1%2C2&sort=filename');
  });

  it('URL มีแต่การเรียงยังถือว่าไม่ได้ระบุตัวกรอง และค่าใน URL ชนะที่จำไว้', () => {
    remember('fl=picked&sort=filename');
    expect(view('sort=added_desc')).toBe('sort=added_desc&fl=picked');
  });

  it('ล้างตัวกรองแล้วต้องไม่กลับมาเอง', () => {
    remember('fl=picked&person=7');
    remember('');
    expect(view('')).toBe('');
  });

  it('แยกกันคนละกิจกรรม', () => {
    remember('fl=picked', 'event:1');
    remember('fl=rejected', 'event:2');
    expect(view('', 'event:1')).toBe('fl=picked');
    expect(view('', 'event:2')).toBe('fl=rejected');
    expect(view('', 'event:3')).toBe('');
  });

  it('ปิดแอปแล้วเปิดใหม่: ตัวกรองและการเรียงยังอยู่ แท็บและคำค้นเริ่มใหม่', () => {
    remember('fl=picked&sort=filename&tab=people&q=abc');
    stores = { ...stores, session: memoryStore() };
    expect(view('')).toBe('sort=filename&fl=picked');
  });

  it('ไม่จำพารามิเตอร์ที่ไม่ได้อยู่ในรายการ', () => {
    remember('new=1&fl=picked');
    expect(view('')).toBe('fl=picked');
  });

  it('ค่าที่เก็บไว้เสีย หรือเก็บไม่ได้ ไม่ทำให้หน้าพัง', () => {
    stores.kept?.setItem('puriphoto.views', '{เสีย');
    expect(view('')).toBe('');
    stores.kept?.setItem('puriphoto.views', '[1]');
    expect(view('')).toBe('');
    stores.kept?.setItem('puriphoto.views', '{"event:1":5}');
    expect(view('')).toBe('');
    stores = { kept: null, session: null };
    remember('fl=picked');
    expect(view('')).toBe('');
  });

  it('เก็บเฉพาะหน้าที่ใช้ล่าสุด', () => {
    for (let i = 0; i < 401; i += 1) remember('fl=picked', `event:${i}`);
    expect(view('', 'event:0')).toBe('');
    expect(view('', 'event:1')).toBe('fl=picked');
    expect(view('', 'event:400')).toBe('fl=picked');
  });
});
