// Unified app-only orbital layout (ADR-0019, ADR-0022).
// Orbits from the center out: Favorites, Frequent, and Day (arcs-only clock ring; no planets).
import type { EnginePlanet, OrbitConfig, OrbitPositioning } from '../engine';

export type UnifiedOrbitId = 'favorites' | 'frequent' | 'day';

export interface OrbitAppsSelection {
  readonly favorites: readonly string[];
  readonly frequent: readonly string[];
  readonly newlyAdded: readonly string[];
}

export interface OrbitSetupHint {
  readonly orbitId: UnifiedOrbitId;
  readonly label: string;
  readonly text: string;
  readonly providerId?: string;
}

export interface UnifiedOrbitSpec {
  readonly id: UnifiedOrbitId;
  readonly label: string;
  readonly providers: readonly string[];
  readonly categories: readonly string[];
  readonly positioning: OrbitPositioning;
  readonly arcsOnly?: boolean;
  readonly secondsPerRevolution: number;
  readonly direction: 1 | -1;
  readonly windowStartHour?: number;
  readonly windowEndHour?: number;
  /** Shown when the orbit has no planets and its provider is configurable. */
  readonly setupHint?: { readonly text: string; readonly providerId?: string };
}

/** Orbits ordered from the center outward (ADR-0022). */
export const UNIFIED_ORBITS: readonly UnifiedOrbitSpec[] = [
  {
    id: 'favorites',
    label: 'Favorites',
    providers: ['apps'],
    categories: ['favorites', 'apps'],
    positioning: 'slots',
    secondsPerRevolution: 380,
    direction: 1,
  },
  {
    id: 'frequent',
    label: 'Frequent',
    providers: ['apps'],
    categories: ['frequent', 'apps'],
    positioning: 'slots',
    secondsPerRevolution: 520,
    direction: -1,
  },
  {
    id: 'day',
    label: 'Day',
    providers: ['calendar', 'tasks'],
    categories: ['day', 'calendar', 'tasks'],
    positioning: 'clock',
    arcsOnly: true,
    secondsPerRevolution: 86_400,
    direction: 1,
    windowStartHour: 6,
    windowEndHour: 24,
    setupHint: { text: 'Add a calendar', providerId: 'calendar' },
  },
];

const EXTRA_BASE_SECONDS = 720;
const EXTRA_STEP_SECONDS = 90;

const KNOWN_IDS = new Set<string>(UNIFIED_ORBITS.map((orbit) => orbit.id));
const ORBIT_BY_ID = new Map<string, UnifiedOrbitSpec>(UNIFIED_ORBITS.map((orbit) => [orbit.id, orbit]));

const DISPLAY_LABELS: Readonly<Record<string, string>> = {
  favorites: 'Favorites',
  frequent: 'Frequent',
  day: 'Day',
  now: 'Now',
  projects: 'Projects',
  tools: 'Tools',
  skills: 'Skills',
};

function toOrbitConfig(spec: UnifiedOrbitSpec, ringIndex: number): OrbitConfig {
  return {
    id: spec.id,
    ringIndex,
    secondsPerRevolution: spec.secondsPerRevolution,
    direction: spec.direction,
    positioning: spec.positioning,
    ...(spec.arcsOnly === true ? { arcsOnly: true } : {}),
    ...(spec.windowStartHour !== undefined ? { windowStartHour: spec.windowStartHour } : {}),
    ...(spec.windowEndHour !== undefined ? { windowEndHour: spec.windowEndHour } : {}),
  };
}

function hasValidArcDuration(planet: EnginePlanet): boolean {
  return (
    typeof planet.startsAt === 'number' &&
    Number.isFinite(planet.startsAt) &&
    typeof planet.endsAt === 'number' &&
    Number.isFinite(planet.endsAt) &&
    planet.endsAt > planet.startsAt
  );
}

