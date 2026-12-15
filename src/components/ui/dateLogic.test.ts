import { describe, expect, it } from 'vitest';
import { addDays, addMonths, formatEditable, formatWithWeekday, inRange, monthGrid, monthRange, parseTyped, toIso, todayIso, weekday, yearRange } from './dateLogic';

describe('parseTyped', () => {
  it('reads Thai-style day/month/year with a Buddhist year', () => {
    for (const text of ['15/11/2569', '15-11-2569', '15.11.2569', '15 11 2569', ' 15/11/2569 ', '15112569', '15/11/69']) {
      expect(parseTyped(text), text).toBe('2026-11-15');
    }
    expect(parseTyped('1/2/2569')).toBe('2026-02-01');
    expect(parseTyped('๑๕/๑๑/๒๕๖๙')).toBe('2026-11-15');
  });

  it('reads a Christian year when the year is below 2400, and ISO order either way', () => {
    expect(parseTyped('15/11/2026')).toBe('2026-11-15');
    expect(parseTyped('2026-11-15')).toBe('2026-11-15');
    expect(parseTyped('2569-11-15')).toBe('2026-11-15');
    expect(parseTyped('2026/1/5')).toBe('2026-01-05');
  });

  it('refuses dates that do not exist and text that is not a date', () => {
    for (const text of ['', '31/02/2569', '29/02/2569', '0/1/2569', '15/13/2569', '15/11', '15/11/256', 'พรุ่งนี้', '2026-13-01', '15//2569']) {
      expect(parseTyped(text), text).toBeNull();
    }
    // 2571 (ค.ศ. 2028) เป็นปีอธิกสุรทิน
    expect(parseTyped('29/02/2571')).toBe('2028-02-29');
  });
});

describe('date arithmetic', () => {
  it('builds only real dates', () => {
    expect(toIso(2026, 11, 15)).toBe('2026-11-15');
    expect(toIso(2026, 2, 30)).toBeNull();
    expect(toIso(2026, 0, 1)).toBeNull();
  });

  it('moves by days across months and years', () => {
    expect(addDays('2026-12-31', 1)).toBe('2027-01-01');
    expect(addDays('2026-03-01', -1)).toBe('2026-02-28');
    expect(addDays('2026-11-15', 7)).toBe('2026-11-22');
  });

  it('moves by months and clamps the day to the end of the month', () => {
    expect(addMonths('2026-01-31', 1)).toBe('2026-02-28');
    expect(addMonths('2028-01-31', 1)).toBe('2028-02-29');
    expect(addMonths('2026-12-15', 1)).toBe('2027-01-15');
    expect(addMonths('2026-01-15', -1)).toBe('2025-12-15');
    expect(addMonths('2026-11-15', -24)).toBe('2024-11-15');
  });

  it('knows the weekday (2026-11-28 is a Saturday)', () => {
    expect(weekday('2026-11-28')).toBe(6);
    expect(formatWithWeekday('2026-11-28')).toBe('เสาร์ 28 พ.ย. 2569');
    expect(formatEditable('2026-02-01')).toBe('01/02/2569');
  });

  it('checks a range with open ends', () => {
    expect(inRange('2026-11-15', '2026-11-15', '2026-11-15')).toBe(true);
    expect(inRange('2026-11-14', '2026-11-15', null)).toBe(false);
    expect(inRange('2026-11-16', undefined, '2026-11-15')).toBe(false);
    expect(inRange('2026-11-16')).toBe(true);
  });
});

describe('todayIso', () => {
  it('is the local calendar day, also in the small hours (not the UTC day)', () => {
    // 02:00 ตามเวลาของเครื่องในวันที่ 15: วันท้องถิ่นคือ 15 เสมอ ไม่ว่าเครื่องตั้ง timezone อะไร
    // (toISOString ของเวลานี้ในไทยคือ 14T19:00Z — ถ้าใช้ จะได้เมื่อวาน)
    expect(todayIso(new Date(2026, 10, 15, 2, 0, 0))).toBe('2026-11-15');
    expect(todayIso(new Date(2026, 0, 1, 0, 30, 0))).toBe('2026-01-01');
    expect(todayIso(new Date(2026, 11, 31, 23, 59, 0))).toBe('2026-12-31');
  });
});

describe('monthGrid', () => {
  it('is always six weeks starting on Sunday and marks days outside the month', () => {
    const grid = monthGrid(2026, 11); // 1 พ.ย. 2569 เป็นวันอาทิตย์
    expect(grid).toHaveLength(42);
    expect(grid[0]).toEqual({ iso: '2026-11-01', day: 1, inMonth: true });
    expect(grid[29]).toEqual({ iso: '2026-11-30', day: 30, inMonth: true });
    expect(grid[30]).toEqual({ iso: '2026-12-01', day: 1, inMonth: false });

    const december = monthGrid(2026, 12); // 1 ธ.ค. เป็นวันอังคาร
    expect(december[0]).toEqual({ iso: '2026-11-29', day: 29, inMonth: false });
    expect(december[2]).toEqual({ iso: '2026-12-01', day: 1, inMonth: true });
    expect(december.every((cell, i) => weekday(cell.iso) === i % 7)).toBe(true);
  });
});

describe('ready-made ranges', () => {
  it('covers the whole month, across a year boundary too', () => {
    expect(monthRange('2026-12-15')).toEqual({ from: '2026-12-01', to: '2026-12-31' });
    expect(monthRange('2026-12-15', -1)).toEqual({ from: '2026-11-01', to: '2026-11-30' });
    expect(monthRange('2026-01-31', -1)).toEqual({ from: '2025-12-01', to: '2025-12-31' });
    expect(monthRange('2026-03-31', -1)).toEqual({ from: '2026-02-01', to: '2026-02-28' });
  });

  it('covers the whole calendar year', () => {
    expect(yearRange('2026-12-15')).toEqual({ from: '2026-01-01', to: '2026-12-31' });
    expect(yearRange('2026-12-15', -1)).toEqual({ from: '2025-01-01', to: '2025-12-31' });
  });
});
