// One timer for everything that shows the time at minute resolution (ADR-0030).
//
// Before, the hub, the status strip, the island clock, the agenda, the settings and the orbit each ran their own
// interval (15 s, 30 s and 60 s, all with different phases). Every tick wakes a webview, and a webview that the
// shell trimmed has to rebuild caches for it. Here there is a single timer that fires just after each full
// minute, only while somebody listens, and only tells the listeners when the minute really changed.

export const MINUTE_MS = 60_000;
/** The timer fires a little after the boundary, so that `Date.now()` is surely in the new minute. */
export const BOUNDARY_MARGIN_MS = 50;

export type MinuteListener = (nowMs: number) => void;

/** Milliseconds from `nowMs` to just after the next full minute. Always positive. */
export function msUntilNextMinute(nowMs: number): number {
  return MINUTE_MS - (nowMs % MINUTE_MS) + BOUNDARY_MARGIN_MS;
}

export interface MinuteClock {
  subscribe(listener: MinuteListener): () => void;
  /** Number of listeners; the timer runs only when this is above zero. */
  listenerCount(): number;
}

export interface ClockHost {
  now(): number;
  setTimer(callback: () => void, ms: number): number;
  clearTimer(handle: number): void;
}

const browserHost: ClockHost = {
  now: () => Date.now(),
  setTimer: (callback, ms) => window.setTimeout(callback, ms),
  clearTimer: (handle) => window.clearTimeout(handle),
};

export function createMinuteClock(host: ClockHost = browserHost): MinuteClock {
  const listeners = new Set<MinuteListener>();
  let handle: number | null = null;
  let lastMinute = Math.floor(host.now() / MINUTE_MS);

  const arm = (): void => {
    handle = host.setTimer(fire, msUntilNextMinute(host.now()));
  };

  function fire(): void {
    handle = null;
    const now = host.now();
    const minute = Math.floor(now / MINUTE_MS);
    // A timer that came early, or a clock that was set back, must not announce the same minute twice.
    if (minute !== lastMinute) {
      lastMinute = minute;
      for (const listener of [...listeners]) listener(now);
    }
    if (listeners.size > 0) arm();
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (handle === null) {
        lastMinute = Math.floor(host.now() / MINUTE_MS);
        arm();
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0 && handle !== null) {
          host.clearTimer(handle);
          handle = null;
        }
      };
    },
    listenerCount: () => listeners.size,
  };
}

/** The clock that the windows of the app share (each window is its own page, so each has one timer). */
export const minuteClock: MinuteClock = createMinuteClock();
