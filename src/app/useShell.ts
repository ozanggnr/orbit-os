// Connects the page with the shell window: status and settings events, the ready signal, Esc, and the
// click that raises the resting window.
import { useEffect, useRef } from 'react';
import { ipc } from '../ipc/client';
import { useSettingsStore } from '../state/settings.store';
import { useShellStore } from '../state/shell.store';
import { useUpdateStore } from '../state/update.store';
import { useToastStore } from '../state/toast.store';
import { useUiStore } from '../state/ui.store';

/** A frame may never come (no GPU, occluded window). The window must appear anyway. */
export const FIRST_FRAME_TIMEOUT_MS = 500;
/** The orbit loads its renderer first. Longer than that means it is not coming. */
export const ORBIT_FRAME_TIMEOUT_MS = 3000;
/** The canvas decides by itself: a click on a planet opens it without raising the window. */
const CANVAS_SELECTOR = '[data-orbit-host]';

export function useShell(isContentReady: boolean, awaitsOrbit = false): void {
  useShellEvents();
  useStartupNotice();
  useReadySignal(isContentReady, awaitsOrbit);
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      // A menu, dialog or field that used Esc for itself has prevented the default.
      if (event.key === 'Escape' && !event.defaultPrevented) void ipc.shell.dismissOverlay();
    };
    const onPointerDown = (event: PointerEvent): void => {
      const isCanvas = event.target instanceof Element && event.target.closest(CANVAS_SELECTOR) !== null;
      if (!isCanvas && useShellStore.getState().status?.state === 'resting') void ipc.shell.openOverlay();
    };
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('pointerdown', onPointerDown);
    return () => {
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('pointerdown', onPointerDown);
    };
  }, []);
}

/** Tells the user once when the old database could not be read and a new one was started. */
function useStartupNotice(): void {
  const notice = useShellStore((state) => state.status?.startupNotice ?? null);
  const isShown = useRef(false);
  useEffect(() => {
    if (notice !== 'databaseRecovered' || isShown.current) return;
    isShown.current = true;
    useToastStore.getState().push({
      tone: 'warning',
      title: 'Your saved data could not be read',
      description: 'Orbit OS started with a new database. The unreadable file was kept in the data folder, with "corrupt" in its name.',
    });
  }, [notice]);
}

function useShellEvents(): void {
  useEffect(() => {
    let isActive = true;
    let stops: ReadonlyArray<() => void> = [];
    const subscriptions = Promise.all([useShellStore.getState().start(), useSettingsStore.getState().watch(),
      useUpdateStore.getState().start(),
    ]);
    void subscriptions.then((unlisteners) => {
      if (isActive) stops = unlisteners;
      else unlisteners.forEach((stop) => stop());
    });
    return () => {
      isActive = false;
      stops.forEach((stop) => stop());
    };
  }, []);
}

/** Rust shows the window only after this, and counts the start as successful. */
function useReadySignal(isContentReady: boolean, awaitsOrbit: boolean): void {
  const hasDrawnOrbit = useUiStore((state) => state.hasDrawnOrbit);
  const isSent = useRef(false);
  useEffect(() => {
    if (!isContentReady || isSent.current) return undefined;
    const send = (): void => {
      if (isSent.current) return;
      isSent.current = true;
      void ipc.shell.ready();
    };
    if (awaitsOrbit) {
      if (hasDrawnOrbit) {
        send();
        return undefined;
      }
      const limit = setTimeout(send, ORBIT_FRAME_TIMEOUT_MS);
      return () => clearTimeout(limit);
    }
    // The window is still hidden, and a hidden page gets no frames.
    if (document.visibilityState === 'hidden') {
      send();
      return undefined;
    }
    const frame = requestAnimationFrame(send);
    const timer = setTimeout(send, FIRST_FRAME_TIMEOUT_MS);
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(timer);
    };
  }, [isContentReady, awaitsOrbit, hasDrawnOrbit]);
}
