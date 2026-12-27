// Mirror of the update status. Rust checks, downloads and verifies; this store only shows what it reports.
import { create } from 'zustand';
import { ipc } from '../ipc/client';
import type { UpdateSnapshot_Serialize as UpdateSnapshot } from '../ipc/generated';

export interface UpdateStoreState {
  /** Null until the first answer, and in a plain browser without Tauri. */
  readonly snapshot: UpdateSnapshot | null;
  readonly load: () => Promise<void>;
  readonly checkNow: () => Promise<void>;
  readonly installAndRestart: () => Promise<void>;
  readonly openPreviousRelease: () => Promise<void>;
  /** Subscribes to changes, then reads. Returns the unsubscribe function. */
  readonly start: () => Promise<() => void>;
}

const NO_OP = (): void => undefined;

export const useUpdateStore = create<UpdateStoreState>()((set, get) => {
  async function subscribe(): Promise<() => void> {
    try {
      return await ipc.events.onUpdateStatus((change) => {
        if (change.ok) set({ snapshot: change.value });
        else void get().load();
      });
    } catch {
      return NO_OP; // no Tauri runtime (plain browser)
    }
  }

  return {
    snapshot: null,
    load: async () => {
      const result = await ipc.update.status();
      if (result.ok) set({ snapshot: result.value });
    },
    checkNow: async () => {
      await ipc.update.check();
    },
    installAndRestart: async () => {
      await ipc.update.install();
    },
    openPreviousRelease: async () => {
      await ipc.update.openPreviousRelease();
    },
    start: async () => {
      const unlisten = await subscribe();
      await get().load();
      return unlisten;
    },
  };
});
