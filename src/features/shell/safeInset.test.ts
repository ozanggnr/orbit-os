import { describe, expect, it } from 'vitest';
import { needsTaskbarBottomInset } from './safeInset';

describe('needsTaskbarBottomInset', () => {
  it('applies only in desktop mode when the taskbar stays visible and safe mode is off', () => {
    expect(needsTaskbarBottomInset('desktop-bottom', false, null)).toBe(true);
    expect(needsTaskbarBottomInset('desktop-workerw', false, null)).toBe(true);
    expect(needsTaskbarBottomInset('desktop-bottom', false, undefined)).toBe(true);
  });

  it('does not apply while Orbit hides the taskbar, in floating mode, without status, or in safe mode', () => {
    expect(needsTaskbarBottomInset('desktop-bottom', true, null)).toBe(false);
    expect(needsTaskbarBottomInset('floating', false, null)).toBe(false);
    expect(needsTaskbarBottomInset(undefined, false, null)).toBe(false);
    expect(needsTaskbarBottomInset('desktop-bottom', false, 'flag')).toBe(false);
    expect(needsTaskbarBottomInset('desktop-bottom', false, 'hotkey')).toBe(false);
    expect(needsTaskbarBottomInset('desktop-bottom', false, 'crashLoop')).toBe(false);
  });
});
