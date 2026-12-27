import { useEffect } from 'react';
import type { RefObject } from 'react';
import type { OrbitController } from './OrbitController';

/** What the end-to-end tests may ask the running orbit. Only the dev server and the build that Playwright makes
 * (`VITE_ORBIT_E2E` set) have it; a release build drops it. */
export interface OrbitDebug {
  /** Where a planet is on the canvas now, in the pixel space of the orbit host, or null when there is none. */
  readonly planetPoint: (planetId: string) => { readonly x: number; readonly y: number } | null;
}

declare global {
  interface Window {
    __orbitDebug?: OrbitDebug;
  }
}

/** Registers `window.__orbitDebug` in those two builds. Playwright uses it to put the pointer on a planet
 * in one step; the alternative is a scan of the whole canvas with a pointer move per grid cell. */
export function useOrbitDebug(runtimeRef: RefObject<{ readonly controller: OrbitController } | null>): void {
  useEffect(() => {
    if (!import.meta.env.DEV && import.meta.env.VITE_ORBIT_E2E === undefined) return undefined;
    window.__orbitDebug = {
      planetPoint: (planetId) => {
        const planets = runtimeRef.current?.controller.getScene().planets ?? [];
        const planet = planets.find((candidate) => candidate.id === planetId && candidate.exiting !== true);
        return planet === undefined ? null : { x: planet.x, y: planet.y };
      },
    };
    return () => {
      delete window.__orbitDebug;
    };
  }, [runtimeRef]);
}
