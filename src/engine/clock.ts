// Clock-positioned orbit math (pure TS, no DOM, no Date.now()).
import { planetSize } from './layout';
import { TAU, normalizeAngle } from './math';
import type {
  EnginePlanet,
  OrbitConfig,
  PlanetVisualState,
  SceneClockArc,
  SceneClockMarker,
  ScenePlanet,
} from './types';

export const MS_PER_MINUTE = 60_000;
export const MS_PER_HOUR = 3_600_000;
export const MS_PER_DAY = 86_400_000;

export const DEFAULT_WINDOW_START_HOUR = 6;
export const DEFAULT_WINDOW_END_HOUR = 24;

const LANE_GAP_PX = 6;
const ARC_LANE_STEP_PX = 8;
const MAX_LANES = 12;

/** Under reduced motion, quantize the wall-clock timestamp down to the minute. */
export function quantizeClockMs(clockMs: number, reducedMotion: boolean): number {
  if (!reducedMotion) return clockMs;
  return Math.floor(clockMs / MS_PER_MINUTE) * MS_PER_MINUTE;
}

/**
 * Maps a Unix epoch ms timestamp to an angle in [0, TAU), with 00:00 at the top (-PI/2)
 * and 24h spanning 360 degrees. Times outside [windowStartHour, windowEndHour] clamp to the window.
 */
export function clockAngleForMs(
  epochMs: number,
  tzOffsetMinutes = 0,
  windowStartHour = DEFAULT_WINDOW_START_HOUR,
  windowEndHour = DEFAULT_WINDOW_END_HOUR,
): number {
  const localMs = epochMs + tzOffsetMinutes * MS_PER_MINUTE;
  const msOfDay = ((localMs % MS_PER_DAY) + MS_PER_DAY) % MS_PER_DAY;
  const rawHour = msOfDay / MS_PER_HOUR;
  const start = Math.min(Math.max(windowStartHour, 0), 24);
  const end = Math.min(Math.max(windowEndHour, start), 24);
  const clampedHour = Math.min(Math.max(rawHour, start), end);
  return normalizeAngle(-Math.PI / 2 + (clampedHour / 24) * TAU);
}

export function isClockOrbit(orbit: OrbitConfig | undefined): boolean {
  return orbit?.positioning === 'clock';
}

export function isArcsOnlyClockOrbit(orbit: OrbitConfig | undefined): boolean {
  return orbit?.positioning === 'clock' && orbit.arcsOnly === true;
}

export function isTimedClockPlanet(
  planet: EnginePlanet,
  orbitsById: ReadonlyMap<string, OrbitConfig>,
): boolean {
  return (
    isClockOrbit(orbitsById.get(planet.orbitId)) &&
    typeof planet.startsAt === 'number' &&
    Number.isFinite(planet.startsAt)
  );
}

function laneOffset(lane: number, stepPx: number): number {
  if (lane === 0) return 0;
  const ring = Math.ceil(lane / 2);
  return lane % 2 === 1 ? ring * stepPx : -ring * stepPx;
}

interface PlacedPoint {
  readonly x: number;
  readonly y: number;
  readonly size: number;
}

function overlapsAny(x: number, y: number, size: number, placed: readonly PlacedPoint[]): boolean {
  for (let i = 0; i < placed.length; i += 1) {
    const other = placed[i]!;
    const minDist = (size + other.size) / 2 + LANE_GAP_PX;
    const dx = x - other.x;
    const dy = y - other.y;
    if (dx * dx + dy * dy < minDist * minDist) return true;
  }
  return false;
}

export interface ClockPlacementInput {
  readonly orbit: OrbitConfig;
  readonly radius: number;
  readonly hubRadius: number;
  readonly centerX: number;
  readonly centerY: number;
  readonly planets: readonly EnginePlanet[];
  readonly tzOffsetMinutes: number;
  readonly clockMs: number;
  readonly reducedMotion: boolean;
  readonly visualState: (planet: EnginePlanet) => PlanetVisualState;
  readonly presenceOf: (planetId: string) => number;
}

export interface ClockPlacementOutput {
  readonly planets: readonly ScenePlanet[];
  readonly arcs: readonly SceneClockArc[];
  readonly marker: SceneClockMarker;
}

function compareIds(a: string, b: string): number {
  if (a < b) return -1;
  return a > b ? 1 : 0;
}

