import { describe, expect, it, vi } from 'vitest';
import { ContextRecovery } from './contextRecovery';
import type { RendererStatus } from './contextRecovery';

function setup(reinit: () => Promise<boolean>): { recovery: ContextRecovery; statuses: RendererStatus[] } {
  vi.useFakeTimers();
  const statuses: RendererStatus[] = [];
  const recovery = new ContextRecovery({
    restoreTimeoutMs: 1000,
    reinit,
    onStatus: (status) => statuses.push(status),
  });
  return { recovery, statuses };
}

describe('ContextRecovery', () => {
  it('starts ok and says nothing', () => {
    const { recovery, statuses } = setup(async () => true);
    expect(recovery.status).toBe('ok');
    expect(statuses).toEqual([]);
    vi.useRealTimers();
  });

  it('returns to ok when the browser restores the context in time, without re-initializing', async () => {
    const reinit = vi.fn(async () => true);
    const { recovery, statuses } = setup(reinit);
    recovery.lost();
    expect(recovery.status).toBe('recovering');
    vi.advanceTimersByTime(500);
    recovery.restored();
    await vi.advanceTimersByTimeAsync(5000);
    expect(reinit).not.toHaveBeenCalled();
    expect(statuses).toEqual(['recovering', 'ok']);
    vi.useRealTimers();
  });

  it('re-initializes when the context does not come back, and recovers if that works', async () => {
    const reinit = vi.fn(async () => true);
    const { recovery, statuses } = setup(reinit);
    recovery.lost();
    await vi.advanceTimersByTimeAsync(1000);
    expect(reinit).toHaveBeenCalledTimes(1);
    expect(recovery.status).toBe('ok');
    expect(statuses).toEqual(['recovering', 'ok']);
    vi.useRealTimers();
  });

  it('degrades when re-initialization fails or throws', async () => {
    for (const reinit of [
      async () => false,
      async () => {
        throw new Error('no webgl');
      },
    ]) {
      const { recovery, statuses } = setup(reinit);
      recovery.lost();
      await vi.advanceTimersByTimeAsync(1000);
      expect(recovery.status).toBe('degraded');
      expect(statuses).toEqual(['recovering', 'degraded']);
      vi.useRealTimers();
    }
  });

  it('still recovers if the browser restores the context after it degraded', async () => {
    const { recovery, statuses } = setup(async () => false);
    recovery.lost();
    await vi.advanceTimersByTimeAsync(1000);
    recovery.restored();
    expect(recovery.status).toBe('ok');
    expect(statuses).toEqual(['recovering', 'degraded', 'ok']);
    vi.useRealTimers();
  });

  it('restarts the wait when the context is lost again while recovering', async () => {
    const reinit = vi.fn(async () => true);
    const { recovery } = setup(reinit);
    recovery.lost();
    await vi.advanceTimersByTimeAsync(800);
    recovery.lost();
    await vi.advanceTimersByTimeAsync(800);
    expect(reinit).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(300);
    expect(reinit).toHaveBeenCalledTimes(1);
    vi.useRealTimers();
  });

  it('does nothing after destroy', async () => {
    const reinit = vi.fn(async () => true);
    const { recovery, statuses } = setup(reinit);
    recovery.lost();
    recovery.destroy();
    await vi.advanceTimersByTimeAsync(5000);
    recovery.lost();
    expect(reinit).not.toHaveBeenCalled();
    expect(statuses).toEqual(['recovering']);
    vi.useRealTimers();
  });
});
