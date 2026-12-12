import { describe, expect, it } from 'vitest';
import { DEFAULT_FILTERS, coappearanceSearchPath, filterIdentity, filtersToQuery, filtersToSearch, groupSearchPath, hasActiveFilters, parseFilters } from './searchParams';

describe('เงื่อนไขค้นหา ↔ URL', () => {
  it('ค่าเริ่มต้นไม่เขียนอะไรลง URL', () => {
    expect(filtersToSearch(DEFAULT_FILTERS).toString()).toBe('');
    expect(parseFilters(new URLSearchParams(''))).toEqual(DEFAULT_FILTERS);
    expect(hasActiveFilters(DEFAULT_FILTERS)).toBe(false);
  });

  it('ไปกลับได้ค่าเดิม รวมข้อความไทยและเครื่องหมาย', () => {
    const filters = {
      ...DEFAULT_FILTERS,
      text: 'พระมหา "อนวัช" 100%',
      personIds: ['p1', 'p2'],
      groupIds: ['g1', 'g2'],
      personMode: 'any' as const,
      eventIds: ['e9'],
      dateField: 'event_date' as const,
      from: '2026-11-01',
      to: '2026-11-30',
      includeUnknownDate: true,
      faceFilter: 'no_person' as const,
      sort: 'filename' as const,
      editFilter: 'unedited' as const,
      flagFilter: 'picked' as const,
    };
    const round = parseFilters(new URLSearchParams(filtersToSearch(filters).toString()));
    expect(round).toEqual(filters);
  });

  it('กลุ่มบุคคล: เป็นเงื่อนไขที่ทำให้ผลแคบลง อยู่ใน URL และส่งไปค้นเฉพาะเมื่อเลือก', () => {
    const grouped = { ...DEFAULT_FILTERS, groupIds: ['g1', 'g2'] };
    expect(hasActiveFilters(grouped)).toBe(true);
    expect(filtersToSearch(grouped).toString()).toBe('g=g1%2Cg2');
    expect(parseFilters(new URLSearchParams('g=g1,g1,,g2')).groupIds).toEqual(['g1', 'g2']);
    expect(filtersToQuery(grouped, 100).groupIds).toEqual(['g1', 'g2']);
    expect('groupIds' in filtersToQuery(DEFAULT_FILTERS, 100)).toBe(false);
    expect(filterIdentity(grouped)).not.toBe(filterIdentity({ ...grouped, groupIds: ['g1'] }));
    expect(groupSearchPath('g9')).toBe('/search?g=g9');
  });

  it('ตัด ID ซ้ำ และไม่รับค่าที่ไม่รู้จัก', () => {
    const parsed = parseFilters(new URLSearchParams('p=a,b,a,,b&pm=weird&sort=drop&face=x&from=18/11/2026&ed=done&fl=best'));
    expect(parsed.editFilter).toBe('any');
    expect(parsed.flagFilter).toBe('any');
    expect(parsed.personIds).toEqual(['a', 'b']);
    expect(parsed.personMode).toBe('all');
    expect(parsed.sort).toBe('taken_desc');
    expect(parsed.faceFilter).toBe('any');
    expect(parsed.from).toBe('');
  });

  it('โหมด any มีความหมายเมื่อเลือกเกินหนึ่งคนเท่านั้น', () => {
    const one = filtersToSearch({ ...DEFAULT_FILTERS, personIds: ['a'], personMode: 'any' });
    expect(one.has('pm')).toBe(false);
  });
});

describe('เงื่อนไข → คำขอไป Rust', () => {
  it('ไม่ส่ง date เมื่อไม่ได้กำหนดช่วง และตัดช่องว่างของข้อความ', () => {
    const query = filtersToQuery({ ...DEFAULT_FILTERS, text: '  ภูริ ', includeUnknownDate: true }, 100);
    expect(query.text).toBe('ภูริ');
    expect(query.date).toBeUndefined();
    expect(query.limit).toBe(100);
  });

  it('ตัวกรองการแต่ง: ส่งเฉพาะเมื่อเลือก และนับเป็นเงื่อนไข (ล้างได้)', () => {
    expect(filtersToQuery(DEFAULT_FILTERS, 100).editFilter).toBeUndefined();
    const unedited = { ...DEFAULT_FILTERS, editFilter: 'unedited' as const };
    expect(filtersToQuery(unedited, 100).editFilter).toBe('unedited');
    expect(filtersToSearch(unedited).toString()).toBe('ed=unedited');
    expect(hasActiveFilters(unedited)).toBe(true);
  });

  it('ตัวกรองการคัด: ส่งเฉพาะเมื่อเลือก ใช้ร่วมกับตัวกรองการแต่งได้', () => {
    expect(filtersToQuery(DEFAULT_FILTERS, 100).flagFilter).toBeUndefined();
    const picks = { ...DEFAULT_FILTERS, flagFilter: 'picked' as const, editFilter: 'unedited' as const };
    expect(filtersToQuery(picks, 100)).toMatchObject({ flagFilter: 'picked', editFilter: 'unedited' });
    expect(filtersToSearch(picks).toString()).toBe('ed=unedited&fl=picked');
    expect(hasActiveFilters({ ...DEFAULT_FILTERS, flagFilter: 'rejected' })).toBe(true);
  });

  it('ส่งช่วงวันที่ตาม field ที่เลือก', () => {
    const query = filtersToQuery({ ...DEFAULT_FILTERS, dateField: 'event_date', from: '2026-11-18' }, 50);
    expect(query.date).toEqual({ field: 'event_date', includeUnknown: false, from: '2026-11-18' });
  });

  it('การเรียงไม่ถือว่าเงื่อนไขเปลี่ยน', () => {
    const a = { ...DEFAULT_FILTERS, personIds: ['x'] };
    expect(filterIdentity(a)).toBe(filterIdentity({ ...a, sort: 'filename' }));
    expect(filterIdentity(a)).not.toBe(filterIdentity({ ...a, personIds: ['y'] }));
  });

  it('ลิงก์ปรากฏร่วมในภาพเป็น AND ของสองคน นับเฉพาะที่ยืนยันแล้ว (ตรงกับตัวเลขปรากฏร่วม)', () => {
    const path = coappearanceSearchPath('a', 'b');
    const parsed = parseFilters(new URLSearchParams(path.split('?')[1]));
    expect(parsed.personIds).toEqual(['a', 'b']);
    expect(parsed.personMode).toBe('all');
    expect(parsed.includeAi).toBe(false);
  });

  it('รวมรูปที่ AI จัดให้เป็นค่าเริ่มต้น ปิดได้ด้วย ai=0 และส่งต่อถึงคำค้น', () => {
    expect(parseFilters(new URLSearchParams('p=a')).includeAi).toBe(true);
    expect(filtersToQuery({ ...DEFAULT_FILTERS, personIds: ['a'] }, 100).includeSuggested).toBe(true);
    const off = { ...DEFAULT_FILTERS, personIds: ['a'], includeAi: false };
    expect(filtersToSearch(off).toString()).toBe('p=a&ai=0');
    expect(parseFilters(new URLSearchParams('p=a&ai=0'))).toEqual(off);
    expect(filtersToQuery(off, 100).includeSuggested).toBe(false);
    // เปิด/ปิดแล้วชุดผลเปลี่ยน: รูปที่เลือกไว้ต้องถูกล้าง
    expect(filterIdentity(off)).not.toBe(filterIdentity({ ...off, includeAi: true }));
  });
});
