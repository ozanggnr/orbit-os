// Keeps the highlighted lyric line in step with playback (UI-8c, ADR-0040). Pure TypeScript: no DOM, no IPC,
// no wall clock. The player reports a position now and then; between reports the position is worked out from a
// monotonic clock (`performance.now()` in the app), the playback rate and whether the player is playing. One timer
// is armed for the next line change, so nothing runs per frame and React is told only when the line changes.

export interface SyncedLine {
  readonly timeMs: number;
  readonly text: string;
}

/** What the player last told us, stamped with the monotonic time it arrived. */
export interface PlaybackAnchor {
  readonly positionMs: number;
  /** Monotonic time of receipt (`performance.now()`), never a wall clock. */
  readonly receivedAtMs: number;
  readonly playing: boolean;
  /** Playback speed: 1 is normal. */
  readonly rate: number;
  /** Track length when known; the position never runs past it. */
  readonly durationMs: number | null;
}

/** Playback rates outside this range are treated as normal. */
const MIN_RATE = 0.25;
const MAX_RATE = 4;
/** Longest delay handed to a timer; browsers overflow beyond 2^31 - 1. */
const MAX_TIMER_MS = 2_000_000_000;

function safeRate(rate: number): number {
  return Number.isFinite(rate) && rate >= MIN_RATE && rate <= MAX_RATE ? rate : 1;
}

/** Where playback is at monotonic time `nowMs`. A paused player stays where it was. */
export function positionAt(anchor: PlaybackAnchor, nowMs: number): number {
  const elapsed = anchor.playing ? Math.max(0, nowMs - anchor.receivedAtMs) * safeRate(anchor.rate) : 0;
  const position = Math.max(0, anchor.positionMs + elapsed);
  return anchor.durationMs === null ? position : Math.min(position, anchor.durationMs);
}

/**
 * The index of the line that is current at `positionMs`, or -1 before the first line. Lines must be sorted by
 * time. With equal timestamps the last of them is current. Binary search: O(log n).
 */
export function currentLineIndex(lines: readonly SyncedLine[], positionMs: number): number {
  let low = 0;
  let high = lines.length - 1;
  let found = -1;
  while (low <= high) {
    const middle = (low + high) >> 1;
    const line = lines[middle];
    if (line !== undefined && line.timeMs <= positionMs) {
      found = middle;
      low = middle + 1;
    } else {
      high = middle - 1;
    }
  }
  return found;
}

export interface SyncInput {
  readonly lines: readonly SyncedLine[];
  /** `null` while the player reports no position: no line is highlighted. */
  readonly anchor: PlaybackAnchor | null;
  /** Positive shows lyrics earlier, negative later. */
  readonly offsetMs: number;
}

/** The timer functions the scheduler needs. The app passes the browser's; tests pass a fake clock. */
export interface TimerHost {
  readonly now: () => number;
  readonly setTimer: (callback: () => void, delayMs: number) => unknown;
  readonly clearTimer: (handle: unknown) => void;
}

export interface LyricsScheduler {
  /** Call on any change: new lines, a new report from the player, a new offset. Re-syncs at once. */
  readonly update: (input: SyncInput) => void;
  readonly stop: () => void;
}

/** The line index to show for this input at monotonic time `nowMs`. */
export function lineAt(input: SyncInput, nowMs: number): number {
  if (input.anchor === null || input.lines.length === 0) return -1;
  return currentLineIndex(input.lines, positionAt(input.anchor, nowMs) + input.offsetMs);
}

/** Milliseconds of real time until the next line starts, or null when nothing will change by itself. */
export function delayToNextLine(input: SyncInput, nowMs: number): number | null {
  const { anchor, lines } = input;
  if (anchor === null || !anchor.playing) return null;
  const index = lineAt(input, nowMs);
  const next = lines[index + 1];
  if (next === undefined) return null;
  const position = positionAt(anchor, nowMs) + input.offsetMs;
  if (anchor.durationMs !== null && next.timeMs - input.offsetMs > anchor.durationMs) return null;
  const remaining = (next.timeMs - position) / safeRate(anchor.rate);
  return Math.min(MAX_TIMER_MS, Math.max(0, Math.ceil(remaining)));
}

/** Calls `onChange` with the new index whenever the highlighted line changes, and once after a new `lines` array. */
export function createLyricsScheduler(host: TimerHost, onChange: (index: number) => void): LyricsScheduler {
  let handle: unknown = null;
  let latest: SyncInput | null = null;
  let lastLines: readonly SyncedLine[] | null = null;
  let lastIndex = Number.NaN;

  const clear = (): void => {
    if (handle !== null) host.clearTimer(handle);
    handle = null;
  };

  const run = (): void => {
    clear();
    if (latest === null) return;
    const now = host.now();
    const index = lineAt(latest, now);
    if (index !== lastIndex || latest.lines !== lastLines) {
      lastIndex = index;
      lastLines = latest.lines;
      onChange(index);
    }
    const delay = delayToNextLine(latest, now);
    if (delay !== null) handle = host.setTimer(run, delay);
  };

  return {
    update: (input) => {
      latest = input;
      run();
    },
    stop: () => {
      clear();
      latest = null;
      lastLines = null;
      lastIndex = Number.NaN;
    },
  };
}
