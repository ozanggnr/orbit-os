// Layout geometry: ring radii, per-orbit slot gaps and planet sizes. Slot placement lives in slots.ts.
import { clamp01 } from './math';
import { SLOT_ANGLE, SLOT_COUNT, assignSlots, pinsOf } from './slots';
import type { EnginePlanet, LayoutResult, OrbitConfig, PlacedPlanet, SlotAssignment, Viewport } from './types';

export { SLOT_ANGLE, SLOT_COUNT } from './slots';

/** Minimum hit area per planet (the project plan §1.6). */
export const MIN_HIT_SIZE = 44;
export const PLANET_MAX_SIZE = 64;
/** Visual gap kept between neighbouring planets, in logical px. */
export const GAP_PX = 8;
export const LAYOUT_PADDING = 24;
export const HUB_RADIUS = 72;

const BASE_PLANET_SIZE = 32;
const WEIGHT_SIZE_SPAN = PLANET_MAX_SIZE - BASE_PLANET_SIZE;
const HUB_SHARE_OF_OUTER = 0.3;

export interface RingGeometry {
  readonly hubRadius: number;
  readonly radii: Record<string, number>;
}

function compareIds(a: string, b: string): number {
  if (a < b) return -1;
  return a > b ? 1 : 0;
}

function sortOrbits(orbits: readonly OrbitConfig[]): OrbitConfig[] {
  return [...orbits].sort((a, b) => a.ringIndex - b.ringIndex || compareIds(a.id, b.id));
}

export function planetSize(weight: number): number {
  return Math.max(MIN_HIT_SIZE, BASE_PLANET_SIZE + WEIGHT_SIZE_SPAN * clamp01(weight));
}

function finiteOrZero(value: number): number {
  return Number.isFinite(value) ? value : 0;
}

/**
 * Minimum slot distance between two planets on an orbit of this radius so their
 * circles (sized for the largest planet plus a gap) never overlap.
 */
function minSlotGap(radius: number): number {
  const required = PLANET_MAX_SIZE + GAP_PX;
  if (radius <= 0 || required > 2 * radius) return SLOT_COUNT;
  const separationRadians = 2 * Math.asin(required / (2 * radius));
  return Math.min(SLOT_COUNT, Math.max(1, Math.ceil(separationRadians / SLOT_ANGLE)));
}

/** Hub radius and ring radii for a viewport. Rings fit the smaller side; the hub is reserved. */
export function computeRingGeometry(viewport: Viewport, orbits: readonly OrbitConfig[]): RingGeometry {
  const ordered = sortOrbits(orbits);
  const shortSide = Math.min(finiteOrZero(viewport.width), finiteOrZero(viewport.height));
  const outer = shortSide / 2 - LAYOUT_PADDING - PLANET_MAX_SIZE / 2;
  const hubRadius = Math.min(HUB_RADIUS, Math.max(0, outer * HUB_SHARE_OF_OUTER));
  const band = Math.max(0, outer - hubRadius);
  const radii = Object.fromEntries(
    ordered.map((orbit, rank) => [orbit.id, hubRadius + (band * (rank + 1)) / ordered.length] as const),
  );
  return { hubRadius, radii };
}

export function computeOrbitRadii(viewport: Viewport, orbits: readonly OrbitConfig[]): Record<string, number> {
  return computeRingGeometry(viewport, orbits).radii;
}

/** Minimum slot gap per orbit for a viewport. Depends only on the viewport and the orbit ring. */
export function computeOrbitGaps(viewport: Viewport, orbits: readonly OrbitConfig[]): Record<string, number> {
  const { radii } = computeRingGeometry(viewport, orbits);
  return Object.fromEntries(
    orbits.map((orbit) => [orbit.id, minSlotGap(radii[orbit.id] ?? 0)] as const),
  );
}

/** Visible placed planets, for drawing and hit testing. Hidden planets keep reserved slots but are not placed. */
function placedFrom(
  assignment: SlotAssignment,
  planets: readonly EnginePlanet[],
): PlacedPlanet[] {
  const byId = new Map(planets.map((planet) => [planet.id, planet]));
  return Object.entries(assignment.slots)
    .flatMap(([id, entry]) => {
      const planet = byId.get(id);
      if (planet === undefined || planet.hidden) return [];
      return [{ id, orbitId: entry.orbitId, slot: entry.slot, size: planetSize(planet.weight) }];
    })
    .sort((a, b) => a.slot - b.slot || compareIds(a.id, b.id));
}

/**
 * Geometry plus slot placement for a planet list. Pass the previous assignment to keep
 * existing planets where they are; without it, every planet is placed from scratch.
 */
export function layoutPlanets(
  viewport: Viewport,
  orbits: readonly OrbitConfig[],
  planets: readonly EnginePlanet[],
  previous: SlotAssignment | null = null,
): LayoutResult {
  const { hubRadius, radii } = computeRingGeometry(viewport, orbits);
  const gaps = computeOrbitGaps(viewport, orbits);
  const assignment = assignSlots(planets, previous, pinsOf(planets), gaps);
  return {
    hubRadius,
    radii,
    assignment,
    placed: placedFrom(assignment, planets),
    overflowIds: [...assignment.overflowIds],
  };
}
