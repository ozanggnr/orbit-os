// The "now" marker of the clock orbit around DST changes and midnight (M10c-1b). The engine takes
// the time zone offset as a number, so a test can stand in New York without a time zone database.
import { describe, expect, it } from 'vitest';
import { MS_PER_HOUR, clockAngleForMs } from './clock';
import { TAU } from './math';

const EST = -300;
const EDT = -240;
/** A window that is the whole day, so that nothing is clamped. */
const WHOLE_DAY: [number, number] = [0, 24];

/** The angle of a local time of day on a whole-day window: 00:00 at the top, clockwise. */
const angleOfLocalHour = (hour: number): number => {
  const raw = -Math.PI / 2 + (hour / 24) * TAU;
  return ((raw % TAU) + TAU) % TAU;
};

const angleAt = (epochMs: number, offset: number, window: [number, number] = WHOLE_DAY): number =>
  clockAngleForMs(epochMs, offset, window[0], window[1]);

describe('the now marker around a DST change', () => {
  it('jumps forward one hour when the spring-forward happens, and not before', () => {
    const change = Date.UTC(2026, 2, 8, 7, 0); // 02:00 EST becomes 03:00 EDT
    expect(angleAt(change - 1, EST)).toBeCloseTo(angleOfLocalHour(2), 3);
    expect(angleAt(change, EDT)).toBeCloseTo(angleOfLocalHour(3), 6);
    expect(angleAt(change + MS_PER_HOUR, EDT)).toBeCloseTo(angleOfLocalHour(4), 6);
  });

  it('goes back one hour when the fall-back happens', () => {
    const change = Date.UTC(2026, 10, 1, 6, 0); // 02:00 EDT becomes 01:00 EST
    expect(angleAt(change - 1, EDT)).toBeCloseTo(angleOfLocalHour(2), 3);
    expect(angleAt(change, EST)).toBeCloseTo(angleOfLocalHour(1), 6);
    // The repeated hour: 01:30 EDT and 01:30 EST are different instants with the same angle.
    const first = angleAt(Date.UTC(2026, 10, 1, 5, 30), EDT);
    const second = angleAt(Date.UTC(2026, 10, 1, 6, 30), EST);
    expect(first).toBeCloseTo(second, 9);
  });

  it('stays inside [0, 2 pi) at every minute of a day that has a DST change', () => {
    const start = Date.UTC(2026, 2, 8, 0, 0);
    for (let minute = 0; minute < 24 * 60; minute += 1) {
      const instant = start + minute * 60_000;
      const offset = instant < Date.UTC(2026, 2, 8, 7, 0) ? EST : EDT;
      const angle = angleAt(instant, offset);
      expect(Number.isFinite(angle)).toBe(true);
      expect(angle).toBeGreaterThanOrEqual(0);
      expect(angle).toBeLessThan(TAU);
    }
  });
});

describe('the now marker at midnight', () => {
  it('is continuous across midnight on a whole-day window', () => {
    const midnight = Date.UTC(2026, 5, 2, 0, 0);
    const before = angleAt(midnight - 1, 0);
    const after = angleAt(midnight, 0);
    const gap = Math.abs(before - after);
    expect(Math.min(gap, TAU - gap)).toBeLessThan(1e-6);
  });

  it('sits at the start of the window from midnight until the window opens', () => {
    const midnight = Date.UTC(2026, 5, 2, 0, 0);
    const sixOClock = Date.UTC(2026, 5, 2, 6, 0);
    // The default window is 06:00 to 24:00; before 06:00 the marker waits at its edge.
    expect(clockAngleForMs(midnight, 0)).toBeCloseTo(clockAngleForMs(sixOClock, 0), 9);
    expect(clockAngleForMs(midnight - 1, 0)).toBeCloseTo(angleOfLocalHour(24), 3);
  });

  it('follows a local midnight that is not the UTC midnight', () => {
    const localMidnight = Date.UTC(2026, 5, 2, 4, 0); // 00:00 in New York in summer
    expect(angleAt(localMidnight, EDT)).toBeCloseTo(angleOfLocalHour(0), 9);
  });
});

describe('the now marker when the wall clock is set', () => {
  it('depends on the instant given and on nothing else', () => {
    // The engine never reads a clock: the same inputs give the same angle, whatever happened before.
    const instant = Date.UTC(2026, 5, 1, 10, 0);
    const first = angleAt(instant, 180);
    angleAt(instant + 5 * MS_PER_HOUR, 180);
    angleAt(instant - 7 * MS_PER_HOUR, 180);
    expect(angleAt(instant, 180)).toBe(first);
  });
});
