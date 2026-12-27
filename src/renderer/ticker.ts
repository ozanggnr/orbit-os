// The one ticker (the project plan §1.1 rule 3). It follows the frame-rate tier of its source, waits with a timer
// between slow frames, and holds nothing scheduled when no frame is needed. The loop allocates
// nothing per frame: every callback is created once.

export interface FrameSource {
  needsFrame(): boolean;
  /** Milliseconds between frames. Infinity means draw as soon as possible, once. */
  frameIntervalMs(): number;
}

export interface Scheduler {
  now(): number;
  requestFrame(callback: (time: number) => void): number;
  cancelFrame(handle: number): void;
  setTimer(callback: () => void, ms: number): number;
  clearTimer(handle: number): void;
}

export interface Ticker {
  /** Something changed: start the loop if it sleeps, or re-read the interval if it waits. */
  wake(): void;
  stop(): void;
}

/** Below this wait a display frame is closer than a timer would be accurate. */
const TIMER_SLACK_MS = 4;

/** An interval this short is one display frame: waiting with a timer first would skip a frame (a 60 fps tier would run near 30 to 57). */
const DISPLAY_FRAME_MS = 17;

/** A display frame may come this much earlier than the interval and still be drawn (vsync jitter). */
const EARLY_FRAME_MS = 1;

export const browserScheduler: Scheduler = {
  now: () => performance.now(),
  requestFrame: (callback) => requestAnimationFrame(callback),
  cancelFrame: (handle) => cancelAnimationFrame(handle),
  setTimer: (callback, ms) => window.setTimeout(callback, ms),
  clearTimer: (handle) => window.clearTimeout(handle),
};

export function createTicker(
  source: FrameSource,
  onFrame: (now: number) => void,
  scheduler: Scheduler = browserScheduler,
): Ticker {
  let frameHandle: number | null = null;
  let timerHandle: number | null = null;
  let lastFrameMs = Number.NEGATIVE_INFINITY;
  let stopped = false;

  const runFrame = (): void => {
    frameHandle = null;
    if (stopped || !source.needsFrame()) return;
    const interval = source.frameIntervalMs();
    if (Number.isFinite(interval) && scheduler.now() < lastFrameMs + interval - EARLY_FRAME_MS) {
      // A display faster than the tier (for example 144 Hz): wait for a later frame.
      frameHandle = scheduler.requestFrame(runFrame);
      return;
    }
    lastFrameMs = scheduler.now();
    onFrame(lastFrameMs);
    schedule();
  };

  const afterTimer = (): void => {
    timerHandle = null;
    frameHandle = scheduler.requestFrame(runFrame);
  };

  function schedule(): void {
    if (stopped || frameHandle !== null || timerHandle !== null) return;
    if (!source.needsFrame()) return;
    const interval = source.frameIntervalMs();
    const wait = Number.isFinite(interval) ? lastFrameMs + interval - scheduler.now() : 0;
    // The timer fires one display frame early. A coarse timer (15.6 ms on Windows) then lands on the display frame
    // that is due, not on the one after it; an early frame is handed back by `runFrame` and tried again.
    const early = wait - DISPLAY_FRAME_MS;
    if (early > TIMER_SLACK_MS && interval > DISPLAY_FRAME_MS) timerHandle = scheduler.setTimer(afterTimer, early);
    else frameHandle = scheduler.requestFrame(runFrame);
  }

  return {
    wake(): void {
      if (stopped) return;
      if (timerHandle !== null) {
        scheduler.clearTimer(timerHandle);
        timerHandle = null;
      }
      schedule();
    },
    stop(): void {
      stopped = true;
      if (timerHandle !== null) scheduler.clearTimer(timerHandle);
      if (frameHandle !== null) scheduler.cancelFrame(frameHandle);
      timerHandle = null;
      frameHandle = null;
    },
  };
}
