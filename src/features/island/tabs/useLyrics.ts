// Lyrics for the track on the Music tab (UI-8c, ADR-0040). Asks Rust once per track (only while the setting is on
// and the lyrics are not hidden), then keeps the highlighted line in step with playback using one timer that is
// armed for the next line change. React hears about a line only when it changes: nothing runs per frame.
import { useEffect, useState } from 'react';
import { createLyricsScheduler } from '../../../engine/lyricsSync';
import { ipc } from '../../../ipc/client';
import type { MediaSession } from '../../../ipc/generated';
import { anchorFromSession, trackKey, viewFromResult } from './lyricsModel';
import type { LyricsView } from './lyricsModel';
import type { SyncedLine } from '../../../engine/lyricsSync';

export interface LyricsState {
  readonly view: LyricsView;
  /** Index of the current line in a synced view, -1 before the first line. */
  readonly index: number;
}

interface UseLyricsInput {
  readonly session: MediaSession | null;
  readonly enabled: boolean;
  readonly hidden: boolean;
  /** Saved offset plus the keyboard nudge, already clamped. */
  readonly offsetMs: number;
}

const OFF: LyricsView = { kind: 'off' };
const LOADING: LyricsView = { kind: 'loading' };

const BROWSER_TIMERS = {
  now: (): number => performance.now(),
  setTimer: (callback: () => void, delayMs: number): unknown => window.setTimeout(callback, delayMs),
  clearTimer: (handle: unknown): void => window.clearTimeout(handle as number),
};

interface Answer {
  readonly key: string;
  readonly view: LyricsView;
}

/** The view for the current track. Track identity and lyric text live in this hook's state only. */
function useLyricsView(session: MediaSession | null, active: boolean): LyricsView {
  const [answer, setAnswer] = useState<Answer | null>(null);
  const key = session === null ? null : trackKey(session);
  const id = session?.id ?? null;

  useEffect(() => {
    if (!active || key === null || id === null) return undefined;
    let current = true;
    void ipc.lyrics.getForCurrent(id).then((res) => {
      if (!current) return;
      if (!res.ok) {
        setAnswer({ key, view: { kind: 'offline' } });
        return;
      }
      const next = viewFromResult(res.value);
      // Nothing newer was asked from here, so a superseded answer would leave the card loading for good.
      if (next !== null) setAnswer({ key, view: next });
      else setAnswer({ key, view: res.value.kind === 'disabled' ? OFF : { kind: 'offline' } });
    });
    return () => {
      current = false;
    };
  }, [active, key, id]);

  if (!active || key === null) return OFF;
  return answer !== null && answer.key === key ? answer.view : LOADING;
}

export function useLyrics({ session, enabled, hidden, offsetMs }: UseLyricsInput): LyricsState {
  const view = useLyricsView(session, enabled && !hidden);
  // The index is stored with the lines it belongs to, so a stale index never shows against another track.
  const [position, setPosition] = useState<{ readonly lines: readonly SyncedLine[] | null; readonly index: number }>({
    lines: null,
    index: -1,
  });

  useEffect(() => {
    if (view.kind !== 'synced') return undefined;
    const lines = view.lines;
    const scheduler = createLyricsScheduler(BROWSER_TIMERS, (index) => setPosition({ lines, index }));
    // The monotonic clock is read once per report from the player, here and not while rendering.
    const anchor = session === null ? null : anchorFromSession(session, performance.now());
    scheduler.update({ lines, anchor, offsetMs });
    return () => scheduler.stop();
  }, [view, session, offsetMs]);

  const index = view.kind === 'synced' && position.lines === view.lines ? position.index : -1;
  return { view, index };
}
