import { describe, expect, it } from 'vitest';
import { eventExportForm, parseEventExport, withDraft } from './eventExportChoice';
import { DEFAULT_NAMING_CHOICE } from './outputChoice';
import { DEFAULT_RESIZE_CHOICE } from './resizeChoice';

const suggestion = { root: '/Photos', yearFolder: '/Photos/2570', folderName: '700101 ตักบาตร', previous: null, picked: 3, notRejected: 9, total: 10 };

describe('eventExportForm', () => {
  it('starts from what the app suggests, and keeps what was typed for that job only', () => {
    expect(eventExportForm(suggestion, undefined)).toEqual({ photos: 'picked', yearFolder: '/Photos/2570', folderName: '700101 ตักบาตร' });
    const saved = withDraft(parseEventExport(null), 'job-1', { folderName: '700101 ตักบาตรปีใหม่' });
    const both = withDraft(saved, 'job-1', { photos: 'not_rejected' });
    expect(eventExportForm(suggestion, both.drafts['job-1'])).toEqual({ photos: 'not_rejected', yearFolder: '/Photos/2570', folderName: '700101 ตักบาตรปีใหม่' });
    expect(eventExportForm(suggestion, both.drafts['job-2']).folderName).toBe('700101 ตักบาตร');
    expect(withDraft(both, 'job-1', null).drafts).toEqual({});
  });

  it('keeps an emptied name empty instead of putting the suggestion back while typing', () => {
    expect(eventExportForm(suggestion, { folderName: '' }).folderName).toBe('');
  });

  it('falls back to every photo not rejected when nothing is picked any more', () => {
    expect(eventExportForm({ ...suggestion, picked: 0 }, { photos: 'picked' }).photos).toBe('not_rejected');
  });
});

describe('parseEventExport', () => {
  it('defaults to the original size and names', () => {
    expect(parseEventExport(null)).toEqual({ resize: DEFAULT_RESIZE_CHOICE, naming: DEFAULT_NAMING_CHOICE, drafts: {} });
    expect(parseEventExport('{broken')).toEqual(parseEventExport(null));
  });

  it('reads back what was saved and ignores values it does not know', () => {
    const settings = withDraft(parseEventExport(null), 'j', { yearFolder: '/Photos/2571', photos: 'picked' });
    expect(parseEventExport(JSON.stringify(settings))).toEqual(settings);
    expect(parseEventExport(JSON.stringify({ drafts: { j: { photos: 'all', folderName: 3 } } })).drafts.j).toEqual({});
  });
});
