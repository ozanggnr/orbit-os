import { describe, expect, it } from 'vitest';
import { BOUNDARY_MARGIN_MS, MINUTE_MS, createMinuteClock, msUntilNextMinute } from './minuteClock';
import type { ClockHost } from './minuteClock';

/** A host with a clock and timers that the test moves by hand. */
function fakeHost(start: number): ClockHost & { advance(ms: number): void; pending(): number } {
  let now = start;
  let nextHandle = 1;
  const timers = new Map<number, { at: number; run: () => void }>();
  return {
    now: () => now,
    setTimer(run, ms) {
      const handle = nextHandle;
      nextHandle += 1;
      timers.set(handle, { at: now + ms, run });
      return handle;
    },
    clearTimer: (handle) => void timers.delete(handle),
    pending: () => timers.size,
    advance(ms) {
      const end = now + ms;
      for (;;) {
        const due = [...timers.entries()].filter(([, timer]) => timer.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
        if (due === undefined) break;
        timers.delete(due[0]);
        now = due[1].at;
        due[1].run();
      }
      now = end;
    },
  };
}

describe('msUntilNextMinute', () => {
  it('waits for just after the next full minute', () => {
    expect(msUntilNextMinute(0)).toBe(MINUTE_MS + BOUNDARY_MARGIN_MS);
    expect(msUntilNextMinute(MINUTE_MS - 1)).toBe(1 + BOUNDARY_MARGIN_MS);
    expect(msUntilNextMinute(10 * MINUTE_MS + 25_000)).toBe(35_000 + BOUNDARY_MARGIN_MS);
  });
});

describe('createMinuteClock', () => {
  it('has no timer while nobody listens', () => {
    const host = fakeHost(1_000);
    const clock = createMinuteClock(host);
    expect(host.pending()).toBe(0);
    const stop = clock.subscribe(() => undefined);
    expect(host.pending()).toBe(1);
    stop();
    expect(host.pending()).toBe(0);
    expect(clock.listenerCount()).toBe(0);
  });

  it('tells every listener once per minute, at the boundary', () => {
    const host = fakeHost(10 * MINUTE_MS + 20_000);
    const clock = createMinuteClock(host);
    const first: number[] = [];
    const second: number[] = [];
    clock.subscribe((now) => first.push(now));
    clock.subscribe((now) => second.push(now));
    host.advance(39_000);
    expect(first).toEqual([]);
    host.advance(2_000);
    expect(first).toHaveLength(1);
    expect(Math.floor((first[0] ?? 0) / MINUTE_MS)).toBe(11);
    expect(second).toEqual(first);
    host.advance(3 * MINUTE_MS);
    expect(first).toHaveLength(4);
  });

  it('uses one timer however many listeners there are', () => {
    const host = fakeHost(0);
    const clock = createMinuteClock(host);
    for (let i = 0; i < 5; i += 1) clock.subscribe(() => undefined);
    expect(host.pending()).toBe(1);
  });

  it('does not announce a minute twice when the timer comes early', () => {
    const host = fakeHost(5 * MINUTE_MS + 59_990);
    const clock = createMinuteClock(host);
    const seen: number[] = [];
    clock.subscribe((now) => seen.push(now));
    // The host fires the timer, but the clock still reads the old minute (a coarse timer).
    host.advance(5);
    expect(seen).toEqual([]);
    host.advance(2 * MINUTE_MS);
    expect(seen.length).toBeGreaterThanOrEqual(1);
    expect(new Set(seen.map((now) => Math.floor(now / MINUTE_MS))).size).toBe(seen.length);
  });

  it('keeps running for the others when one listener leaves', () => {
    const host = fakeHost(0);
    const clock = createMinuteClock(host);
    const kept: number[] = [];
    const leaving: number[] = [];
    clock.subscribe((now) => kept.push(now));
    const stop = clock.subscribe((now) => leaving.push(now));
    host.advance(MINUTE_MS + 100);
    stop();
    host.advance(MINUTE_MS);
    expect(kept).toHaveLength(2);
    expect(leaving).toHaveLength(1);
    expect(host.pending()).toBe(1);
  });
});
