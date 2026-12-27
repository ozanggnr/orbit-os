// Pure rules of the lyrics view on the Music tab (UI-8c, ADR-0040): which state to show, what each state says,
// how the three visible lines are picked and how the keyboard nudge is bounded. No React, no IPC. Lyrics text
// passes through here in memory only; nothing is logged, stored, copied or exported.
import type { LyricsResult, MediaSession } from '../../../ipc/generated';
import type { PlaybackAnchor, SyncedLine } from '../../../engine/lyricsSync';

/** What the lyrics area draws. `loading` reserves the height of three lines so the card does not jump. */
export type LyricsView =
  | { readonly kind: 'off' }
  | { readonly kind: 'loading' }
  | { readonly kind: 'synced'; readonly lines: readonly SyncedLine[] }
  | { readonly kind: 'plain'; readonly text: string }
  | { readonly kind: 'instrumental' }
  | { readonly kind: 'notFound' }
  | { readonly kind: 'offline' };

export const LYRICS_OFFSET_STEP_MS = 250;
export const LYRICS_OFFSET_LIMIT_MS = 2000;

export const LYRICS_ATTRIBUTION = 'Lyrics from LRCLIB';
export const PLAIN_NOTE = "Lyrics aren't time-synced";

/** Turns an answer from Rust into a view. `superseded` and `disabled` are not views: the caller keeps what it had. */
export function viewFromResult(result: LyricsResult): LyricsView | null {
  switch (result.kind) {
    case 'synced':
      return result.lines.length === 0 ? { kind: 'notFound' } : { kind: 'synced', lines: result.lines };
    case 'plain':
      return result.text.trim() === '' ? { kind: 'notFound' } : { kind: 'plain', text: result.text };
    case 'instrumental':
      return { kind: 'instrumental' };
    case 'notFound':
      return { kind: 'notFound' };
    case 'offline':
      return { kind: 'offline' };
    case 'disabled':
    case 'superseded':
      return null;
  }
}

/** Calm, plain messages for the states without lines. Empty string means the state draws lines instead. */
export function stateMessage(view: LyricsView): string {
  switch (view.kind) {
    case 'notFound':
      return 'No lyrics found';
    case 'instrumental':
      return 'Instrumental';
    case 'offline':
      return 'Lyrics unavailable offline';
    case 'loading':
      return 'Looking for lyrics';
    case 'off':
    case 'synced':
    case 'plain':
      return '';
  }
}

/**
 * A key that changes when the track changes and not when the player merely reports progress. The identity of the
 * track stays in memory in this component; it is never logged.
 */
export function trackKey(session: MediaSession): string {
  return `${session.id}\u0000${session.title}\u0000${session.artist}\u0000${session.album}`;
}

/** The line before, the current line and the line after. Missing neighbours (and empty lines) are null. */
export interface LyricsWindow {
  readonly previous: string | null;
  readonly current: string | null;
  readonly next: string | null;
}

export function windowAround(lines: readonly SyncedLine[], index: number): LyricsWindow {
  const text = (at: number): string | null => {
    const line = lines[at];
    return line === undefined || line.text === '' ? null : line.text;
  };
  return { previous: text(index - 1), current: index < 0 ? null : text(index), next: text(index + 1) };
}

/** Always inside the allowed range. */
export function clampOffset(offsetMs: number): number {
  return Math.max(-LYRICS_OFFSET_LIMIT_MS, Math.min(LYRICS_OFFSET_LIMIT_MS, offsetMs));
}

export function nudgeOffset(offsetMs: number, direction: 1 | -1): number {
  return clampOffset(offsetMs + direction * LYRICS_OFFSET_STEP_MS);
}

export function offsetLabel(offsetMs: number): string {
  if (offsetMs === 0) return 'In time';
  return `${offsetMs > 0 ? 'Earlier' : 'Later'} by ${Math.abs(offsetMs) / 1000} s`;
}

/** The anchor from a media session's last report. `receivedAtMs` is the monotonic time it arrived. */
export function anchorFromSession(session: MediaSession, receivedAtMs: number): PlaybackAnchor | null {
  if (session.positionMs === null || session.positionMs === undefined) return null;
  return {
    positionMs: session.positionMs,
    receivedAtMs,
    playing: session.state === 'playing',
    rate: (session.ratePermille ?? 1000) / 1000,
    durationMs: session.durationMs ?? null,
  };
}

/** What a screen reader hears about the lyrics state. The lines themselves are not announced. */
export function regionLabel(view: LyricsView, hasCurrent: boolean): string {
  switch (view.kind) {
    case 'synced':
      return hasCurrent ? 'Lyrics, following the song' : 'Lyrics, waiting for the first line';
    case 'plain':
      return 'Lyrics, not time-synced';
    default:
      return `Lyrics: ${stateMessage(view) || 'off'}`;
  }
}
