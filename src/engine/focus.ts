// Keyboard focus model (the project plan §1.6). Left/Right move along the focused orbit with wrap;
// Up moves to the next inner orbit, Down to the next outer orbit; hidden planets are not in the scene.
import { SLOT_COUNT } from './layout';
import { circularDistance } from './math';
import type { Scene, ScenePlanet } from './types';

export type FocusKey = 'ArrowLeft' | 'ArrowRight' | 'ArrowUp' | 'ArrowDown';

/** Where focus was, kept so it can be restored after the planet list changes. */
export interface FocusAnchor {
  readonly id: string;
  readonly orbitId: string;
  readonly slot: number;
}

function compareIds(a: string, b: string): number {
  if (a < b) return -1;
  return a > b ? 1 : 0;
}

function ringIndexOf(scene: Scene, orbitId: string): number {
  return scene.orbits.find((orbit) => orbit.id === orbitId)?.ringIndex ?? 0;
}

/** All interactive planets ordered by ring, then slot, then id. */
function focusOrder(scene: Scene): ScenePlanet[] {
  return scene.planets
    .filter((planet) => planet.exiting !== true)
    .sort(
      (a, b) =>
        ringIndexOf(scene, a.orbitId) - ringIndexOf(scene, b.orbitId) ||
        a.slot - b.slot ||
        compareIds(a.id, b.id),
    );
}

function firstFocusable(scene: Scene): string | null {
  return focusOrder(scene)[0]?.id ?? null;
}

function planetsOnOrbit(scene: Scene, orbitId: string): ScenePlanet[] {
  return focusOrder(scene).filter((planet) => planet.orbitId === orbitId);
}

function stepAlongOrbit(scene: Scene, current: ScenePlanet, delta: 1 | -1): string {
  const ring = planetsOnOrbit(scene, current.orbitId);
  const index = ring.findIndex((planet) => planet.id === current.id);
  if (index < 0) return current.id;
  const next = ring[(index + delta + ring.length) % ring.length];
  return next?.id ?? current.id;
}

function isNearerToAngle(candidate: ScenePlanet, best: ScenePlanet, angle: number): boolean {
  const candidateDistance = circularDistance(candidate.angle, angle);
  const bestDistance = circularDistance(best.angle, angle);
  if (candidateDistance !== bestDistance) return candidateDistance < bestDistance;
  return candidate.slot < best.slot || (candidate.slot === best.slot && compareIds(candidate.id, best.id) < 0);
}

function nearestByAngle(candidates: readonly ScenePlanet[], angle: number): ScenePlanet | undefined {
  return candidates.reduce<ScenePlanet | undefined>(
    (best, candidate) => (best === undefined || isNearerToAngle(candidate, best, angle) ? candidate : best),
    undefined,
  );
}

function orbitIdsByRing(scene: Scene): string[] {
  return [...scene.orbits].sort((a, b) => a.ringIndex - b.ringIndex).map((orbit) => orbit.id);
}

/** Walks orbit by orbit in one direction, skipping empty orbits, and takes the nearest-angle planet. */
function orbitsInDirection(orbitIds: readonly string[], fromIndex: number, direction: 1 | -1): string[] {
  return direction === 1 ? orbitIds.slice(fromIndex + 1) : orbitIds.slice(0, fromIndex).reverse();
}

function stepAcrossOrbits(scene: Scene, current: ScenePlanet, direction: 1 | -1): string {
  const orbitIds = orbitIdsByRing(scene);
  const from = orbitIds.indexOf(current.orbitId);
  if (from < 0) return current.id;
  for (const orbitId of orbitsInDirection(orbitIds, from, direction)) {
    const nearest = nearestByAngle(planetsOnOrbit(scene, orbitId), current.angle);
    if (nearest !== undefined) return nearest.id;
  }
  return current.id;
}

/**
 * Returns the id focus moves to for a key press. With no valid focus, returns the first
 * planet by ring then slot. At the edge of the layout focus stays where it is.
 */
export function moveFocus(scene: Scene, focusedId: string | null, key: FocusKey): string | null {
  const current = scene.planets.find((planet) => planet.id === focusedId);
  if (current === undefined) return firstFocusable(scene);
  switch (key) {
    case 'ArrowRight':
      return stepAlongOrbit(scene, current, 1);
    case 'ArrowLeft':
      return stepAlongOrbit(scene, current, -1);
    case 'ArrowUp':
      return stepAcrossOrbits(scene, current, -1);
    case 'ArrowDown':
      return stepAcrossOrbits(scene, current, 1);
  }
}

function slotDistance(a: number, b: number): number {
  const steps = Math.abs(a - b);
  return Math.min(steps, SLOT_COUNT - steps);
}

/**
 * Keeps focus on the previous planet when it still exists. Otherwise moves to the planet on
 * the same orbit closest to its old slot, then to the first focusable planet.
 */
export function reconcileFocus(scene: Scene, previous: FocusAnchor | null): string | null {
  if (previous !== null && scene.planets.some((planet) => planet.id === previous.id && planet.exiting !== true)) return previous.id;
  if (previous !== null) {
    const sameOrbit = planetsOnOrbit(scene, previous.orbitId);
    const nearest = sameOrbit.reduce<ScenePlanet | undefined>((best, candidate) => {
      if (best === undefined) return candidate;
      return slotDistance(candidate.slot, previous.slot) < slotDistance(best.slot, previous.slot) ? candidate : best;
    }, undefined);
    if (nearest !== undefined) return nearest.id;
  }
  return firstFocusable(scene);
}
