import type { EditFilter, FlagFilter, Id, PersonMode, SearchParams } from '@/lib/ipc/types';
import type { PhotoQuery } from '@/lib/queries';

/** เงื่อนไขค้นหาของหน้า S06 เก็บใน URL เพื่อย้อนกลับ/แชร์ภายในแอปได้ */
export interface SearchFilters {
  text: string;
  personIds: Id[];
  personMode: PersonMode;
  /** กลุ่มบุคคล: รูปที่มีสมาชิกของกลุ่มใดกลุ่มหนึ่งที่เลือก */
  groupIds: Id[];
  eventIds: Id[];
  dateField: 'photo_taken' | 'event_date';
  from: string;
  to: string;
  includeUnknownDate: boolean;
  faceFilter: SearchParams['faceFilter'];
  sort: SearchParams['sort'];
  /** นับรูปที่ AI จัดให้ด้วย (ค่าเริ่มต้น); ปิด = เฉพาะรูปที่มีคนยืนยันแล้ว */
  includeAi: boolean;
  /** การแต่งในแอป: ทั้งหมด / ยังไม่แต่ง / แต่งแล้ว */
  editFilter: EditFilter;
  /** การคัด: ทั้งหมด / เลือกไว้ / ยังไม่คัด / ไม่เอา */
  flagFilter: FlagFilter;
}

export const DEFAULT_FILTERS: SearchFilters = {
  text: '',
  personIds: [],
  personMode: 'all',
  groupIds: [],
  eventIds: [],
  dateField: 'photo_taken',
  from: '',
  to: '',
  includeUnknownDate: false,
  faceFilter: 'any',
  sort: 'taken_desc',
  includeAi: true,
  editFilter: 'any',
  flagFilter: 'any',
};

const SORTS: SearchParams['sort'][] = ['taken_desc', 'taken_asc', 'added_desc', 'filename'];
const FACE_FILTERS: SearchParams['faceFilter'][] = ['any', 'has_faces', 'no_person'];
const EDIT_FILTERS: EditFilter[] = ['any', 'edited', 'unedited'];

/** อ่านตัวกรองการคัดจาก URL (ค่าแปลกปลอม = ทั้งหมด) */
export function parseFlagFilter(value: string | null): FlagFilter {
  return value === 'picked' || value === 'unflagged' || value === 'rejected' ? value : 'any';
}

/** อ่านตัวกรองการแต่งจาก URL (ค่าแปลกปลอม = ทั้งหมด) */
export function parseEditFilter(value: string | null): EditFilter {
  return value && (EDIT_FILTERS as string[]).includes(value) ? (value as EditFilter) : 'any';
}

/** อ่านตัวกรองสถานะใบหน้าจาก URL (ค่าแปลกปลอม = ทั้งหมด) */
export function parseFaceFilter(value: string | null): SearchParams['faceFilter'] {
  return value && (FACE_FILTERS as string[]).includes(value) ? (value as SearchParams['faceFilter']) : 'any';
}

/** อ่านการเรียงจาก URL (ไม่มีหรือค่าแปลกปลอม = ค่าเริ่มต้นของหน้านั้น) */
export function parseSort(value: string | null, fallback: SearchParams['sort']): SearchParams['sort'] {
  return value && (SORTS as string[]).includes(value) ? (value as SearchParams['sort']) : fallback;
}

const ISO_DATE = /^\d{4}-\d{2}-\d{2}$/;

function list(value: string | null): Id[] {
  if (!value) return [];
  // ID ซ้ำใน URL ต้องไม่ทำให้เงื่อนไข/จำนวนเพี้ยน
  return [...new Set(value.split(',').map((v) => v.trim()).filter(Boolean))];
}

export function parseFilters(search: URLSearchParams): SearchFilters {
  const from = search.get('from') ?? '';
  const to = search.get('to') ?? '';
  return {
    text: search.get('q') ?? '',
    personIds: list(search.get('p')),
    personMode: search.get('pm') === 'any' ? 'any' : 'all',
    groupIds: list(search.get('g')),
    eventIds: list(search.get('e')),
    dateField: search.get('df') === 'event_date' ? 'event_date' : 'photo_taken',
    from: ISO_DATE.test(from) ? from : '',
    to: ISO_DATE.test(to) ? to : '',
    includeUnknownDate: search.get('unk') === '1',
    faceFilter: parseFaceFilter(search.get('face')),
    sort: parseSort(search.get('sort'), 'taken_desc'),
    includeAi: search.get('ai') !== '0',
    editFilter: parseEditFilter(search.get('ed')),
    flagFilter: parseFlagFilter(search.get('fl')),
  };
}

