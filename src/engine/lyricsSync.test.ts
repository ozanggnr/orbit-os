import { describe, expect, it } from 'vitest';
import {
  createLyricsScheduler,
  currentLineIndex,
  delayToNextLine,
  positionAt,
  type PlaybackAnchor,
  type SyncedLine,
  type TimerHost,
} from './lyricsSync';

const LINES: readonly SyncedLine[] = [
  { timeMs: 1_000, text: 'one' },
  { timeMs: 5_000, text: 'two' },
  { timeMs: 5_000, text: 'two again' },
  { timeMs: 9_000, text: '' },
  { timeMs: 12_000, text: 'last' },
];

/** A clock the test moves by hand. Timers fire in order when time is advanced; there is no real waiting. */
class FakeClock implements TimerHost {
  time = 0;
  private nextId = 1;
  private readonly timers = new Map<number, { at: number; run: () => void }>();

  now = (): number => this.time;
  setTimer = (callback: () => void, delayMs: number): unknown => {
    const id = this.nextId++;
    this.timers.set(id, { at: this.time + delayMs, run: callback });
    return id;
  };
  clearTimer = (handle: unknown): void => {
    this.timers.delete(handle as number);
  };
  get pending(): number {
    return this.timers.size;
  }
  advance(ms: number): void {
    const target = this.time + ms;
    for (;;) {
      const due = [...this.timers.entries()]
        .filter(([, timer]) => timer.at <= target)
        .sort((a, b) => a[1].at - b[1].at)[0];
      if (due === undefined) break;
      this.timers.delete(due[0]);
      this.time = Math.max(this.time, due[1].at);
      due[1].run();
    }
    this.time = target;
  }
}

function anchor(clock: FakeClock, overrides: Partial<PlaybackAnchor> = {}): PlaybackAnchor {
  return { positionMs: 0, receivedAtMs: clock.time, playing: true, rate: 1, durationMs: 20_000, ...overrides };
}

describe('currentLineIndex', () => {
  it('is -1 before the first line and finds each line after it', () => {
    expect(currentLineIndex(LINES, 0)).toBe(-1);
    expect(currentLineIndex(LINES, 999)).toBe(-1);
    expect(currentLineIndex(LINES, 1_000)).toBe(0);
    expect(currentLineIndex(LINES, 4_999)).toBe(0);
    expect(currentLineIndex(LINES, 9_500)).toBe(3);
    expect(currentLineIndex(LINES, 99_000)).toBe(4);
  });

  it('picks the last of several lines with the same timestamp', () => {
    expect(currentLineIndex(LINES, 5_000)).toBe(2);
  });

  it('copes with no lines and with a single line', () => {
    expect(currentLineIndex([], 5_000)).toBe(-1);
    expect(currentLineIndex([{ timeMs: 10, text: 'a' }], 10)).toBe(0);
  });

  it('stays correct on a long list', () => {
    const many = Array.from({ length: 2_000 }, (_, i) => ({ timeMs: i * 100, text: String(i) }));
    expect(currentLineIndex(many, 150_050)).toBe(1_500);
    expect(currentLineIndex(many, 1_000_000)).toBe(1_999);
  });
});

describe('positionAt', () => {
  it('moves forward with the monotonic clock while playing', () => {
    const clock = new FakeClock();
    expect(positionAt(anchor(clock, { positionMs: 2_000 }), 3_000)).toBe(5_000);
  });

  it('freezes while paused and scales with the rate', () => {
    const clock = new FakeClock();
    expect(positionAt(anchor(clock, { positionMs: 2_000, playing: false }), 9_000)).toBe(2_000);
    expect(positionAt(anchor(clock, { positionMs: 0, rate: 2 }), 1_000)).toBe(2_000);
    expect(positionAt(anchor(clock, { positionMs: 0, rate: 0 }), 1_000)).toBe(1_000);
  });

  it('never runs past the end of the track nor before zero', () => {
    const clock = new FakeClock();
    expect(positionAt(anchor(clock, { positionMs: 19_000, durationMs: 20_000 }), 60_000)).toBe(20_000);
    expect(positionAt(anchor(clock, { positionMs: 5_000, receivedAtMs: 10_000 }), 4_000)).toBe(5_000);
  });
});

