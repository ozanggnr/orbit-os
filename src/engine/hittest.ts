// Point-to-planet and clock-arc hit testing. Topmost wins: the largest planet, then the smaller id.
import { MIN_HIT_SIZE } from './layout';
import { normalizeAngle } from './math';
import type { Scene, SceneClockArc, ScenePlanet } from './types';

const DEFAULT_ARC_TOLERANCE_PX = 10;

function hitRadius(planet: ScenePlanet): number {
  return Math.max(planet.size, MIN_HIT_SIZE) / 2;
}

function containsPoint(planet: ScenePlanet, x: number, y: number): boolean {
  const dx = x - planet.x;
  const dy = y - planet.y;
  const radius = hitRadius(planet);
  return dx * dx + dy * dy <= radius * radius;
}

function isOnTop(candidate: ScenePlanet, current: ScenePlanet): boolean {
  if (candidate.size !== current.size) return candidate.size > current.size;
  return candidate.id < current.id;
}

/** Returns the id of the planet under (x, y) in scene coordinates, or null. */
export function hitTest(scene: Scene, x: number, y: number): string | null {
  let best: ScenePlanet | null = null;
  for (const planet of scene.planets) {
    if (planet.exiting === true || !containsPoint(planet, x, y)) continue;
    if (best === null || isOnTop(planet, best)) best = planet;
  }
  return best?.id ?? null;
}

function angleInSpan(angle: number, start: number, end: number): boolean {
  const a = normalizeAngle(angle);
  const s = normalizeAngle(start);
  const e = normalizeAngle(end);
  return s <= e ? a >= s && a <= e : a >= s || a <= e;
}

/** Returns the clock event arc under (x, y) within `tolerancePx` of its radius, or null. */
export function hitTestClockArc(
  scene: Scene,
  x: number,
  y: number,
  tolerancePx = DEFAULT_ARC_TOLERANCE_PX,
): SceneClockArc | null {
  if (scene.clockArcs.length === 0) return null;
  const dx = x - scene.hub.x;
  const dy = y - scene.hub.y;
  const dist = Math.hypot(dx, dy);
  const angle = Math.atan2(dy, dx);
  let best: SceneClockArc | null = null;
  let bestDelta = Number.POSITIVE_INFINITY;
  for (const arc of scene.clockArcs) {
    if (arc.radius <= 0 || arc.presence <= 0) continue;
    const radialDelta = Math.abs(dist - arc.radius);
    if (radialDelta > tolerancePx) continue;
    if (!angleInSpan(angle, arc.startAngle, arc.endAngle)) continue;
    if (radialDelta < bestDelta || (radialDelta === bestDelta && best !== null && arc.planetId < best.planetId)) {
      best = arc;
      bestDelta = radialDelta;
    }
  }
  return best;
}
