// Cache of the shell status. Rust owns the window; this store only mirrors what it reports.
import { create } from 'zustand';
import { ipc } from '../ipc/client';
import type { ShellStatus_Serialize as ShellStatus } from '../ipc/generated';

export interface ShellStoreState {
  /** Null until the first answer, and in a plain browser without Tauri. */
  readonly status: ShellStatus | null;
  readonly load: () => Promise<void>;
  /** Subscribes to changes, then reads. Returns the unsubscribe function. */
  readonly start: () => Promise<() => void>;
}

const NO_OP = (): void => undefined;

export const useShellStore = create<ShellStoreState>()((set, get) => {
  /** An answer that is older than the latest event or the latest request must not win. */
  let latestChange = 0;

  async function subscribe(): Promise<() => void> {
    try {
      return await ipc.events.onShellState((change) => {
        if (!change.ok) {
          void get().load();
          return;
        }
        latestChange += 1;
        set({ status: change.value });
      });
    } catch {
      return NO_OP; // no Tauri runtime (plain browser)
    }
  }

  return {
    status: null,
    load: async () => {
      latestChange += 1;
      const request = latestChange;
      const result = await ipc.shell.status();
      if (result.ok && request === latestChange) set({ status: result.value });
    },
    start: async () => {
      const unlisten = await subscribe();
      await get().load();
      return unlisten;
    },
  };
});

type StatusOnly = Pick<ShellStoreState, 'status'>;

/** Without a status the page decides alone, so a plain browser keeps drawing. */
export function isShellVisible({ status }: StatusOnly): boolean {
  return status === null || status.visibility === 'visible';
}

export function isOverlayOpen({ status }: StatusOnly): boolean {
  return status?.state === 'overlay';
}

/** In the desktop modes the window is either Resting (mouse only) or Overlay (keyboard). */
export function isOnDesktop({ status }: StatusOnly): boolean {
  return status !== null && status.windowMode !== 'floating';
}

/** This build, or this run, is allowed to register autostart. */
export function isAutostartAvailable({ status }: StatusOnly): boolean {
  return status !== null && status.autostart !== 'unavailable';
}