describe('the scheduler', () => {
  function setup(offsetMs = 0): {
    clock: FakeClock;
    seen: number[];
    scheduler: ReturnType<typeof createLyricsScheduler>;
  } {
    const clock = new FakeClock();
    const seen: number[] = [];
    const scheduler = createLyricsScheduler(clock, (index) => seen.push(index));
    scheduler.update({ lines: LINES, anchor: anchor(clock), offsetMs });
    return { clock, seen, scheduler };
  }

  it('reports the first state at once and then one change per line, with a single timer', () => {
    const { clock, seen } = setup();
    expect(seen).toEqual([-1]);
    expect(clock.pending).toBe(1);
    clock.advance(1_000);
    clock.advance(4_000);
    clock.advance(4_000);
    clock.advance(3_000);
    expect(seen).toEqual([-1, 0, 2, 3, 4]);
    expect(clock.pending, 'nothing left to wait for after the last line').toBe(0);
  });

  it('skips lines that share a timestamp in one step', () => {
    const { clock, seen } = setup();
    clock.advance(5_000);
    expect(seen.filter((i) => i === 1)).toEqual([]);
  });

  it('pauses: no timer, and the line stays; resume continues from the frozen position', () => {
    const { clock, seen, scheduler } = setup();
    clock.advance(2_000);
    scheduler.update({ lines: LINES, anchor: anchor(clock, { positionMs: 2_000, playing: false }), offsetMs: 0 });
    expect(clock.pending).toBe(0);
    clock.advance(60_000);
    expect(seen).toEqual([-1, 0]);
    scheduler.update({ lines: LINES, anchor: anchor(clock, { positionMs: 2_000 }), offsetMs: 0 });
    expect(clock.pending).toBe(1);
    clock.advance(3_000);
    expect(seen).toEqual([-1, 0, 2]);
  });

  it('re-syncs at once after a seek, forward and back', () => {
    const { clock, seen, scheduler } = setup();
    scheduler.update({ lines: LINES, anchor: anchor(clock, { positionMs: 10_000 }), offsetMs: 0 });
    expect(seen[seen.length - 1]).toBe(3);
    scheduler.update({ lines: LINES, anchor: anchor(clock, { positionMs: 500 }), offsetMs: 0 });
    expect(seen[seen.length - 1]).toBe(-1);
    expect(clock.pending).toBe(1);
    clock.advance(500);
    expect(seen[seen.length - 1]).toBe(0);
  });

  it('follows a rate change: twice as fast reaches the next line in half the time', () => {
    const { clock, seen, scheduler } = setup();
    scheduler.update({ lines: LINES, anchor: anchor(clock, { positionMs: 1_000, rate: 2 }), offsetMs: 0 });
    clock.advance(1_999);
    expect(seen[seen.length - 1]).toBe(0);
    clock.advance(1);
    expect(seen[seen.length - 1]).toBe(2);
  });

  it('resets on a new track: new lines are announced even if the index is the same', () => {
    const { clock, seen, scheduler } = setup();
    scheduler.update({ lines: [{ timeMs: 0, text: 'x' }], anchor: anchor(clock), offsetMs: 0 });
    expect(seen).toEqual([-1, 0]);
    scheduler.update({ lines: [{ timeMs: 0, text: 'y' }], anchor: anchor(clock), offsetMs: 0 });
    expect(seen).toEqual([-1, 0, 0]);
  });

  it('shows nothing and arms nothing without a position', () => {
    const { clock, seen, scheduler } = setup();
    scheduler.update({ lines: LINES, anchor: null, offsetMs: 0 });
    expect(seen[seen.length - 1]).toBe(-1);
    expect(clock.pending).toBe(0);
  });

  it('applies the user offset: positive shows lyrics earlier, negative later', () => {
    const early = setup(250);
    early.clock.advance(750);
    expect(early.seen[early.seen.length - 1]).toBe(0);
    const late = setup(-500);
    late.clock.advance(1_000);
    expect(late.seen[late.seen.length - 1]).toBe(-1);
    late.clock.advance(500);
    expect(late.seen[late.seen.length - 1]).toBe(0);
  });

  it('does not drift: a late timer still lands on the right line', () => {
    const { clock, seen } = setup();
    clock.advance(30_000);
    expect(seen[seen.length - 1]).toBe(4);
  });

  it('waits one long timer through a silence gap instead of polling', () => {
    const clock = new FakeClock();
    const seen: number[] = [];
    const scheduler = createLyricsScheduler(clock, (index) => seen.push(index));
    const gap: readonly SyncedLine[] = [
      { timeMs: 0, text: 'a' },
      { timeMs: 600_000, text: 'b' },
    ];
    scheduler.update({ lines: gap, anchor: anchor(clock, { durationMs: 700_000 }), offsetMs: 0 });
    expect(clock.pending).toBe(1);
    clock.advance(599_999);
    expect(seen).toEqual([0]);
    clock.advance(1);
    expect(seen).toEqual([0, 1]);
  });

  it('stop clears the timer and later updates start fresh', () => {
    const { clock, seen, scheduler } = setup();
    scheduler.stop();
    expect(clock.pending).toBe(0);
    clock.advance(20_000);
    expect(seen).toEqual([-1]);
    scheduler.update({ lines: LINES, anchor: anchor(clock, { positionMs: 1_000 }), offsetMs: 0 });
    expect(seen).toEqual([-1, 0]);
  });
});

describe('delayToNextLine', () => {
  it('is null when paused, at the last line, or when the next line is past the end of the track', () => {
    const clock = new FakeClock();
    const base = { lines: LINES, offsetMs: 0 };
    expect(delayToNextLine({ ...base, anchor: anchor(clock, { playing: false }) }, 0)).toBeNull();
    expect(delayToNextLine({ ...base, anchor: anchor(clock, { positionMs: 15_000 }) }, 0)).toBeNull();
    expect(
      delayToNextLine({ ...base, anchor: anchor(clock, { positionMs: 9_500, durationMs: 11_000 }) }, 0),
    ).toBeNull();
  });
});
