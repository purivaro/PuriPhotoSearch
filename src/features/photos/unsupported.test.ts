import { describe, expect, it } from 'vitest';
import { missingParts, missingTip } from './unsupported';

describe('missingParts', () => {
  it('says what each Lightroom name means', () => {
    expect(missingParts(['Profile “Adobe Portrait”', 'แก้เลนส์ (Lens Corrections)'])).toEqual([
      'Profile “Adobe Portrait” — โทนสีตั้งต้นของ Lightroom',
      'แก้เลนส์ — ขอบภาพโค้งและมุมมืดที่เกิดจากเลนส์',
    ]);
  });
  it('counts masks together and keeps unknown names', () => {
    expect(missingParts(['Mask “Eyes”', 'ลดนอยส์: Contrast 20', 'Mask “Brush”'])).toEqual(['ลดนอยส์: Contrast 20', 'Mask 2 อัน']);
  });
  it('has nothing to say when nothing is missing', () => {
    expect(missingTip([])).toBe('');
  });
});
