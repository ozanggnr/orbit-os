// Opt-in frame statistics for the real binary (M10b-2). Pure: it only collects numbers and reports them once a
// second through a function that is passed in. It is created only when the Rust side answered that ORBIT_DIAG is on,
// so with diagnostics off there is no timer, no array and no per-frame work beyond one null check.

import type { FrameTier } from '../engine/tiers';

export interface FrameDiagReport {
  readonly tier: FrameTier;
  readonly frames: number;
  readonly frameP95Ms: number;
  readonly frameMaxMs: number;
  readonly renderP95Ms: number;
  readonly stepMaxMs: number;
  /** Longest pointer-to-frame time of a wake in this second (see `markPointer`), or null. */
  readonly wakeMs: number | null;
  /** When the first frame of the orbit was drawn (Unix epoch ms). In the first report only, else null. */
  readonly firstFrameEpochMs: number | null;
}

/** A pointer that comes after this long without one counts as a pointer that wakes a resting window. */
export const WAKE_QUIET_MS = 2000;
/** A frame that comes later than this after the pointer is not the answer to it. */
const WAKE_LOOKAHEAD_MS = 5000;

export interface FrameDiag {
  /** A pointer event, with its `timeStamp` (the clock of `performance.now()`). The first one after a rest starts a wake. */
  markPointer(timeStampMs: number): void;
  /** The orbit drew its first frame at this Unix epoch time. */
  markFirstFrame(epochMs: number): void;
  /** One drawn frame: when it started, how long the engine step took and how long drawing took (ms). */
  record(startMs: number, stepMs: number, drawMs: number): void;
  /** The numbers since the last call, and a fresh start. */
  flush(tier: FrameTier): FrameDiagReport;
}

/** Nearest-rank 95th percentile. Zero for an empty list. */
export function percentile95(values: readonly number[]): number {
  if (values.length === 0) return 0;
  const sorted = [...values].sort((a, b) => a - b);
  const rank = Math.ceil(0.95 * sorted.length) - 1;
  return sorted[Math.min(sorted.length - 1, Math.max(0, rank))] ?? 0;
}

export function createFrameDiag(): FrameDiag {
  let starts: number[] = [];
  let draws: number[] = [];
  let stepMax = 0;
  let lastPointerMs = Number.NEGATIVE_INFINITY;
  let wakeStartMs: number | null = null;
  let wakeMax: number | null = null;
  let firstFrameEpochMs: number | null = null;
  return {
    markPointer(timeStampMs): void {
      if (timeStampMs - lastPointerMs >= WAKE_QUIET_MS) wakeStartMs = timeStampMs;
      lastPointerMs = timeStampMs;
    },
    markFirstFrame(epochMs): void {
      firstFrameEpochMs ??= epochMs;
    },
    record(startMs, stepMs, drawMs): void {
      starts.push(startMs);
      draws.push(drawMs);
      if (stepMs > stepMax) stepMax = stepMs;
      if (wakeStartMs !== null) {
        const wakeMs = startMs + stepMs + drawMs - wakeStartMs;
        if (wakeMs >= 0 && wakeMs <= WAKE_LOOKAHEAD_MS) wakeMax = Math.max(wakeMax ?? 0, wakeMs);
        wakeStartMs = null;
      }
    },
    flush(tier): FrameDiagReport {
      const gaps = starts.slice(1).map((start, index) => start - (starts[index] ?? start));
      const report: FrameDiagReport = {
        tier,
        frames: starts.length,
        frameP95Ms: percentile95(gaps),
        frameMaxMs: gaps.reduce((most, gap) => Math.max(most, gap), 0),
        renderP95Ms: percentile95(draws),
        stepMaxMs: stepMax,
        wakeMs: wakeMax,
        firstFrameEpochMs,
      };
      starts = [];
      draws = [];
      stepMax = 0;
      wakeMax = null;
      firstFrameEpochMs = null;
      return report;
    },
  };
}

export const FLUSH_INTERVAL_MS = 1000;

export interface FrameDiagLink {
  readonly diag: FrameDiag;
  readonly stop: () => void;
}

/**
 * Starts reporting when the Rust side says diagnostics are on. `ask` sends a report, or null to only ask, and
 * resolves to whether diagnostics are on. Resolves to null (nothing started) when they are off or unreachable.
 */
export async function startFrameDiag(
  tier: () => FrameTier,
  ask: (report: FrameDiagReport | null) => Promise<boolean>,
  setTimer: (callback: () => void, ms: number) => number = (callback, ms) => window.setInterval(callback, ms),
  clearTimer: (handle: number) => void = (handle) => window.clearInterval(handle),
): Promise<FrameDiagLink | null> {
  const enabled = await ask(null).catch(() => false);
  if (!enabled) return null;
  const diag = createFrameDiag();
  const handle = setTimer(() => {
    void ask(diag.flush(tier())).catch(() => false);
  }, FLUSH_INTERVAL_MS);
  return { diag, stop: () => clearTimer(handle) };
}
