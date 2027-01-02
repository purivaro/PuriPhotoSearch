import type { EventRootFolder, EventRootYear } from '@/lib/ipc/types';

/** ชื่อโฟลเดอร์ที่เป็นปี (พ.ศ. หรือ ค.ศ.) — ช่วงเดียวกับ core (`event_root::is_year`) */
export const isYearName = (name: string) => /^\d{4}$/.test(name) && Number(name) >= 1900 && Number(name) <= 2700;

/** ส่วนที่ไม่เลือก: ชื่อปี = ทั้งปีรวมงานในอนาคต · key ของโฟลเดอร์ = โฟลเดอร์เดียว */
export type Skipped = ReadonlySet<string>;

const fresh = (year: EventRootYear) => year.folders.filter((folder) => folder.state === 'new');

export function initialSkipped(years: EventRootYear[]): Skipped {
  return new Set(years.flatMap((year) => [...(year.skipped ? [year.name] : []), ...year.folders.filter((folder) => folder.skipped).map((folder) => folder.key)]));
}

export function folderOn(year: EventRootYear, folder: EventRootFolder, skipped: Skipped): boolean {
  return !skipped.has(year.name) && !skipped.has(folder.key);
}

export function yearOn(year: EventRootYear, skipped: Skipped): boolean | 'indeterminate' {
  if (skipped.has(year.name)) return false;
  return fresh(year).some((folder) => skipped.has(folder.key)) ? 'indeterminate' : true;
}

export function toggleYear(year: EventRootYear, on: boolean, skipped: Skipped): Skipped {
  const next = new Set(skipped);
  next.delete(year.name);
  for (const folder of year.folders) next.delete(folder.key);
  if (!on) next.add(year.name);
  return next;
}

/** เลือกโฟลเดอร์เดียวในปีที่ไม่เลือก = เลือกปีนั้นโดยเว้นโฟลเดอร์อื่นที่ยังไม่อยู่ในคลัง */
export function toggleFolder(year: EventRootYear, folder: EventRootFolder, on: boolean, skipped: Skipped): Skipped {
  const next = new Set(skipped);
  if (on && next.delete(year.name)) {
    for (const other of fresh(year)) next.add(other.key);
  }
  if (on) next.delete(folder.key);
  else next.add(folder.key);
  return next;
}

/** จำนวนกิจกรรมที่จะเข้าคลังเมื่อกดยืนยัน */
export function countNew(years: EventRootYear[], skipped: Skipped): number {
  return years.reduce((sum, year) => sum + fresh(year).filter((folder) => folderOn(year, folder, skipped)).length, 0);
}
