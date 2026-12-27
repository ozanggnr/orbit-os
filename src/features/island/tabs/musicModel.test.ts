import { describe, expect, it } from 'vitest';
import type { MediaSession, MediaSnapshot_Serialize as MediaSnapshot } from '../../../ipc/generated';
import { announcement, artistText, needsPicker, pickSession, playPauseLabel, stateText, titleText } from './musicModel';

function session(id: string, overrides: Partial<MediaSession> = {}): MediaSession {
  return {
    id,
    source: 'Player',
    title: `Track ${id}`,
    artist: 'Artist',
    state: 'playing',
    canPlayPause: true,
    canNext: true,
    canPrevious: true,
    thumbnail: null,
    ...overrides,
  } as MediaSession;
}

const snap = (sessions: MediaSession[], current: string | null = null): MediaSnapshot => ({ sessions, current }) as MediaSnapshot;

describe('pickSession', () => {
  it('shows nothing without sessions', () => {
    expect(pickSession(null, null)).toBeNull();
    expect(pickSession(snap([]), null)).toBeNull();
  });

  it('follows the system current session until the user picks another', () => {
    const both = snap([session('a'), session('b')], 'b');
    expect(pickSession(both, null)?.id).toBe('b');
    expect(pickSession(both, 'a')?.id).toBe('a');
  });

  it('falls back when the picked session has ended', () => {
    expect(pickSession(snap([session('a')]), 'gone')?.id).toBe('a');
  });

  it('takes the first session when the system names none', () => {
    expect(pickSession(snap([session('x'), session('y')]), null)?.id).toBe('x');
  });
});

describe('picker and wording', () => {
  it('shows the picker only for several sessions', () => {
    expect(needsPicker(snap([session('a')]))).toBe(false);
    expect(needsPicker(snap([session('a'), session('b')]))).toBe(true);
    expect(needsPicker(null)).toBe(false);
  });

  it('words the play button after what it will do', () => {
    expect(playPauseLabel('playing')).toBe('Pause');
    expect(playPauseLabel('paused')).toBe('Play');
    expect(playPauseLabel('stopped')).toBe('Play');
  });

  it('never leaves the card blank', () => {
    const bare = session('a', { title: '  ', artist: '' });
    expect(titleText(bare)).toBe('Unknown track');
    expect(artistText(bare)).toBe('Player');
  });

  it('announces the state and the app, not the track', () => {
    const text = announcement(session('a', { title: 'Secret title' }));
    expect(text).toBe('Playing in Player');
    expect(text).not.toContain('Secret');
    expect(announcement(null)).toBe('');
    expect(stateText('other')).toBe('Not playing');
  });
});
