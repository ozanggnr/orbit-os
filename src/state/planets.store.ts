// Planets cache. Rust owns the planets; this store reads them through the ipc client only.
// Startup order (M3): subscribe to events first, then list. Rust does not repeat events.
import { create } from 'zustand';
import { ipc } from '../ipc/client';
import type { IpcFailure } from '../ipc/client';
import type { OrbitAppsInfo } from '../ipc/generated';
import type { PlanetDisplay } from '../ipc/mapping';
import type { EnginePlanet } from '../engine';

export type PlanetsStatus = 'idle' | 'loading' | 'ready' | 'error';

export const EMPTY_ORBIT_APPS: OrbitAppsInfo = {
  favorites: [],
  frequent: [],
  newlyAdded: [],
};

export interface PlanetsState {
  readonly planets: readonly EnginePlanet[];
  readonly display: ReadonlyMap<string, PlanetDisplay>;
  readonly orbitApps: OrbitAppsInfo;
  readonly status: PlanetsStatus;
  readonly error: IpcFailure | null;
  readonly load: () => Promise<void>;
  /** Subscribes to changes, then lists. Returns the unsubscribe function. */
  readonly start: () => Promise<() => void>;
  /** Optimistically clears a newly auto-added app's "new" marker on first hover. */
  readonly markSeenLocally: (planetId: string) => void;
}

const NO_OP = (): void => undefined;

export const usePlanetsStore = create<PlanetsState>()((set, get) => {
  /** Only the newest list may write: a slow earlier answer must not replace a newer one. */
  let latestRequest = 0;

  async function load(): Promise<void> {
    latestRequest += 1;
    const request = latestRequest;
    // A reload keeps the current status: the screen must not fall back to its loading state.
    if (get().status === 'idle') set({ status: 'loading' });
    const result = await ipc.planets.list();
    if (request !== latestRequest) return;
    if (result.ok) {
      set({
        planets: result.value.planets,
        display: result.value.display,
        orbitApps: result.value.orbitApps,
        status: 'ready',
        error: null,
      });
    } else {
      set({ status: 'error', error: result.error });
    }
  }

  async function subscribe(): Promise<() => void> {
    try {
      // Also reload when the event payload was unreadable: the list may be out of date.
      return await ipc.events.onPlanetsChanged(() => void get().load());
    } catch {
      return NO_OP; // no Tauri runtime (plain browser): the load below reports the error
    }
  }

  return {
    planets: [],
    display: new Map(),
    orbitApps: EMPTY_ORBIT_APPS,
    status: 'idle',
    error: null,
    load,
    start: async () => {
      const unlisten = await subscribe();
      await get().load();
      return unlisten;
    },
    markSeenLocally: (planetId) =>
      set((state) => {
        if (!state.orbitApps.newlyAdded.includes(planetId)) return state;
        return {
          orbitApps: {
            ...state.orbitApps,
            newlyAdded: state.orbitApps.newlyAdded.filter((id) => id !== planetId),
          },
        };
      }),
  };
});
