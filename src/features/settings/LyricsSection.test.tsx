// @vitest-environment jsdom
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../../ipc/client', () => ({
  ipc: { lyrics: { clearCache: vi.fn() } },
}));

import { ipc } from '../../ipc/client';
import { useSettingsStore } from '../../state/settings.store';
import { LyricsSection } from './LyricsSection';

const setEnabled = vi.fn();
const setOffset = vi.fn();

function start(lyricsEnabled: boolean, lyricsOffsetMs = 0): void {
  useSettingsStore.setState({
    values: { ...useSettingsStore.getState().values, lyricsEnabled, lyricsOffsetMs },
    setLyricsEnabled: setEnabled,
    setLyricsOffsetMs: setOffset,
  });
}

beforeEach(() => {
  vi.resetAllMocks();
  setEnabled.mockResolvedValue(undefined);
  setOffset.mockResolvedValue(undefined);
  vi.mocked(ipc.lyrics.clearCache).mockResolvedValue({ ok: true, value: null });
  start(false);
});

describe('LyricsSection', () => {
  it('is off by default and explains what is sent before anything turns on', async () => {
    render(<LyricsSection />);
    const toggle = screen.getByRole('switch', { name: /Show synced lyrics/ });
    expect(toggle.getAttribute('aria-checked')).toBe('false');
    await userEvent.click(toggle);
    expect(setEnabled).not.toHaveBeenCalled();
    const dialog = screen.getByRole('dialog');
    expect(dialog.textContent).toContain('song title, artist, album and length');
    expect(dialog.textContent).toContain('lrclib.net');
    expect(dialog.textContent).toContain('IP address');
    expect(dialog.textContent).toContain('does not store lyrics on disk');
  });

  it('"Not now" changes nothing and "Turn on" saves the choice', async () => {
    render(<LyricsSection />);
    await userEvent.click(screen.getByRole('switch', { name: /Show synced lyrics/ }));
    await userEvent.click(screen.getByRole('button', { name: 'Not now' }));
    expect(setEnabled).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole('switch', { name: /Show synced lyrics/ }));
    await userEvent.click(screen.getByRole('button', { name: 'Turn on' }));
    expect(setEnabled).toHaveBeenCalledWith(true);
  });

  it('turns off at once with no question', async () => {
    start(true);
    render(<LyricsSection />);
    await userEvent.click(screen.getByRole('switch', { name: /Show synced lyrics/ }));
    expect(setEnabled).toHaveBeenCalledWith(false);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('steps the timing by 250 ms and stops at 2 s', async () => {
    start(true, 1750);
    render(<LyricsSection />);
    await userEvent.click(screen.getByRole('button', { name: /Show lyrics earlier by 250 ms/ }));
    expect(setOffset).toHaveBeenLastCalledWith(2000);
    await userEvent.click(screen.getByRole('button', { name: /Show lyrics later by 250 ms/ }));
    expect(setOffset).toHaveBeenLastCalledWith(1500);
  });

  it('clears the cache and says so', async () => {
    render(<LyricsSection />);
    await userEvent.click(screen.getByRole('button', { name: 'Clear lyrics cache' }));
    await waitFor(() => expect(screen.getByText('Lyrics cache cleared.')).toBeTruthy());
    expect(ipc.lyrics.clearCache).toHaveBeenCalledTimes(1);
  });
});
