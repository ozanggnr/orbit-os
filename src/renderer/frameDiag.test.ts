import { describe, expect, it, vi } from 'vitest';
import { WAKE_QUIET_MS, createFrameDiag, percentile95, startFrameDiag } from './frameDiag';

describe('percentile95', () => {
  it('is zero for no values and the nearest rank otherwise', () => {
    expect(percentile95([])).toBe(0);
    expect(percentile95([5])).toBe(5);
    const values = Array.from({ length: 100 }, (_, index) => index + 1);
    expect(percentile95(values)).toBe(95);
    expect(percentile95([9, 1, 5])).toBe(9);
  });
});

describe('createFrameDiag', () => {
  it('reports gaps between frame starts, draw times and the longest step, then starts over', () => {
    const diag = createFrameDiag();
    diag.record(0, 0.2, 1);
    diag.record(16, 0.9, 2);
    diag.record(33, 0.3, 3);
    const report = diag.flush('interacting');
    expect(report).toEqual({ tier: 'interacting', frames: 3, frameP95Ms: 17, frameMaxMs: 17, renderP95Ms: 3, stepMaxMs: 0.9, wakeMs: null, firstFrameEpochMs: null });
    expect(diag.flush('resting')).toEqual({ tier: 'resting', frames: 0, frameP95Ms: 0, frameMaxMs: 0, renderP95Ms: 0, stepMaxMs: 0, wakeMs: null, firstFrameEpochMs: null });
  });

  it('measures the time from the first pointer after a rest to the end of the next frame', () => {
    const diag = createFrameDiag();
    diag.markPointer(1000); // the first pointer ever counts as a wake
    diag.record(1060, 0.5, 4.5); // the frame ends at 1065
    diag.markPointer(1100); // pointers in a stream are not wakes
    diag.record(1110, 0.5, 1);
    expect(diag.flush('interacting').wakeMs).toBeCloseTo(65);
    expect(diag.flush('interacting').wakeMs).toBeNull();
    diag.markPointer(1100 + WAKE_QUIET_MS); // quiet for 2 s: a new wake
    diag.record(3250, 0, 0);
    expect(diag.flush('interacting').wakeMs).toBeCloseTo(150);
  });

  it('ignores a frame that comes much later than the pointer, and reports the first frame once', () => {
    const diag = createFrameDiag();
    diag.markPointer(0);
    diag.record(60_000, 0, 1);
    diag.markFirstFrame(1_780_000_000_123);
    diag.markFirstFrame(1_780_000_000_999);
    const first = diag.flush('interacting');
    expect(first.wakeMs).toBeNull();
    expect(first.firstFrameEpochMs).toBe(1_780_000_000_123);
    expect(diag.flush('interacting').firstFrameEpochMs).toBeNull();
  });
});

describe('startFrameDiag', () => {
  it('starts nothing when diagnostics are off or the question fails', async () => {
    const setTimer = vi.fn(() => 1);
    expect(await startFrameDiag(() => 'resting', async () => false, setTimer, vi.fn())).toBeNull();
    expect(await startFrameDiag(() => 'resting', async () => Promise.reject(new Error('x')), setTimer, vi.fn())).toBeNull();
    expect(setTimer).not.toHaveBeenCalled();
  });

  it('reports every second while on and stops the timer on stop', async () => {
    let tick: (() => void) | undefined;
    const clearTimer = vi.fn();
    const ask = vi.fn(async () => true);
    const link = await startFrameDiag(
      () => 'static',
      ask,
      (callback) => {
        tick = callback;
        return 7;
      },
      clearTimer,
    );
    expect(link).not.toBeNull();
    link?.diag.record(0, 0.1, 0.5);
    tick?.();
    expect(ask).toHaveBeenLastCalledWith({ tier: 'static', frames: 1, frameP95Ms: 0, frameMaxMs: 0, renderP95Ms: 0.5, stepMaxMs: 0.1, wakeMs: null, firstFrameEpochMs: null });
    link?.stop();
    expect(clearTimer).toHaveBeenCalledWith(7);
  });
});
