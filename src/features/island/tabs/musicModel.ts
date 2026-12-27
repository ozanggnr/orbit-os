// Pure rules of the Music tab (ADR-0035): which session is shown, what the buttons say and which are enabled.
// No React and no IPC. Track data passes through here in memory only; nothing is logged or stored.
import type { MediaSession, MediaSnapshot, PlaybackState } from '../../../ipc/generated';

/** The tab shows one session at a time. The user's pick wins while that session still exists. */
export function pickSession(snapshot: MediaSnapshot | null, pickedId: string | null): MediaSession | null {
  if (snapshot === null || snapshot.sessions.length === 0) return null;
  const picked = pickedId === null ? undefined : snapshot.sessions.find((session) => session.id === pickedId);
  if (picked !== undefined) return picked;
  const current = snapshot.current === null ? undefined : snapshot.sessions.find((session) => session.id === snapshot.current);
  return current ?? snapshot.sessions[0] ?? null;
}

/** The picker appears only when there is a real choice. */
export function needsPicker(snapshot: MediaSnapshot | null): boolean {
  return (snapshot?.sessions.length ?? 0) > 1;
}

export function playPauseLabel(state: PlaybackState): string {
  return state === 'playing' ? 'Pause' : 'Play';
}

export function stateText(state: PlaybackState): string {
  switch (state) {
    case 'playing':
      return 'Playing';
    case 'paused':
      return 'Paused';
    case 'stopped':
      return 'Stopped';
    case 'other':
      return 'Not playing';
  }
}

/** A session without a title still gets a line, so the card is never blank. */
export function titleText(session: MediaSession): string {
  return session.title.trim() === '' ? 'Unknown track' : session.title;
}

export function artistText(session: MediaSession): string {
  return session.artist.trim() === '' ? session.source : session.artist;
}

/** What a screen reader hears when the track changes. The track text itself stays in the card. */
export function announcement(session: MediaSession | null): string {
  return session === null ? '' : `${stateText(session.state)} in ${session.source}`;
}
