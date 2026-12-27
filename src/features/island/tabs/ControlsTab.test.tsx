// @vitest-environment jsdom
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../../../ipc/client', () => ({
  ipc: {
    controls: {
      status: vi.fn(),
      setVolume: vi.fn(),
      setMuted: vi.fn(),
      powerRequest: vi.fn(),
      powerConfirm: vi.fn(),
      powerCancel: vi.fn(),
      launch: vi.fn(),
    },
  },
}));

import { ipc } from '../../../ipc/client';
import type { ControlsStatus_Serialize as ControlsStatus } from '../../../ipc/generated';
import ControlsTab from './ControlsTab';

const FULL: ControlsStatus = { power: 'available', volume: { level: 40, muted: false }, launchers: true };
const ok = <T,>(value: T): { ok: true; value: T } => ({ ok: true, value });

interface Mounted {
  readonly guard: { current: (() => boolean) | null };
  readonly unmount: () => void;
}

function mount(status: ControlsStatus = FULL): Mounted {
  vi.mocked(ipc.controls.status).mockResolvedValue(ok(status));
  const guard: { current: (() => boolean) | null } = { current: null };
  const view = render(
    <ControlsTab
      visible
      onEscapeGuard={(next) => {
        guard.current = next;
      }}
    />,
  );
  return { guard, unmount: view.unmount };
}

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(ipc.controls.powerCancel).mockResolvedValue(ok(null));
  vi.mocked(ipc.controls.setVolume).mockResolvedValue(ok(null));
  vi.mocked(ipc.controls.setMuted).mockResolvedValue(ok(null));
  vi.mocked(ipc.controls.launch).mockResolvedValue(ok(null));
});

