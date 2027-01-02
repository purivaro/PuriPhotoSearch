import { describe, expect, it } from 'vitest';
import {
  DEFAULT_FOLDER_CHOICE,
  DEFAULT_NAMING_CHOICE,
  customFolderName,
  parseFolderChoice,
  parseNamingChoice,
  sourceKey,
  toFolder,
  toNaming,
  type NamingChoice,
} from './outputChoice';

const JOB = ['700101 ตักบาตร'];
const naming = (patch: Partial<NamingChoice>): NamingChoice => ({ ...DEFAULT_NAMING_CHOICE, custom: true, ...patch });

describe('โฟลเดอร์ที่วางสำเนา', () => {
  it('ชื่อที่ตั้งเองเป็นของงานนั้น งานอื่นเริ่มจากชื่อโฟลเดอร์ของงานนั้นเอง', () => {
    const typed = { mode: 'custom' as const, name: 'รูปโยมแม่', nameFor: sourceKey(JOB) };
    expect(toFolder(typed, JOB)).toEqual({ folder: { mode: 'custom', name: 'รูปโยมแม่' } });
    expect(toFolder(typed, ['700102 งานเย็น'])).toEqual({ folder: { mode: 'custom', name: '700102 งานเย็น' } });
    expect(customFolderName(DEFAULT_FOLDER_CHOICE, JOB)).toBe('700101 ตักบาตร');
    expect(toFolder({ ...typed, name: '  ' }, JOB)).toHaveProperty('error');
    expect(toFolder(typed, undefined), 'ยังไม่รู้ว่าเป็นงานไหน: รอแผนแรก').toEqual({ folder: { mode: 'none' } });
  });

  it('ค่าที่เก็บไว้เสียหายใช้ค่าเริ่มต้น', () => {
    for (const bad of [null, '{oops', '3', '{"mode":"x"}']) expect(parseFolderChoice(bad)).toEqual(DEFAULT_FOLDER_CHOICE);
    expect(parseFolderChoice('{"mode":"source"}').mode).toBe('source');
  });
});

describe('ชื่อไฟล์ของสำเนา', () => {
  it('ชื่อเดิม = ไม่ส่งคำสั่งตั้งชื่อ', () => {
    expect(toNaming(DEFAULT_NAMING_CHOICE, 5)).toEqual({ naming: null });
  });

  it('ส่งส่วนตามลำดับที่เรียง เลขเริ่มเป็นตัวเลข', () => {
    expect(toNaming(naming({ parts: [{ kind: 'text', text: 'งาน' }, { kind: 'number', digits: 4, start: ' 45 ' }], separator: '-' }), 5)).toEqual({
      naming: { separator: '-', order: 'taken', parts: [{ kind: 'text', text: 'งาน' }, { kind: 'number', digits: 4, start: 45 }] },
    });
  });

  it('บอกสิ่งที่ยังขาด', () => {
    expect(toNaming(naming({ parts: [] }), 1)).toHaveProperty('error');
    expect(toNaming(naming({ parts: [{ kind: 'text', text: ' ' }] }), 1)).toHaveProperty('error');
    for (const start of ['', '-1', '1.5', 'ก']) expect(toNaming(naming({ parts: [{ kind: 'number', digits: 3, start }] }), 1)).toHaveProperty('error');
    expect(toNaming(naming({ parts: [{ kind: 'folder' }] }), 2)).toHaveProperty('error');
    expect(toNaming(naming({ parts: [{ kind: 'folder' }] }), 1)).toHaveProperty('naming');
  });

  it('อ่านค่าที่เก็บไว้ ส่วนที่ไม่รู้จักถูกข้าม', () => {
    const saved = naming({ parts: [{ kind: 'date', format: 'ce_dash' }, { kind: 'original' }], separator: '', order: 'name' });
    expect(parseNamingChoice(JSON.stringify(saved))).toEqual(saved);
    expect(parseNamingChoice('{"custom":true,"parts":[{"kind":"?"}]}')).toEqual(DEFAULT_NAMING_CHOICE);
    expect(parseNamingChoice('{"custom":true,"separator":"/","parts":[{"kind":"number","digits":99}]}')).toEqual(naming({ parts: [{ kind: 'number', digits: 3, start: '1' }] }));
  });
});
