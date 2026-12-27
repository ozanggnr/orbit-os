// @vitest-environment jsdom
import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../../../ipc/client', () => ({
  ipc: {
    media: { subscribe: vi.fn(), unsubscribe: vi.fn(), command: vi.fn() },
    events: { onMediaChanged: vi.fn(), onSettingsChanged: vi.fn() },
    settings: { get: vi.fn() },
    lyrics: { getForCurrent: vi.fn(), openSettings: vi.fn(), openSource: vi.fn() },
  },
}));

import { ipc } from '../../../ipc/client';
import type { MediaSession, MediaSnapshot_Serialize as MediaSnapshot } from '../../../ipc/generated';
import MusicTab from './MusicTab';

const ok = <T,>(value: T): { ok: true; value: T } => ({ ok: true, value });
type Handler = (result: { ok: true; value: MediaSnapshot }) => void;

function session(id: string, overrides: Partial<MediaSession> = {}): MediaSession {
  return {
    id,
    source: id === 'a' ? 'Spotify' : 'Chrome',
    title: `Song ${id}`,
    artist: `Artist ${id}`,
    state: 'playing',
    canPlayPause: true,
    canNext: true,
    canPrevious: true,
    thumbnail: null,
    ...overrides,
  } as MediaSession;
}

let push: Handler = () => undefined;
const unlisten = vi.fn();

function emit(sessions: MediaSession[], current: string | null = null): void {
  act(() => push(ok({ sessions, current } as MediaSnapshot)));
}

beforeEach(() => {
  vi.resetAllMocks();
  push = () => undefined;
  vi.mocked(ipc.events.onMediaChanged).mockImplementation((handler) => {
    push = handler as Handler;
    return Promise.resolve(unlisten);
  });
  vi.mocked(ipc.media.subscribe).mockResolvedValue(ok({ available: true }));
  vi.mocked(ipc.media.unsubscribe).mockResolvedValue(ok(null));
  vi.mocked(ipc.media.command).mockResolvedValue(ok(null));
  setLyricsPrefs(false, 0);
  vi.mocked(ipc.events.onSettingsChanged).mockResolvedValue(unlisten);
  vi.mocked(ipc.lyrics.getForCurrent).mockResolvedValue(ok({ kind: 'notFound' }));
  vi.mocked(ipc.lyrics.openSettings).mockResolvedValue(ok(null));
  vi.mocked(ipc.lyrics.openSource).mockResolvedValue(ok(null));
});

function setLyricsPrefs(lyricsEnabled: boolean, lyricsOffsetMs: number): void {
  vi.mocked(ipc.settings.get).mockResolvedValue(ok({ values: { lyricsEnabled, lyricsOffsetMs } }) as never);
}

