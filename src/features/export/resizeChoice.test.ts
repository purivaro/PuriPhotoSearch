import { describe, expect, it } from 'vitest';
import { DEFAULT_RESIZE_CHOICE, DEFAULT_SHRINK_CHOICE, SHRINK_OPTIONS, parseResizeChoice, toResize, type ResizeChoice } from './resizeChoice';

const choice = (patch: Partial<ResizeChoice>): ResizeChoice => ({ ...DEFAULT_RESIZE_CHOICE, ...patch });

describe('ขนาดของสำเนาที่ส่งออก', () => {
  it('แปลงตัวเลือกสำเร็จรูปเป็นคำสั่งย่อ', () => {
    expect(toResize(choice({ preset: 'original' }))).toEqual({ resize: { mode: 'original' } });
    expect(toResize(choice({ preset: '1600' }))).toEqual({ resize: { mode: 'long_edge', px: 1600 } });
  });

  it('ด้านยาวที่กำหนดเองต้องเป็นจำนวนเต็มในช่วง', () => {
    expect(toResize(choice({ preset: 'custom', customPx: ' 1280 ' }))).toEqual({ resize: { mode: 'long_edge', px: 1280 } });
    for (const bad of ['', '200', '12.5', 'abc', '20000']) {
      expect(toResize(choice({ preset: 'custom', customPx: bad }))).toHaveProperty('error');
    }
  });

  it('ขนาดไฟล์คิดแบบฐาน 1024 และรับทศนิยมแบบจุลภาค', () => {
    const limit = (maxValue: string, maxUnit: 'MB' | 'KB') => toResize(choice({ limit: true, maxValue, maxUnit }));
    expect(limit('1.5', 'MB')).toEqual({ resize: { mode: 'original', maxBytes: 1_572_864 } });
    expect(limit('0,5', 'MB')).toEqual({ resize: { mode: 'original', maxBytes: 524_288 } });
    expect(limit('500', 'KB')).toEqual({ resize: { mode: 'original', maxBytes: 512_000 } });
    for (const bad of ['', '10', '0']) expect(limit(bad, 'KB')).toMatchObject({ field: 'limit' });
    expect(limit('200', 'MB')).toMatchObject({ field: 'limit' });
  });

  it('ตั้งความละเอียดกับขนาดไฟล์พร้อมกันได้ แล้วคุณภาพเป็นหน้าที่ของแอป', () => {
    const both = { preset: '2048', limit: true, maxValue: '1', maxUnit: 'MB', quality: 80 } as const;
    expect(toResize(choice(both))).toEqual({ resize: { mode: 'long_edge', px: 2048, maxBytes: 1_048_576 } });
    expect(toResize(choice({ ...both, limit: false }))).toEqual({ resize: { mode: 'long_edge', px: 2048, quality: 80 } });
    expect(toResize(choice({ ...both, preset: 'custom', customPx: '20' }))).toMatchObject({ field: 'px' });
  });

  it('ที่เคยเลือกไว้ว่าจำกัดขนาดไฟล์อย่างเดียว ยังได้ผลเดิม', () => {
    const old = parseResizeChoice('{"preset":"max","edgePreset":"1600","quality":90,"maxValue":"500","maxUnit":"KB"}');
    expect(old).toEqual(choice({ limit: true, maxValue: '500', maxUnit: 'KB' }));
  });

  it('ค่าที่เก็บไว้เสียหายใช้ค่าเริ่มต้น', () => {
    expect(parseResizeChoice(null)).toEqual(DEFAULT_RESIZE_CHOICE);
    expect(parseResizeChoice('{oops')).toEqual(DEFAULT_RESIZE_CHOICE);
    expect(parseResizeChoice('{"preset":"nope","maxUnit":"KB"}')).toEqual({ ...DEFAULT_RESIZE_CHOICE, maxUnit: 'KB' });
    expect(parseResizeChoice('{"preset":"1080"}').preset).toBe('1080');
  });
});

describe('ขนาดของไฟล์ต้นฉบับที่ย่อในที่เดิม', () => {
  const shrink = (patch: Partial<ResizeChoice>) => toResize({ ...DEFAULT_SHRINK_CHOICE, ...patch }, SHRINK_OPTIONS);

  it('ความละเอียดเดิมต้องจำกัดขนาดไฟล์ด้วย และไม่มีตัวเลือก 1080 px', () => {
    expect(shrink({ preset: 'original' })).toHaveProperty('error');
    expect(shrink({ preset: 'original', limit: true })).toEqual({ resize: { mode: 'original', maxBytes: 1_048_576 } });
    expect(shrink({ preset: '1080' })).toHaveProperty('error');
    expect(shrink({})).toEqual({ resize: { mode: 'long_edge', px: 2048 } });
  });

  it('ไม่ต่ำกว่า 1280 px และ 300 KB เพื่อให้การจดจำใบหน้าแม่นเท่าเดิม', () => {
    expect(shrink({ preset: 'custom', customPx: '1280' })).toEqual({ resize: { mode: 'long_edge', px: 1280 } });
    expect(shrink({ preset: 'custom', customPx: '1279' })).toEqual({ error: 'ใส่ด้านยาวเป็นจำนวนเต็มระหว่าง 1,280 ถึง 10,000 px', field: 'px' });
    expect(shrink({ limit: true, maxValue: '300', maxUnit: 'KB' })).toEqual({ resize: { mode: 'long_edge', px: 2048, maxBytes: 307_200 } });
    expect(shrink({ limit: true, maxValue: '200', maxUnit: 'KB' })).toEqual({ error: 'ใส่ขนาดไฟล์ระหว่าง 300 KB ถึง 100 MB', field: 'limit' });
  });

  it('ค่าที่เก็บไว้ของงานส่งออกไม่ทำให้ตัวเลือกที่ใช้ไม่ได้หลุดเข้ามา', () => {
    expect(parseResizeChoice('{"preset":"1080"}', DEFAULT_SHRINK_CHOICE, SHRINK_OPTIONS).preset).toBe('2048');
    expect(parseResizeChoice('{"preset":"max","maxValue":"500","maxUnit":"KB"}', DEFAULT_SHRINK_CHOICE, SHRINK_OPTIONS)).toEqual({
      ...DEFAULT_SHRINK_CHOICE,
      preset: 'original',
      limit: true,
      maxValue: '500',
      maxUnit: 'KB',
    });
  });
});