/** Places timed planets on a clock orbit into non-overlapping radial lanes, plus duration arcs and now marker. */
export function placeClockOrbit(input: ClockPlacementInput): ClockPlacementOutput {
  const { orbit, radius, hubRadius, centerX, centerY, tzOffsetMinutes, reducedMotion } = input;
  const startH = orbit.windowStartHour ?? DEFAULT_WINDOW_START_HOUR;
  const endH = orbit.windowEndHour ?? DEFAULT_WINDOW_END_HOUR;

  const timed: EnginePlanet[] = [];
  for (let i = 0; i < input.planets.length; i += 1) {
    const p = input.planets[i]!;
    if (!p.hidden && p.orbitId === orbit.id && typeof p.startsAt === 'number' && Number.isFinite(p.startsAt)) {
      timed.push(p);
    }
  }
  timed.sort((a, b) => (a.startsAt ?? 0) - (b.startsAt ?? 0) || compareIds(a.id, b.id));

  const nowMs = quantizeClockMs(input.clockMs, reducedMotion);
  const marker: SceneClockMarker = {
    orbitId: orbit.id,
    radius,
    angle: clockAngleForMs(nowMs, tzOffsetMinutes, startH, endH),
  };

  if (orbit.arcsOnly === true) {
    return {
      planets: [],
      arcs: placeArcsOnly(timed, orbit.id, radius, hubRadius, tzOffsetMinutes, startH, endH),
      marker,
    };
  }

  const placedPoints: PlacedPoint[] = [];
  const scenePlanets: ScenePlanet[] = [];
  const arcs: SceneClockArc[] = [];

  for (let index = 0; index < timed.length; index += 1) {
    const planet = timed[index]!;
    const startsAt = planet.startsAt!;
    const size = planetSize(planet.weight);
    const angle = clockAngleForMs(startsAt, tzOffsetMinutes, startH, endH);
    const cos = Math.cos(angle);
    const sin = Math.sin(angle);
    const stepPx = size + LANE_GAP_PX;
    const minRadius = hubRadius + size / 2 + LANE_GAP_PX;

    let chosenRadius = radius;
    let chosenX = centerX + radius * cos;
    let chosenY = centerY + radius * sin;

    for (let lane = 0; lane < MAX_LANES; lane += 1) {
      const candidateR = Math.max(minRadius, radius + laneOffset(lane, stepPx));
      const candidateX = centerX + candidateR * cos;
      const candidateY = centerY + candidateR * sin;
      if (!overlapsAny(candidateX, candidateY, size, placedPoints)) {
        chosenRadius = candidateR;
        chosenX = candidateX;
        chosenY = candidateY;
        break;
      }
    }

    placedPoints.push({ x: chosenX, y: chosenY, size });
    const presence = input.presenceOf(planet.id);
    scenePlanets.push({
      id: planet.id,
      orbitId: orbit.id,
      slot: index,
      x: chosenX,
      y: chosenY,
      size,
      angle,
      state: input.visualState(planet),
      presence,
    });

    if (typeof planet.endsAt === 'number' && Number.isFinite(planet.endsAt) && planet.endsAt > startsAt) {
      const endAngle = clockAngleForMs(planet.endsAt, tzOffsetMinutes, startH, endH);
      arcs.push({
        planetId: planet.id,
        orbitId: orbit.id,
        radius: chosenRadius,
        startAngle: angle,
        endAngle,
        presence,
      });
    }
  }

  return { planets: scenePlanets, arcs, marker };
}

function placeArcsOnly(
  timed: readonly EnginePlanet[],
  orbitId: string,
  radius: number,
  hubRadius: number,
  tzOffsetMinutes: number,
  startH: number,
  endH: number,
): SceneClockArc[] {
  const laneEnds: number[] = [];
  const arcs: SceneClockArc[] = [];
  const minRadius = hubRadius + LANE_GAP_PX;
  for (let i = 0; i < timed.length; i += 1) {
    const planet = timed[i]!;
    const startsAt = planet.startsAt!;
    if (typeof planet.endsAt !== 'number' || !Number.isFinite(planet.endsAt) || planet.endsAt <= startsAt) {
      continue;
    }
    let lane = laneEnds.findIndex((endMs) => endMs <= startsAt);
    if (lane === -1) lane = laneEnds.length;
    laneEnds[lane] = planet.endsAt;
    const arcRadius = Math.max(minRadius, radius + laneOffset(lane, ARC_LANE_STEP_PX));
    arcs.push({
      planetId: planet.id,
      orbitId,
      radius: arcRadius,
      startAngle: clockAngleForMs(startsAt, tzOffsetMinutes, startH, endH),
      endAngle: clockAngleForMs(planet.endsAt, tzOffsetMinutes, startH, endH),
      presence: 1,
    });
  }
  return arcs;
}