describe('ControlsTab', () => {
  it('offers power, volume and both launchers when the platform has them', async () => {
    mount();
    expect(await screen.findByRole('button', { name: 'Lock' })).toBeTruthy();
    for (const name of ['Sleep', 'Sign out', 'Restart', 'Shut down', 'Mute', 'Screen snip', 'System settings']) {
      expect(screen.getByRole('button', { name })).toBeTruthy();
    }
    expect(screen.getByRole('slider', { name: 'Volume' })).toBeTruthy();
  });

  it('runs lock on one click and never asks for a confirmation', async () => {
    vi.mocked(ipc.controls.powerRequest).mockResolvedValue(ok({ kind: 'ran' }));
    mount();
    await userEvent.click(await screen.findByRole('button', { name: 'Lock' }));
    await waitFor(() => expect(ipc.controls.powerRequest).toHaveBeenCalledWith('lock'));
    expect(ipc.controls.powerConfirm).not.toHaveBeenCalled();
    expect(await screen.findByText('Lock started.')).toBeTruthy();
  });

  it('asks before restart, focuses Cancel, and confirms with the token only on the second click', async () => {
    vi.mocked(ipc.controls.powerRequest).mockResolvedValue(ok({ kind: 'needsConfirm', token: 'tok-1' }));
    vi.mocked(ipc.controls.powerConfirm).mockResolvedValue(ok({ kind: 'ran' }));
    mount();
    await userEvent.click(await screen.findByRole('button', { name: 'Restart' }));
    const cancel = await screen.findByRole('button', { name: 'Cancel' });
    await waitFor(() => expect(document.activeElement).toBe(cancel));
    expect(ipc.controls.powerConfirm).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole('button', { name: 'Restart now' }));
    await waitFor(() => expect(ipc.controls.powerConfirm).toHaveBeenCalledWith('tok-1'));
    expect(screen.queryByRole('button', { name: 'Restart now' })).toBeNull();
  });

  it('announces the question in the polite live region', async () => {
    vi.mocked(ipc.controls.powerRequest).mockResolvedValue(ok({ kind: 'needsConfirm', token: 'tok-2' }));
    mount();
    await userEvent.click(await screen.findByRole('button', { name: 'Shut down' }));
    const live = await screen.findByTestId('controls-live');
    expect(live.getAttribute('aria-live')).toBe('polite');
    await waitFor(() => expect(live.textContent).toContain('Confirm to shut down'));
  });

  it('cancels with the Cancel button and tells the backend to drop the token', async () => {
    vi.mocked(ipc.controls.powerRequest).mockResolvedValue(ok({ kind: 'needsConfirm', token: 'tok-3' }));
    mount();
    await userEvent.click(await screen.findByRole('button', { name: 'Sign out' }));
    await userEvent.click(await screen.findByRole('button', { name: 'Cancel' }));
    expect(ipc.controls.powerCancel).toHaveBeenCalled();
    expect(ipc.controls.powerConfirm).not.toHaveBeenCalled();
    expect(screen.queryByRole('button', { name: 'Sign out now' })).toBeNull();
  });

  it('lets Esc close an open confirmation first and leaves the island alone', async () => {
    vi.mocked(ipc.controls.powerRequest).mockResolvedValue(ok({ kind: 'needsConfirm', token: 'tok-4' }));
    const { guard } = mount();
    await userEvent.click(await screen.findByRole('button', { name: 'Restart' }));
    await screen.findByRole('button', { name: 'Restart now' });
    let first = false;
    act(() => {
      first = guard.current?.() ?? false;
    });
    expect(first).toBe(true);
    expect(screen.queryByRole('button', { name: 'Restart now' })).toBeNull();
    expect(guard.current?.()).toBe(false);
  });

  it('drops an open confirmation when the tab goes away', async () => {
    vi.mocked(ipc.controls.powerRequest).mockResolvedValue(ok({ kind: 'needsConfirm', token: 'tok-5' }));
    const { unmount } = mount();
    await userEvent.click(await screen.findByRole('button', { name: 'Shut down' }));
    await screen.findByRole('button', { name: 'Shut down now' });
    unmount();
    expect(ipc.controls.powerCancel).toHaveBeenCalled();
  });

  it('says what happened when the backend refuses', async () => {
    vi.mocked(ipc.controls.powerRequest).mockResolvedValue(ok({ kind: 'rateLimited' }));
    mount();
    await userEvent.click(await screen.findByRole('button', { name: 'Sleep' }));
    expect(await screen.findByText(/Another power action just ran/)).toBeTruthy();
  });

  it('sends one debounced volume write for a drag', async () => {
    mount();
    const slider = await screen.findByRole('slider', { name: 'Volume' });
    fireEvent.change(slider, { target: { value: '55' } });
    fireEvent.change(slider, { target: { value: '60' } });
    fireEvent.change(slider, { target: { value: '70' } });
    await waitFor(() => expect(ipc.controls.setVolume).toHaveBeenCalledTimes(1));
    expect(ipc.controls.setVolume).toHaveBeenCalledWith(70);
  });

  it('toggles mute from the system state', async () => {
    mount();
    await userEvent.click(await screen.findByRole('button', { name: 'Mute' }));
    expect(ipc.controls.setMuted).toHaveBeenCalledWith(true);
  });

  it('opens the two fixed launchers', async () => {
    mount();
    await userEvent.click(await screen.findByRole('button', { name: 'Screen snip' }));
    await userEvent.click(screen.getByRole('button', { name: 'System settings' }));
    expect(ipc.controls.launch).toHaveBeenNthCalledWith(1, 'snip');
    expect(ipc.controls.launch).toHaveBeenNthCalledWith(2, 'settings');
  });

  it('hides every control on a platform that offers none', async () => {
    mount({ power: 'unsupported', volume: null, launchers: false });
    expect(await screen.findByText(/not available on this platform/)).toBeTruthy();
    // Only "Exit Orbit OS" remains: it works on every platform.
    expect(screen.getAllByRole('button').map((button) => button.textContent)).toEqual(['Exit Orbit OS']);
    expect(screen.queryByRole('slider')).toBeNull();
  });

  it('shows a note instead of power buttons in a development build', async () => {
    mount({ ...FULL, power: 'devBuild' });
    expect(await screen.findByText(/switched off in development builds/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Restart' })).toBeNull();
    expect(screen.getByRole('slider', { name: 'Volume' })).toBeTruthy();
  });
});
