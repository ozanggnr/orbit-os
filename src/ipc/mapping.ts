// The only bridge between generated wire types and engine types (the project plan §1.2a). Pure functions.
import type { EnginePlanet } from '../engine';
import { decodePlanetsSnapshot } from './decode';
import type { OrbitAppsInfo, PlanetPin_Serialize as PlanetPin, PlanetSpec_Serialize as PlanetSpec } from './generated';

/**
 * Says where every wire field goes. A field added to or removed from the Rust `PlanetSpec` breaks
 * the build here until someone decides what happens to it.
 */
export const PLANET_FIELD_TARGETS = {
  id: 'both',
  orbit: 'engine',
  weight: 'engine',
  urgency: 'engine',
  startsAt: 'engine',
  endsAt: 'engine',
  providerId: 'display',
  title: 'display',
  subtitle: 'display',
  icon: 'display',
  badge: 'display',
  primaryAction: 'display',
} as const satisfies Record<keyof PlanetSpec, 'engine' | 'display' | 'both'>;

type FieldTargets = typeof PLANET_FIELD_TARGETS;
type DisplayField = { [K in keyof FieldTargets]: FieldTargets[K] extends 'engine' ? never : K }[keyof FieldTargets];

/** Wire fields that the engine does not know: the UI draws them. */
export type PlanetDisplay = Readonly<Required<Pick<PlanetSpec, DisplayField>>>;

export interface MappedPlanets {
  readonly planets: readonly EnginePlanet[];
  readonly display: ReadonlyMap<string, PlanetDisplay>;
  readonly orbitApps: OrbitAppsInfo;
}

/**
 * Wire planet and its saved pin to an engine planet. A pinned slot belongs to one orbit, so it is
 * ignored when the planet has moved to another one. Hiding applies on any orbit.
 */
export function toEnginePlanet(spec: PlanetSpec, pin: PlanetPin | null): EnginePlanet {
  return {
    id: spec.id,
    orbitId: spec.orbit,
    weight: spec.weight,
    urgency: spec.urgency,
    pinnedSlot: pin !== null && pin.orbit === spec.orbit ? pin.slot : null,
    hidden: pin?.hidden ?? false,
    startsAt: spec.startsAt,
    endsAt: spec.endsAt,
  };
}

export function toPlanetDisplay(spec: PlanetSpec): PlanetDisplay {
  return {
    id: spec.id,
    providerId: spec.providerId,
    title: spec.title,
    subtitle: spec.subtitle,
    icon: spec.icon,
    badge: spec.badge,
    primaryAction: spec.primaryAction,
  };
}

/** The reverse of toEnginePlanet and toPlanetDisplay. Both halves must describe the same planet. */
export function toPlanetSpec(planet: EnginePlanet, display: PlanetDisplay): PlanetSpec {
  if (planet.id !== display.id) {
    throw new Error('toPlanetSpec: the engine planet and the display data have different ids');
  }
  return {
    ...display,
    orbit: planet.orbitId,
    weight: planet.weight,
    urgency: planet.urgency,
    startsAt: planet.startsAt ?? null,
    endsAt: planet.endsAt ?? null,
  };
}

/** The pin to save for a planet, or null when it has no user placement. */
export function toPlanetPin(planet: EnginePlanet): PlanetPin | null {
  if (planet.pinnedSlot === null && !planet.hidden) return null;
  return { planetId: planet.id, orbit: planet.orbitId, slot: planet.pinnedSlot, hidden: planet.hidden };
}

/** Validates a `planets_list` response and splits it into engine planets and display data. */
export function mapPlanetsSnapshot(response: unknown): MappedPlanets {
  const snapshot = decodePlanetsSnapshot(response);
  const pins = new Map(snapshot.pins.map((pin) => [pin.planetId, pin]));
  return {
    planets: snapshot.planets.map((spec) => toEnginePlanet(spec, pins.get(spec.id) ?? null)),
    display: new Map(snapshot.planets.map((spec) => [spec.id, toPlanetDisplay(spec)])),
    orbitApps: snapshot.orbitApps,
  };
}
