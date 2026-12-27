import { describe, expect, it } from 'vitest';
import { createTicker } from './ticker';
import type { FrameSource, Scheduler } from './ticker';

/** Manual scheduler: time moves only when the test advances it. */
class FakeScheduler implements Scheduler {
  time = 0;
  private nextHandle = 1;
  readonly frames = new Map<number, (t: number) => void>();
  readonly timers = new Map<number, { at: number; callback: () => void }>();

  now(): number {
    return this.time;
  }
  requestFrame(callback: (t: number) => void): number {
    const handle = this.nextHandle++;
    this.frames.set(handle, callback);
    return handle;
  }
  cancelFrame(handle: number): void {
    this.frames.delete(handle);
  }
  setTimer(callback: () => void, ms: number): number {
    const handle = this.nextHandle++;
    this.timers.set(handle, { at: this.time + ms, callback });
    return handle;
  }
  clearTimer(handle: number): void {
    this.timers.delete(handle);
  }

  /** Runs everything due, in time order, moving the clock in 1ms steps up to `ms`. */
  advance(ms: number): void {
    const end = this.time + ms;
    while (this.time < end) {
      this.time += 1;
      for (const [handle, timer] of [...this.timers]) {
        if (timer.at <= this.time) {
          this.timers.delete(handle);
          timer.callback();
        }
      }
      for (const [handle, callback] of [...this.frames]) {
        this.frames.delete(handle);
        callback(this.time);
      }
    }
  }
}

interface SourceState {
  need: boolean;
  interval: number;
}

function makeSource(state: SourceState): FrameSource {
  return { needsFrame: () => state.need, frameIntervalMs: () => state.interval };
}

function run(state: SourceState): { scheduler: FakeScheduler; frames: number[]; wake: () => void; stop: () => void } {
  const scheduler = new FakeScheduler();
  const frames: number[] = [];
  const ticker = createTicker(makeSource(state), (now) => frames.push(now), scheduler);
  return { scheduler, frames, wake: () => ticker.wake(), stop: () => ticker.stop() };
}

describe('ticker', () => {
  it('does nothing until woken', () => {
    const { scheduler, frames } = run({ need: true, interval: 50 });
    scheduler.advance(500);
    expect(frames).toEqual([]);
  });

  it('runs about 60 frames per second in the interacting tier', () => {
    const { scheduler, frames, wake } = run({ need: true, interval: 1000 / 60 });
    wake();
    scheduler.advance(1000);
    expect(frames.length).toBeGreaterThanOrEqual(55);
    expect(frames.length).toBeLessThanOrEqual(63);
  });

  it('is capped at about 20 frames per second in the resting tier', () => {
    const { scheduler, frames, wake } = run({ need: true, interval: 50 });
    wake();
    scheduler.advance(1000);
    expect(frames.length).toBeGreaterThanOrEqual(18);
    expect(frames.length).toBeLessThanOrEqual(21);
  });

  it('waits with a timer between resting frames instead of polling every display frame', () => {
    const { scheduler, wake } = run({ need: true, interval: 50 });
    wake();
    scheduler.advance(2);
    expect(scheduler.frames.size).toBe(0);
    expect(scheduler.timers.size).toBe(1);
  });

  it('stops by itself when the source needs no more frames, and holds nothing scheduled', () => {
    const state = { need: true, interval: 50 };
    const { scheduler, frames, wake } = run(state);
    wake();
    scheduler.advance(120);
    const count = frames.length;
    state.need = false;
    scheduler.advance(1000);
    expect(frames.length).toBe(count);
    expect(scheduler.frames.size).toBe(0);
    expect(scheduler.timers.size).toBe(0);
  });

  it('draws one frame at once for a one-shot redraw (infinite interval) and then stops', () => {
    const state = { need: true, interval: Number.POSITIVE_INFINITY };
    const scheduler = new FakeScheduler();
    const frames: number[] = [];
    const ticker = createTicker(
      makeSource(state),
      (now) => {
        frames.push(now);
        state.need = false; // the draw consumed the pending redraw
      },
      scheduler,
    );
    ticker.wake();
    scheduler.advance(10);
    expect(frames).toHaveLength(1);
    scheduler.advance(1000);
    expect(frames).toHaveLength(1);
    expect(scheduler.frames.size + scheduler.timers.size).toBe(0);
  });

  it('speeds up when woken with a shorter interval while waiting', () => {
    const state = { need: true, interval: 50 };
    const { scheduler, frames, wake } = run(state);
    wake();
    scheduler.advance(60);
    const before = frames.length;
    state.interval = 1000 / 60;
    wake();
    scheduler.advance(100);
    expect(frames.length - before).toBeGreaterThanOrEqual(5);
  });

  it('does not start a second loop when woken twice', () => {
    const { scheduler, frames, wake } = run({ need: true, interval: 50 });
    wake();
    wake();
    wake();
    scheduler.advance(1000);
    expect(frames.length).toBeLessThanOrEqual(21);
  });

  it('can be woken again after it stopped', () => {
    const state = { need: true, interval: 50 };
    const { scheduler, frames, wake } = run(state);
    wake();
    scheduler.advance(100);
    state.need = false;
    scheduler.advance(200);
    const stopped = frames.length;
    state.need = true;
    wake();
    scheduler.advance(200);
    expect(frames.length).toBeGreaterThan(stopped);
  });

  it('stop() cancels everything and ignores later wakes', () => {
    const { scheduler, frames, wake, stop } = run({ need: true, interval: 50 });
    wake();
    scheduler.advance(60);
    stop();
    const count = frames.length;
    wake();
    scheduler.advance(500);
    expect(frames.length).toBe(count);
    expect(scheduler.frames.size + scheduler.timers.size).toBe(0);
  });
});

/** What Windows does: timers fire on a 15.6 ms grid, display frames on a 60 Hz grid. */
class CoarseScheduler extends FakeScheduler {
  private timerGrid = 16;
  private frameGrid = 1000 / 60;
  override advance(ms: number): void {
    const end = this.time + ms;
    while (this.time < end) {
      this.time += 1;
      for (const [handle, timer] of [...this.timers]) {
        if (timer.at <= this.time && this.time % this.timerGrid === 0) {
          this.timers.delete(handle);
          timer.callback();
        }
      }
      if (Math.floor(this.time / this.frameGrid) !== Math.floor((this.time - 1) / this.frameGrid)) {
        for (const [handle, callback] of [...this.frames]) {
          this.frames.delete(handle);
          callback(this.time);
        }
      }
    }
  }
}

describe('ticker on a coarse timer and a 60 Hz display (M10c-1b)', () => {
  it('holds the resting tier near its 20 fps instead of 16', () => {
    const scheduler = new CoarseScheduler();
    const frames: number[] = [];
    const ticker = createTicker(makeSource({ need: true, interval: 50 }), (now) => frames.push(now), scheduler);
    ticker.wake();
    scheduler.advance(10_000);
    const gaps = frames.slice(1).map((time, index) => time - (frames[index] ?? time));
    expect(frames.length / 10).toBeGreaterThanOrEqual(18);
    expect(frames.length / 10).toBeLessThanOrEqual(21);
    expect(Math.max(...gaps)).toBeLessThanOrEqual(67);
  });
});