describe('MusicTab', () => {
  it('shows the empty state when no player is running', async () => {
    render(<MusicTab />);
    await waitFor(() => expect(ipc.media.subscribe).toHaveBeenCalled());
    emit([]);
    expect(await screen.findByText(/Nothing is playing/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Play' })).toBeNull();
  });

  it('shows the track and sends play/pause, next and previous for that session', async () => {
    render(<MusicTab />);
    await waitFor(() => expect(ipc.media.subscribe).toHaveBeenCalled());
    emit([session('a')], 'a');
    expect(await screen.findByText('Song a')).toBeTruthy();
    await userEvent.click(screen.getByRole('button', { name: 'Pause' }));
    await userEvent.click(screen.getByRole('button', { name: 'Next' }));
    await userEvent.click(screen.getByRole('button', { name: 'Previous' }));
    expect(ipc.media.command).toHaveBeenNthCalledWith(1, 'a', 'playPause');
    expect(ipc.media.command).toHaveBeenNthCalledWith(2, 'a', 'next');
    expect(ipc.media.command).toHaveBeenNthCalledWith(3, 'a', 'previous');
  });

  it('disables the buttons the player does not offer', async () => {
    render(<MusicTab />);
    await waitFor(() => expect(ipc.media.subscribe).toHaveBeenCalled());
    emit([session('a', { canNext: false, canPrevious: false, state: 'paused' })], 'a');
    expect((await screen.findByRole('button', { name: 'Next' })).hasAttribute('disabled')).toBe(true);
    expect(screen.getByRole('button', { name: 'Previous' }).hasAttribute('disabled')).toBe(true);
    expect(screen.getByRole('button', { name: 'Play' }).hasAttribute('disabled')).toBe(false);
  });

  it('offers a session picker only when several sessions exist and lets the user switch', async () => {
    render(<MusicTab />);
    await waitFor(() => expect(ipc.media.subscribe).toHaveBeenCalled());
    emit([session('a')], 'a');
    await screen.findByText('Song a');
    expect(screen.queryByRole('group', { name: 'Media session' })).toBeNull();
    emit([session('a'), session('b')], 'a');
    const chrome = await screen.findByRole('button', { name: 'Chrome' });
    await userEvent.click(chrome);
    expect(await screen.findByText('Song b')).toBeTruthy();
    await userEvent.click(screen.getByRole('button', { name: 'Pause' }));
    expect(ipc.media.command).toHaveBeenCalledWith('b', 'playPause');
  });

  it('moves on when the shown session ends', async () => {
    render(<MusicTab />);
    await waitFor(() => expect(ipc.media.subscribe).toHaveBeenCalled());
    emit([session('a'), session('b')], 'a');
    await userEvent.click(await screen.findByRole('button', { name: 'Chrome' }));
    await screen.findByText('Song b');
    emit([session('a')], 'a');
    expect(await screen.findByText('Song a')).toBeTruthy();
    expect(screen.queryByText('Song b')).toBeNull();
  });

  it('draws art only from a data URL and falls back to an icon without it', async () => {
    const { container } = render(<MusicTab />);
    await waitFor(() => expect(ipc.media.subscribe).toHaveBeenCalled());
    emit([session('a')], 'a');
    await screen.findByText('Song a');
    expect(container.querySelector('img')).toBeNull();
    emit([session('a', { thumbnail: 'data:image/png;base64,AAAA' })], 'a');
    await waitFor(() => expect(container.querySelector('img')?.getAttribute('src')).toBe('data:image/png;base64,AAAA'));
  });

  it('explains an unsupported platform instead of showing controls', async () => {
    vi.mocked(ipc.media.subscribe).mockResolvedValue(ok({ available: false }));
    render(<MusicTab />);
    expect(await screen.findByText(/not available on this platform/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Play' })).toBeNull();
  });

  it('shows a clear failure and tries again on request', async () => {
    vi.mocked(ipc.media.subscribe).mockResolvedValueOnce({ ok: false, error: { code: 'providerFailed', message: 'x' } });
    render(<MusicTab />);
    expect(await screen.findByText(/could not be read/)).toBeTruthy();
    await userEvent.click(screen.getByRole('button', { name: /Try again/ }));
    await waitFor(() => expect(ipc.media.subscribe).toHaveBeenCalledTimes(2));
  });

  it('subscribes on mount and lets go on unmount', async () => {
    const view = render(<MusicTab />);
    await waitFor(() => expect(ipc.media.subscribe).toHaveBeenCalledTimes(1));
    expect(ipc.media.unsubscribe).not.toHaveBeenCalled();
    view.unmount();
    expect(ipc.media.unsubscribe).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(unlisten).toHaveBeenCalled());
  });

  it('announces state in the live region without the track title', async () => {
    render(<MusicTab />);
    await waitFor(() => expect(ipc.media.subscribe).toHaveBeenCalled());
    emit([session('a', { title: 'Hidden Title' })], 'a');
    const live = await screen.findByTestId('music-live');
    await waitFor(() => expect(live.textContent).toBe('Playing in Spotify'));
    expect(live.textContent).not.toContain('Hidden');
  });

  describe('lyrics', () => {
    it('shows one "Show lyrics" button and asks for nothing while the setting is off', async () => {
      render(<MusicTab />);
      await waitFor(() => expect(ipc.media.subscribe).toHaveBeenCalled());
      emit([session('a')], 'a');
      await userEvent.click(await screen.findByRole('button', { name: 'Show lyrics' }));
      expect(ipc.lyrics.openSettings).toHaveBeenCalledTimes(1);
      expect(ipc.lyrics.getForCurrent).not.toHaveBeenCalled();
    });

    it('asks once for the track and shows the calm message when nothing is found', async () => {
      setLyricsPrefs(true, 0);
      render(<MusicTab />);
      await waitFor(() => expect(ipc.media.subscribe).toHaveBeenCalled());
      emit([session('a')], 'a');
      expect(await screen.findByText('No lyrics found')).toBeTruthy();
      emit([session('a', { positionMs: 5000 })], 'a');
      expect(ipc.lyrics.getForCurrent).toHaveBeenCalledTimes(1);
      expect(ipc.lyrics.getForCurrent).toHaveBeenCalledWith('a');
    });

    it('shows the current line with neighbours and a labelled, non-live region', async () => {
      setLyricsPrefs(true, 0);
      vi.mocked(ipc.lyrics.getForCurrent).mockResolvedValue(
        ok({ kind: 'synced', lines: [{ timeMs: 0, text: 'first' }, { timeMs: 60_000, text: 'second' }] }),
      );
      render(<MusicTab />);
      await waitFor(() => expect(ipc.media.subscribe).toHaveBeenCalled());
      emit([session('a', { positionMs: 1000, durationMs: 200_000, ratePermille: 1000 })], 'a');
      await waitFor(() => expect(screen.getByTestId('lyrics-current').textContent).toBe('first'));
      expect(screen.getByText('second')).toBeTruthy();
      const region = screen.getByRole('region', { name: /Lyrics, following the song/ });
      expect(region.getAttribute('aria-live')).toBeNull();
    });

    it('shows plain text with the not-synced note, instrumental and offline messages', async () => {
      setLyricsPrefs(true, 0);
      vi.mocked(ipc.lyrics.getForCurrent).mockResolvedValue(ok({ kind: 'plain', text: 'a\nb' }));
      render(<MusicTab />);
      await waitFor(() => expect(ipc.media.subscribe).toHaveBeenCalled());
      emit([session('a')], 'a');
      expect(await screen.findByText("Lyrics aren't time-synced")).toBeTruthy();
      vi.mocked(ipc.lyrics.getForCurrent).mockResolvedValue(ok({ kind: 'instrumental' }));
      emit([session('a', { title: 'Other' })], 'a');
      expect(await screen.findByText('Instrumental')).toBeTruthy();
      vi.mocked(ipc.lyrics.getForCurrent).mockResolvedValue(ok({ kind: 'offline' }));
      emit([session('a', { title: 'Third' })], 'a');
      expect(await screen.findByText('Lyrics unavailable offline')).toBeTruthy();
    });

    it('hides the lyrics on request, nudges the timing with the buttons and opens the source', async () => {
      setLyricsPrefs(true, 0);
      vi.mocked(ipc.lyrics.getForCurrent).mockResolvedValue(
        ok({ kind: 'synced', lines: [{ timeMs: 0, text: 'first' }] }),
      );
      render(<MusicTab />);
      await waitFor(() => expect(ipc.media.subscribe).toHaveBeenCalled());
      emit([session('a', { positionMs: 0, durationMs: 200_000, ratePermille: 1000 })], 'a');
      await screen.findByTestId('lyrics-current');
      await userEvent.click(screen.getByRole('button', { name: 'Show lyrics earlier' }));
      expect(screen.getByText('Earlier by 0.25 s')).toBeTruthy();
      await userEvent.click(screen.getByRole('button', { name: 'Lyrics from LRCLIB' }));
      expect(ipc.lyrics.openSource).toHaveBeenCalledTimes(1);
      await userEvent.click(screen.getByRole('button', { name: 'Hide lyrics' }));
      expect(screen.queryByTestId('lyrics-current')).toBeNull();
      expect(screen.getByRole('button', { name: 'Show lyrics' })).toBeTruthy();
    });
  });
});
