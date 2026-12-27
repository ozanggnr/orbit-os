// The minute clock when the wall clock jumps (M10c-1b): set forward, set back, DST and midnight.
// The timer runs on a monotonic delay, the time it reports comes from the wall clock, so a jump must
// never make a minute fire twice in a row or make the timer stop.
import { describe, expect, it } from 'vitest';
import { MINUTE_MS, createMinuteClock } from './minuteClock';
import type { ClockHost } from './minuteClock';

const HOUR_MS = 60 * MINUTE_MS;

interface JumpingHost extends ClockHost {
  /** Time passes: timers fire when their delay is over, and the wall clock moves with them. */
  advance(ms: number): void;
  /** Somebody sets the wall clock. No timer is due because of it. */
  setWallClock(ms: number): void;
  pending(): number;
}

function jumpingHost(start: number): JumpingHost {
  let wall = start;
  let monotonic = 0;
  let nextHandle = 1;
  const timers = new Map<number, { at: number; run: () => void }>();
  return {
    now: () => wall,
    setTimer(run, ms) {
      const handle = nextHandle;
      nextHandle += 1;
      timers.set(handle, { at: monotonic + ms, run });
      return handle;
    },
    clearTimer: (handle) => void timers.delete(handle),
    pending: () => timers.size,
    setWallClock: (ms) => {
      wall = ms;
    },
    advance(ms) {
      const end = monotonic + ms;
      for (;;) {
        const due = [...timers.entries()].filter(([, timer]) => timer.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
        if (due === undefined) break;
        timers.delete(due[0]);
        wall += due[1].at - monotonic;
        monotonic = due[1].at;
        due[1].run();
      }
      wall += end - monotonic;
      monotonic = end;
    },
  };
}

const minuteOf = (ms: number): number => Math.floor(ms / MINUTE_MS);

function listen(host: JumpingHost): number[] {
  const seen: number[] = [];
  createMinuteClock(host).subscribe((now) => seen.push(minuteOf(now)));
  return seen;
}

/** 2026-03-08T06:30:00Z: half an hour before New York springs forward. */
const SPRING_FORWARD = Date.UTC(2026, 2, 8, 6, 30);
/** 2026-11-01T05:30:00Z: half an hour before New York falls back. */
const FALL_BACK = Date.UTC(2026, 10, 1, 5, 30);

describe('the minute clock when the wall clock jumps', () => {
  it('announces the new minute once after the clock was set forward', () => {
    const host = jumpingHost(Date.UTC(2026, 5, 1, 10, 0, 30));
    const seen = listen(host);
    host.advance(10_000);
    host.setWallClock(Date.UTC(2026, 5, 1, 12, 0, 40)); // two hours forward
    host.advance(40_000);
    host.advance(2 * MINUTE_MS);
    expect(seen[0]).toBe(minuteOf(Date.UTC(2026, 5, 1, 12, 1, 0)));
    expect(new Set(seen).size).toBe(seen.length); // no minute twice
    expect(host.pending()).toBe(1); // still running
  });

  it('never announces the same minute twice after the clock was set back', () => {
    const host = jumpingHost(Date.UTC(2026, 5, 1, 10, 0, 30));
    const seen = listen(host);
    host.advance(10_000);
    host.setWallClock(Date.UTC(2026, 5, 1, 9, 0, 40)); // one hour back
    host.advance(10 * MINUTE_MS);
    expect(new Set(seen).size).toBe(seen.length);
    for (let i = 1; i < seen.length; i += 1) expect(seen[i]).toBe((seen[i - 1] ?? 0) + 1);
    expect(host.pending()).toBe(1);
  });

  it('keeps one announcement per minute through the hour that DST skips', () => {
    const host = jumpingHost(SPRING_FORWARD);
    const seen = listen(host);
    host.advance(2 * HOUR_MS); // 06:30Z to 08:30Z, the spring-forward is at 07:00Z
    // The clock counts epoch time, which DST does not touch: 119 boundaries fall inside the 120 minutes (the last one lands 50 ms after the end).
    expect(seen).toHaveLength(119);
    expect(new Set(seen).size).toBe(119);
  });

  it('keeps one announcement per minute through the hour that DST repeats', () => {
    const host = jumpingHost(FALL_BACK);
    const seen = listen(host);
    host.advance(2 * HOUR_MS); // the fall-back is at 06:00Z
    expect(seen).toHaveLength(119);
    expect(new Set(seen).size).toBe(119);
  });

  it('announces the minute of midnight like any other minute', () => {
    const host = jumpingHost(Date.UTC(2026, 5, 1, 23, 58, 30));
    const seen = listen(host);
    host.advance(3 * MINUTE_MS);
    expect(seen).toEqual([
      minuteOf(Date.UTC(2026, 5, 1, 23, 59, 0)),
      minuteOf(Date.UTC(2026, 5, 2, 0, 0, 0)),
      minuteOf(Date.UTC(2026, 5, 2, 0, 1, 0)),
    ]);
  });

  it('keeps its timer through a jump of a whole day in either direction', () => {
    const host = jumpingHost(Date.UTC(2026, 5, 1, 10, 0, 0));
    const seen = listen(host);
    host.setWallClock(Date.UTC(2026, 5, 2, 10, 0, 0));
    host.advance(MINUTE_MS + 100);
    host.setWallClock(Date.UTC(2026, 4, 31, 10, 0, 0));
    host.advance(MINUTE_MS + 100);
    expect(seen.length).toBeGreaterThanOrEqual(2);
    expect(host.pending()).toBe(1);
  });
});
