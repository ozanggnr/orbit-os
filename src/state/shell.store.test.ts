import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ShellStatus_Serialize as ShellStatus } from '../ipc/generated';

vi.mock('../ipc/client', () => ({
  ipc: { shell: { status: vi.fn() }, events: { onShellState: vi.fn() } },
}));

import { ipc } from '../ipc/client';
import type { IpcResult } from '../ipc/client';
import { isAutostartAvailable, isOnDesktop, isOverlayOpen, isShellVisible, useShellStore } from './shell.store';

const statusMock = vi.mocked(ipc.shell.status);
const onStateMock = vi.mocked(ipc.events.onShellState);

const RESTING: ShellStatus = {
  windowMode: 'desktop-bottom',
  state: 'resting',
  visibility: 'visible',
  safeMode: null,
  autostart: 'off',
  hotkeyConflicts: [],
    startupNotice: null,
};
const FAILURE = { ok: false, error: { code: 'transport', message: 'x' } } as const;

beforeEach(() => {
  vi.resetAllMocks();
  useShellStore.setState({ status: null });
});

describe('shell store', () => {
  it('subscribes before it reads, so no change is lost', async () => {
    const stop = vi.fn();
    onStateMock.mockResolvedValue(stop);
    statusMock.mockResolvedValue({ ok: true, value: RESTING });
    expect(await useShellStore.getState().start()).toBe(stop);
    expect(onStateMock.mock.invocationCallOrder[0]).toBeLessThan(statusMock.mock.invocationCallOrder[0] ?? 0);
    expect(useShellStore.getState().status).toEqual(RESTING);
  });

  it('keeps a newer event when an older answer arrives late', async () => {
    let answer: (result: IpcResult<ShellStatus>) => void = () => undefined;
    onStateMock.mockResolvedValue(() => undefined);
    statusMock.mockReturnValue(new Promise((resolve) => (answer = resolve)));
    const started = useShellStore.getState().start();
    await vi.waitFor(() => expect(statusMock).toHaveBeenCalled());
    onStateMock.mock.calls[0]?.[0]({ ok: true, value: { ...RESTING, state: 'overlay' } });
    answer({ ok: true, value: RESTING });
    await started;
    expect(useShellStore.getState().status?.state).toBe('overlay');
  });

  it('reads again after an unreadable event', async () => {
    onStateMock.mockResolvedValue(() => undefined);
    statusMock.mockResolvedValue({ ok: true, value: RESTING });
    await useShellStore.getState().start();
    onStateMock.mock.calls[0]?.[0](FAILURE);
    await vi.waitFor(() => expect(statusMock).toHaveBeenCalledTimes(2));
  });

  it('works without a Tauri runtime', async () => {
    onStateMock.mockRejectedValue(new Error('no runtime'));
    statusMock.mockResolvedValue(FAILURE);
    const stop = await useShellStore.getState().start();
    expect(stop()).toBeUndefined();
    const state = useShellStore.getState();
    expect(state.status).toBeNull();
    const derived = [isShellVisible, isOverlayOpen, isOnDesktop, isAutostartAvailable].map((select) => select(state));
    expect(derived).toEqual([true, false, false, false]);
  });

  it('counts everything but visible as hidden', () => {
    const visibilities = ['visible', 'hidden', 'minimized', 'locked', 'fullscreenApp', 'covered'] as const;
    const visible = visibilities.filter((visibility) => isShellVisible({ status: { ...RESTING, visibility } }));
    expect(visible).toEqual(['visible']);
  });
});
