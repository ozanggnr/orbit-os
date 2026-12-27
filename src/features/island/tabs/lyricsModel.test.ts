import { describe, expect, it } from 'vitest';
import type { MediaSession } from '../../../ipc/generated';
import {
  anchorFromSession,
  clampOffset,
  nudgeOffset,
  offsetLabel,
  stateMessage,
  trackKey,
  viewFromResult,
  windowAround,
} from './lyricsModel';

function session(overrides: Partial<MediaSession> = {}): MediaSession {
  return {
    id: 's',
    source: 'Player',
    title: 'T',
    artist: 'A',
    album: 'B',
    state: 'playing',
    canPlayPause: true,
    canNext: true,
    canPrevious: true,
    thumbnail: null,
    durationMs: 200_000,
    positionMs: 10_000,
    ratePermille: 1000,
    ...overrides,
  } as MediaSession;
}

describe('viewFromResult', () => {
  it('maps each answer to a view and keeps the old view for superseded and disabled', () => {
    expect(viewFromResult({ kind: 'synced', lines: [{ timeMs: 0, text: 'a' }] })?.kind).toBe('synced');
    expect(viewFromResult({ kind: 'plain', text: 'a' })?.kind).toBe('plain');
    expect(viewFromResult({ kind: 'instrumental' })?.kind).toBe('instrumental');
    expect(viewFromResult({ kind: 'offline' })?.kind).toBe('offline');
    expect(viewFromResult({ kind: 'superseded' })).toBeNull();
    expect(viewFromResult({ kind: 'disabled' })).toBeNull();
  });

  it('treats empty lyrics as not found', () => {
    expect(viewFromResult({ kind: 'synced', lines: [] })?.kind).toBe('notFound');
    expect(viewFromResult({ kind: 'plain', text: '  ' })?.kind).toBe('notFound');
  });
});

describe('stateMessage', () => {
  it('uses calm plain copy', () => {
    expect(stateMessage({ kind: 'notFound' })).toBe('No lyrics found');
    expect(stateMessage({ kind: 'instrumental' })).toBe('Instrumental');
    expect(stateMessage({ kind: 'offline' })).toBe('Lyrics unavailable offline');
    expect(stateMessage({ kind: 'plain', text: 'x' })).toBe('');
  });
});

describe('windowAround', () => {
  const lines = [
    { timeMs: 0, text: 'a' },
    { timeMs: 1, text: '' },
    { timeMs: 2, text: 'c' },
  ];
  it('gives neighbours, and null for edges and empty lines', () => {
    expect(windowAround(lines, 0)).toEqual({ previous: null, current: 'a', next: null });
    expect(windowAround(lines, 2)).toEqual({ previous: null, current: 'c', next: null });
    expect(windowAround(lines, -1)).toEqual({ previous: null, current: null, next: 'a' });
  });
});

describe('offset', () => {
  it('moves in 250 ms steps and stays within 2 s either way', () => {
    expect(nudgeOffset(0, 1)).toBe(250);
    expect(nudgeOffset(0, -1)).toBe(-250);
    expect(nudgeOffset(2000, 1)).toBe(2000);
    expect(nudgeOffset(-2000, -1)).toBe(-2000);
    expect(clampOffset(9_999)).toBe(2000);
  });

  it('says what the offset does', () => {
    expect(offsetLabel(0)).toBe('In time');
    expect(offsetLabel(250)).toBe('Earlier by 0.25 s');
    expect(offsetLabel(-1500)).toBe('Later by 1.5 s');
  });
});

describe('anchorFromSession and trackKey', () => {
  it('builds an anchor from the report and none without a position', () => {
    expect(anchorFromSession(session(), 5)).toEqual({
      positionMs: 10_000,
      receivedAtMs: 5,
      playing: true,
      rate: 1,
      durationMs: 200_000,
    });
    expect(anchorFromSession(session({ state: 'paused', ratePermille: 1500 }), 5)).toMatchObject({ playing: false, rate: 1.5 });
    expect(anchorFromSession(session({ positionMs: null }), 5)).toBeNull();
  });

  it('keeps the same key while progress changes and changes it for a new track', () => {
    expect(trackKey(session({ positionMs: 1 }))).toBe(trackKey(session({ positionMs: 99_000 })));
    expect(trackKey(session())).not.toBe(trackKey(session({ title: 'Other' })));
  });
});