/** เขียนเฉพาะค่าที่ต่างจากค่าเริ่มต้น URL จึงสั้นและเทียบกันได้ */
export function filtersToSearch(filters: SearchFilters): URLSearchParams {
  const out = new URLSearchParams();
  const text = filters.text.trim();
  if (text) out.set('q', text);
  if (filters.personIds.length) out.set('p', filters.personIds.join(','));
  if (filters.personIds.length > 1 && filters.personMode === 'any') out.set('pm', 'any');
  if (filters.groupIds.length) out.set('g', filters.groupIds.join(','));
  if (filters.eventIds.length) out.set('e', filters.eventIds.join(','));
  if (hasDateFilter(filters)) {
    if (filters.dateField === 'event_date') out.set('df', 'event_date');
    if (filters.from) out.set('from', filters.from);
    if (filters.to) out.set('to', filters.to);
    if (filters.includeUnknownDate) out.set('unk', '1');
  }
  if (filters.faceFilter !== 'any') out.set('face', filters.faceFilter);
  if (filters.sort !== 'taken_desc') out.set('sort', filters.sort);
  if (!filters.includeAi) out.set('ai', '0');
  if (filters.editFilter !== 'any') out.set('ed', filters.editFilter);
  if (filters.flagFilter !== 'any') out.set('fl', filters.flagFilter);
  return out;
}

export function hasDateFilter(filters: Pick<SearchFilters, 'from' | 'to'>): boolean {
  return Boolean(filters.from || filters.to);
}

/** มีเงื่อนไขที่ทำให้ผลแคบลงหรือไม่ (ไม่นับการเรียง) */
export function hasActiveFilters(filters: SearchFilters): boolean {
  return Boolean(
    filters.text.trim() ||
      filters.personIds.length ||
      filters.groupIds.length ||
      filters.eventIds.length ||
      hasDateFilter(filters) ||
      filters.faceFilter !== 'any' ||
      filters.editFilter !== 'any' ||
      filters.flagFilter !== 'any',
  );
}

export function filtersToQuery(filters: SearchFilters, limit: number): PhotoQuery {
  const text = filters.text.trim();
  const query: PhotoQuery = {
    personIds: filters.personIds,
    personMode: filters.personMode,
    eventIds: filters.eventIds,
    faceFilter: filters.faceFilter,
    sort: filters.sort,
    limit,
    includeSuggested: filters.includeAi,
  };
  if (text) query.text = text;
  if (filters.groupIds.length) query.groupIds = filters.groupIds;
  if (filters.editFilter !== 'any') query.editFilter = filters.editFilter;
  if (filters.flagFilter !== 'any') query.flagFilter = filters.flagFilter;
  if (hasDateFilter(filters)) {
    query.date = { field: filters.dateField, includeUnknown: filters.includeUnknownDate };
    if (filters.from) query.date.from = filters.from;
    if (filters.to) query.date.to = filters.to;
  }
  return query;
}

/** กุญแจเทียบว่า "เงื่อนไข" เปลี่ยนหรือไม่ (การเรียงไม่ทำให้ชุดผลเปลี่ยน) */
export function filterIdentity(filters: SearchFilters): string {
  const search = filtersToSearch({ ...filters, sort: 'taken_desc' });
  search.sort();
  return search.toString();
}

/** ลิงก์ค้นรูปที่ A และ B อยู่ด้วยกัน: ยืนยันแล้วเท่านั้น (ตรงกับตัวเลข "ปรากฏร่วม"), ต้องมีทุกคน (Blueprint 11.7) */
export function coappearanceSearchPath(personA: Id, personB: Id, scope?: Pick<SearchFilters, 'eventIds'>): string {
  const search = filtersToSearch({ ...DEFAULT_FILTERS, personIds: [personA, personB], personMode: 'all', eventIds: scope?.eventIds ?? [], includeAi: false });
  return `/search?${search.toString()}`;
}

export function personSearchPath(personId: Id): string {
  return `/search?${filtersToSearch({ ...DEFAULT_FILTERS, personIds: [personId] }).toString()}`;
}

/** ลิงก์ค้นรูปที่มีคนในกลุ่มนี้ (จากหน้าจัดกลุ่ม) */
export function groupSearchPath(groupId: Id): string {
  return `/search?${filtersToSearch({ ...DEFAULT_FILTERS, groupIds: [groupId] }).toString()}`;
}

export function textSearchPath(text: string): string {
  return `/search?${filtersToSearch({ ...DEFAULT_FILTERS, text }).toString()}`;
}
