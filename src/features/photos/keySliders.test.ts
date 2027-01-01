import { describe, expect, it } from 'vitest';
import { keyTarget, nudged, plusMinus } from './keySliders';

describe('แป้น + − ปรับแถบที่เลือกไว้ (DECISIONS ข้อ 86)', () => {
  it('uses the chosen slider while it is on screen, then the mask exposure, then the photo exposure', () => {
    expect(keyTarget(undefined, new Set(['editor-exposure', 'editor-contrast']))).toBe('editor-exposure');
    expect(keyTarget('editor-contrast', new Set(['editor-exposure', 'editor-contrast']))).toBe('editor-contrast');
    expect(keyTarget('editor-vignette-amount', new Set(['editor-exposure']))).toBe('editor-exposure');
    expect(keyTarget('mask-clarity', new Set(['mask-exposure', 'mask-clarity']))).toBe('mask-clarity');
    expect(keyTarget('mask-brush-size', new Set(['mask-exposure']))).toBe('mask-exposure');
    expect(keyTarget('editor-contrast', new Set())).toBe('editor-exposure');
  });

  it('moves one readable step, stays inside the slider and leaves no float noise', () => {
    const exposure = { min: -3, max: 3, step: 0.05, keyStep: 0.1 };
    expect(nudged({ ...exposure, value: 0.2 }, 1)).toBe(0.3);
    expect(nudged({ ...exposure, value: 2.95 }, 1)).toBe(3);
    const contrast = { min: -100, max: 100, step: 1 };
    expect(nudged({ ...contrast, value: 13 }, 1)).toBe(18);
    expect(nudged({ ...contrast, value: -98 }, -1)).toBe(-100);
    expect(nudged({ min: 0.5, max: 3, step: 0.1, value: 1 }, -1)).toBe(0.9);
  });

  it('reads the keys on Thai and English keyboards and on the number pad', () => {
    expect(plusMinus({ key: '=', code: 'Equal' })).toBe(1);
    expect(plusMinus({ key: '+', code: 'NumpadAdd' })).toBe(1);
    expect(plusMinus({ key: 'ช', code: 'Equal' })).toBe(1);
    expect(plusMinus({ key: '-', code: 'NumpadSubtract' })).toBe(-1);
    expect(plusMinus({ key: 'ข', code: 'Minus' })).toBe(-1);
    expect(plusMinus({ key: '0', code: 'Digit0' })).toBe(0);
  });
});