/**
 * Orbit membership filter (ADR-0022):
 * - Only non-hidden `apps` planets in `orbitApps.favorites` or `orbitApps.frequent` become orbit planets.
 * - Timed `day` events pass through solely so the engine draws duration arcs on the arcs-only Day ring.
 * - Git, sessions, skills, folders, untimed tasks, and non-selected apps stay in the store for the
 *   palette and panels, never reaching the orbit rings.
 */
export function selectOrbitPlanets(
  planets: readonly EnginePlanet[],
  display: ReadonlyMap<string, { readonly providerId: string }>,
  orbitApps: OrbitAppsSelection,
): EnginePlanet[] {
  const favorites = new Set(orbitApps.favorites);
  const frequent = new Set(orbitApps.frequent);
  const out: EnginePlanet[] = [];
  for (const planet of planets) {
    if (planet.hidden) continue;
    const providerId = display.get(planet.id)?.providerId;
    if (providerId === 'apps') {
      if (favorites.has(planet.id)) {
        out.push(planet.orbitId === 'favorites' ? planet : { ...planet, orbitId: 'favorites' });
      } else if (frequent.has(planet.id)) {
        out.push(planet.orbitId === 'frequent' ? planet : { ...planet, orbitId: 'frequent' });
      }
      continue;
    }
    if (planet.orbitId === 'day' && hasValidArcDuration(planet)) {
      out.push(planet);
    }
  }
  return out;
}

/**
 * Builds engine OrbitConfigs from the unified app-only layout and current visible orbit planets.
 * Favorites and Frequent collapse when empty; the Day arcs-only clock ring is included whenever
 * at least one app planet or timed event is present. Unknown orbit ids are appended cleanly.
 */
export function orbitsForUnified(planets: readonly EnginePlanet[]): OrbitConfig[] {
  const populated = new Set<string>();
  let hasAnyVisible = false;
  for (const planet of planets) {
    if (planet.hidden) continue;
    populated.add(planet.orbitId);
    hasAnyVisible = true;
  }

  const configs: OrbitConfig[] = [];
  for (const spec of UNIFIED_ORBITS) {
    const include = spec.id === 'day' ? hasAnyVisible : populated.has(spec.id);
    if (include) {
      configs.push(toOrbitConfig(spec, configs.length));
    }
  }

  const extras = [...populated].filter((id) => !KNOWN_IDS.has(id)).sort();
  for (const id of extras) {
    const index = configs.length;
    configs.push({
      id,
      ringIndex: index,
      secondsPerRevolution: EXTRA_BASE_SECONDS + index * EXTRA_STEP_SECONDS,
      direction: index % 2 === 0 ? 1 : -1,
      positioning: 'slots',
    });
  }

  return configs;
}

/** One-line setup hints for collapsed orbits whose provider can be configured in Settings. */
export function collapsedSetupHints(planets: readonly EnginePlanet[]): OrbitSetupHint[] {
  const populated = new Set<string>();
  for (const planet of planets) {
    if (!planet.hidden) populated.add(planet.orbitId);
  }

  const hints: OrbitSetupHint[] = [];
  for (const spec of UNIFIED_ORBITS) {
    if (!populated.has(spec.id) && spec.setupHint !== undefined) {
      hints.push({
        orbitId: spec.id,
        label: spec.label,
        text: spec.setupHint.text,
        ...(spec.setupHint.providerId !== undefined ? { providerId: spec.setupHint.providerId } : {}),
      });
    }
  }
  return hints;
}

/** Human-readable label for a known or unknown orbit id. */
export function orbitLabel(orbitId: string): string {
  const spec = ORBIT_BY_ID.get(orbitId);
  if (spec !== undefined) return spec.label;
  const known = DISPLAY_LABELS[orbitId];
  if (known !== undefined) return known;
  return orbitId.length === 0 ? orbitId : `${orbitId.charAt(0).toUpperCase()}${orbitId.slice(1)}`;
}
