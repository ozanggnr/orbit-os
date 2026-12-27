import { describe, expect, it } from 'vitest';
import { needsTaskbarBottomInset } from './safeInset';

describe('needsTaskbarBottomInset', () => {
  it('applies only in desktop mode when hideTaskbar is enabled and safe mode is off', () => {
    expect(needsTaskbarBottomInset('desktop-bottom', true, null)).toBe(true);
    expect(needsTaskbarBottomInset('desktop-workerw', true, null)).toBe(true);
    expect(needsTaskbarBottomInset('desktop-bottom', true, undefined)).toBe(true);
  });

  it('does not apply in floating mode, when hideTaskbar is off, when status is missing, or in safe mode', () => {
    expect(needsTaskbarBottomInset('floating', true, null)).toBe(false);
    expect(needsTaskbarBottomInset('desktop-bottom', false, null)).toBe(false);
    expect(needsTaskbarBottomInset(undefined, true, null)).toBe(false);
    expect(needsTaskbarBottomInset('desktop-bottom', true, 'flag')).toBe(false);
    expect(needsTaskbarBottomInset('desktop-bottom', true, 'hotkey')).toBe(false);
    expect(needsTaskbarBottomInset('desktop-bottom', true, 'crashLoop')).toBe(false);
  });
});
