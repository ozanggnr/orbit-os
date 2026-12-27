// Demo planets for development, and for measurement builds only: `VITE_ORBIT_DEMO=<count>` at build time
// (used by scripts/measure-idle.ps1). Both are build-time constants, so a normal production build contains
// neither the import nor src/dev/.
import { useEffect, useState } from 'react';
import type { DemoPlanets } from '../../dev/demoPlanets';

/**
 * Returns demo planets while `wanted` is true, in DEV only. `count` overrides the `?demo=N` flag;
 * `null` turns the demo off (tests, production-like runs).
 */
// `!== undefined` on the raw env value folds to `false` at build time, so the whole demo path is dropped.
const DEMO_BUILD = import.meta.env.VITE_ORBIT_DEMO !== undefined;

function buildDemoCount(fallback: number): number {
  const value = Number(import.meta.env.VITE_ORBIT_DEMO);
  return Number.isInteger(value) && value > 0 ? value : fallback;
}

export function useDemoPlanets(wanted: boolean, count: number | null | undefined): DemoPlanets | null {
  const enabled = (import.meta.env.DEV || DEMO_BUILD) && wanted && count !== null;
  const [demo, setDemo] = useState<DemoPlanets | null>(null);
  useEffect(() => {
    if (!enabled) return undefined;
    let cancelled = false;
    void import('../../dev/demoPlanets').then((module) => {
      if (cancelled) return;
      const size =
        count ?? module.demoCountFromSearch(window.location.search) ?? (DEMO_BUILD ? buildDemoCount(module.DEMO_SMALL_COUNT) : module.DEMO_SMALL_COUNT);
      setDemo(module.demoPlanets(size));
    });
    return () => {
      cancelled = true;
    };
  }, [enabled, count]);
  return enabled ? demo : null;
}
