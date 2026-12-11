import { createElement as h, type ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { MemoryRouter } from 'react-router';
import { describe, expect, it } from 'vitest';
import { IpcError } from '@/lib/ipc/client';
import { ErrorState } from './Feedback';
import { HelpLink, WithoutHelpLinks } from './HelpLink';

const render = (node: ReactNode) => renderToStaticMarkup(h(MemoryRouter, null, node));
const folderMissing = new IpcError({ code: 'SOURCE_UNAVAILABLE', message: 'โฟลเดอร์ต้นทางไม่พร้อม', retryable: true });

describe('ลิงก์ "วิธีแก้"', () => {
  it('ชี้ไปหัวข้อในหน้าวิธีใช้', () => {
    const html = render(h(HelpLink, { topic: 'folder-missing' }));
    expect(html).toContain('href="/help?topic=folder-missing"');
    expect(html).toContain('data-testid="help-link-folder-missing"');
  });

  it('กล่องข้อผิดพลาดที่รหัสมีหัวข้อ ได้ลิงก์ไปหัวข้อนั้น', () => {
    expect(render(h(ErrorState, { error: folderMissing }))).toContain('help-link-folder-missing');
  });

  it('ในหน้าต่างซ้อนและหน้าแต่งภาพไม่มีลิงก์ และกล่องไม่เว้นที่ว่างไว้ให้', () => {
    expect(render(h(WithoutHelpLinks, null, h(HelpLink, { topic: 'folder-missing' })))).toBe('');
    const html = render(h(WithoutHelpLinks, null, h(ErrorState, { error: folderMissing })));
    expect(html).not.toContain('help-link');
    expect(html).not.toContain('mt-4 flex');
  });
});
