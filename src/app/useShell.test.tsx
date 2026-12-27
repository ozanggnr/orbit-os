// @vitest-environment jsdom
import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ipc } from '../ipc/client';
import { useShellStore } from '../state/shell.store';
import { useToastStore } from '../state/toast.store';
import { useUiStore } from '../state/ui.store';
import type { ShellStatus_Serialize } from '../ipc/generated';
import { FIRST_FRAME_TIMEOUT_MS, ORBIT_FRAME_TIMEOUT_MS, useShell } from './useShell';

const RESTING: ShellStatus_Serialize = {
  windowMode: 'desktop-bottom',
  state: 'resting',
  visibility: 'visible',
  safeMode: null,
  autostart: 'off',
  hotkeyConflicts: [],
    startupNotice: null,
};

const done = { ok: true, value: null } as const;

function pressEscape(isUsed: boolean): void {
  const event = new KeyboardEvent('keydown', { key: 'Escape', cancelable: true });
  if (isUsed) event.preventDefault();
  window.dispatchEvent(event);
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(ipc.shell, 'ready').mockResolvedValue(done);
  vi.spyOn(ipc.shell, 'dismissOverlay').mockResolvedValue(done);
  vi.spyOn(ipc.shell, 'openOverlay').mockResolvedValue(done);
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  useShellStore.setState({ status: null });
  useUiStore.setState({ hasDrawnOrbit: false });
  document.body.replaceChildren();
});

describe('useShell', () => {
  it('shows the database-recovered notice once, and nothing for a normal start', () => {
    useToastStore.getState().clear();
    useShellStore.setState({ status: RESTING });
    const { rerender } = renderHook(() => useShell(false));
    expect(useToastStore.getState().toasts).toHaveLength(0);
    act(() => useShellStore.setState({ status: { ...RESTING, startupNotice: 'databaseRecovered' } }));
    rerender();
    act(() => useShellStore.setState({ status: { ...RESTING, startupNotice: 'databaseRecovered', state: 'overlay' } }));
    rerender();
    expect(useToastStore.getState().toasts).toHaveLength(1);
    useToastStore.getState().clear();
  });

  it('reports ready once, and only after there is content', () => {
    const { rerender } = renderHook(({ ready }) => useShell(ready), { initialProps: { ready: false } });
    vi.advanceTimersByTime(FIRST_FRAME_TIMEOUT_MS * 2);
    expect(ipc.shell.ready).not.toHaveBeenCalled();
    rerender({ ready: true });
    vi.advanceTimersByTime(FIRST_FRAME_TIMEOUT_MS * 2);
    expect(ipc.shell.ready).toHaveBeenCalledTimes(1);
  });

  it('reports ready without a frame, at once in a hidden page and after the timeout in a visible one', () => {
    vi.spyOn(window, 'requestAnimationFrame').mockReturnValue(1);
    const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
    renderHook(() => useShell(true)).unmount();
    expect(ipc.shell.ready).toHaveBeenCalledTimes(1);

    visibility.mockReturnValue('visible');
    renderHook(() => useShell(true));
    vi.advanceTimersByTime(FIRST_FRAME_TIMEOUT_MS - 1);
    expect(ipc.shell.ready).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(1);
    expect(ipc.shell.ready).toHaveBeenCalledTimes(2);
  });

  it('waits for the orbit to draw when the orbit is the first screen', () => {
    vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
    renderHook(() => useShell(true, true));
    vi.advanceTimersByTime(FIRST_FRAME_TIMEOUT_MS * 2);
    expect(ipc.shell.ready).not.toHaveBeenCalled();
    act(() => useUiStore.getState().reportOrbitFrame());
    expect(ipc.shell.ready).toHaveBeenCalledTimes(1);
  });

  it('shows the window anyway when the orbit never draws', () => {
    renderHook(() => useShell(true, true));
    vi.advanceTimersByTime(ORBIT_FRAME_TIMEOUT_MS);
    expect(ipc.shell.ready).toHaveBeenCalledTimes(1);
  });

  it('dismisses the overlay with Esc, unless something else used the key', () => {
    renderHook(() => useShell(false));
    pressEscape(true);
    expect(ipc.shell.dismissOverlay).not.toHaveBeenCalled();
    pressEscape(false);
    expect(ipc.shell.dismissOverlay).toHaveBeenCalledTimes(1);
  });

  it('raises the resting window on a click outside of the canvas', () => {
    const canvas = document.createElement('div');
    canvas.setAttribute('data-orbit-host', '');
    document.body.append(canvas);
    renderHook(() => useShell(false));
    const click = (target: Element): boolean => target.dispatchEvent(new Event('pointerdown', { bubbles: true }));

    click(document.body); // the state is not known yet
    useShellStore.setState({ status: RESTING });
    click(canvas);
    expect(ipc.shell.openOverlay).not.toHaveBeenCalled();
    click(document.body);
    expect(ipc.shell.openOverlay).toHaveBeenCalledTimes(1);
  });
});
