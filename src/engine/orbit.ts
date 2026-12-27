// Orbit simulation: deterministic step(state, dt) and state helpers. Pure: no clock, no randomness.
import { DURATIONS_MS } from '../shared/motion';
import { isArcsOnlyClockOrbit, isClockOrbit, isTimedClockPlanet } from './clock';
import { computeOrbitGaps } from './layout';
import { TAU, clamp01, clampDt, normalizeAngle } from './math';
import { assignSlots, pinsOf } from './slots';
import type { EnginePlanet, EngineState, OrbitConfig, PresenceEntry, SlotAssignment, Viewport } from './types';

/** Speed multiplier for an orbit that holds a visible planet with urgency `now`. */
export const URGENT_SPEED_FACTOR = 1.5;

/** Enter/exit duration driven by the shared `slow` motion token (320ms). */
export const PRESENCE_DURATION_SECONDS = DURATIONS_MS.slow / 1000;

export interface EngineStateInput {
  readonly orbits: readonly OrbitConfig[];
  readonly planets: readonly EnginePlanet[];
  /** Slot assignment is computed for this viewport. Call updateLayout when it changes. */
  readonly viewport: Viewport;
  readonly reducedMotion?: boolean;
  /** Injected wall-clock epoch ms (never Date.now()) for clock-positioned orbits. */
  readonly clockMs?: number;
  /** Injected local timezone offset in minutes east of UTC (default 0). */
  readonly clockTzOffsetMinutes?: number;
}

function slotPlanetsOf(
  planets: readonly EnginePlanet[],
  orbits: readonly OrbitConfig[],
): readonly EnginePlanet[] {
  const orbitsById = new Map(orbits.map((orbit) => [orbit.id, orbit]));
  return planets.filter((planet) => {
    const orbit = orbitsById.get(planet.orbitId);
    if (isArcsOnlyClockOrbit(orbit)) return false;
    return !isTimedClockPlanet(planet, orbitsById);
  });
}

function initialPresence(
  planets: readonly EnginePlanet[],
  orbits: readonly OrbitConfig[],
  assignment: SlotAssignment,
): Record<string, PresenceEntry> {
  const orbitsById = new Map(orbits.map((orbit) => [orbit.id, orbit]));
  const presence: Record<string, PresenceEntry> = {};
  for (const planet of planets) {
    if (planet.hidden || isArcsOnlyClockOrbit(orbitsById.get(planet.orbitId))) continue;
    if (Object.hasOwn(assignment.slots, planet.id) || isTimedClockPlanet(planet, orbitsById)) {
      presence[planet.id] = { value: 1, target: 1 };
    }
  }
  return presence;
}

function reconcilePresence(
  previous: EngineState,
  nextPlanets: readonly EnginePlanet[],
  nextOrbits: readonly OrbitConfig[],
  nextAssignment: SlotAssignment,
): Record<string, PresenceEntry> {
  const orbitsById = new Map(nextOrbits.map((orbit) => [orbit.id, orbit]));
  const next: Record<string, PresenceEntry> = {};
  const visibleNext = new Set<string>();
  for (const planet of nextPlanets) {
    if (planet.hidden || isArcsOnlyClockOrbit(orbitsById.get(planet.orbitId))) continue;
    if (!Object.hasOwn(nextAssignment.slots, planet.id) && !isTimedClockPlanet(planet, orbitsById)) continue;
    visibleNext.add(planet.id);
    const prev = previous.presence[planet.id];
    const value = prev !== undefined ? prev.value : previous.reducedMotion ? 1 : 0;
    next[planet.id] = { value, target: 1 };
  }
  if (previous.reducedMotion) return next;
  const prevById = new Map(previous.planets.map((p) => [p.id, p]));
  for (const [id, entry] of Object.entries(previous.presence)) {
    if (visibleNext.has(id) || entry.value <= 0) continue;
    const prevSlot = previous.assignment.slots[id];
    const prevPlanet = prevById.get(id);
    const exiting =
      entry.exiting ??
      (prevSlot !== undefined && prevPlanet !== undefined
        ? { orbitId: prevSlot.orbitId, slot: prevSlot.slot, weight: prevPlanet.weight, urgency: prevPlanet.urgency }
        : undefined);
    if (exiting !== undefined) {
      next[id] = { value: entry.value, target: 0, exiting };
    }
  }
  return next;
}

export function hasActiveTransitions(state: EngineState): boolean {
  for (const entry of Object.values(state.presence)) {
    if (entry.value !== entry.target) return true;
  }
  return false;
}

export function createEngineState(input: EngineStateInput): EngineState {
  const phases: Record<string, number> = {};
  for (const orbit of input.orbits) {
    phases[orbit.id] = 0;
  }
  const gaps = computeOrbitGaps(input.viewport, input.orbits);
  const slotPlanets = slotPlanetsOf(input.planets, input.orbits);
  const assignment = assignSlots(slotPlanets, null, pinsOf(slotPlanets), gaps);
  return {
    time: 0,
    clockMs: input.clockMs ?? 0,
    ...(input.clockTzOffsetMinutes !== undefined ? { clockTzOffsetMinutes: input.clockTzOffsetMinutes } : {}),
    orbits: input.orbits,
    planets: input.planets,
    assignment,
    phases,
    presence: initialPresence(input.planets, input.orbits, assignment),
    hoverId: null,
    reducedMotion: input.reducedMotion ?? false,
  };
}

/**
 * Recomputes the slot assignment for a viewport, planet list, and optional new orbit set.
 * Planets already placed keep their slot. Call on viewport or planet-list change only.
 */
export function updateLayout(
  state: EngineState,
  viewport: Viewport,
  planets: readonly EnginePlanet[] = state.planets,
  orbits: readonly OrbitConfig[] = state.orbits,
): EngineState {
  const gaps = computeOrbitGaps(viewport, orbits);
  const slotPlanets = slotPlanetsOf(planets, orbits);
  const assignment = assignSlots(slotPlanets, state.assignment, pinsOf(slotPlanets), gaps);
  const phases: Record<string, number> = {};
  for (const orbit of orbits) {
    phases[orbit.id] = isClockOrbit(orbit) ? 0 : (state.phases[orbit.id] ?? 0);
  }
  return {
    ...state,
    orbits,
    planets,
    assignment,
    phases,
    presence: reconcilePresence(state, planets, orbits, assignment),
  };
}

export function setClockMs(state: EngineState, clockMs: number, tzOffsetMinutes?: number): EngineState {
  return {
    ...state,
    clockMs,
    ...(tzOffsetMinutes !== undefined ? { clockTzOffsetMinutes: tzOffsetMinutes } : {}),
  };
}

export function setHover(state: EngineState, planetId: string | null): EngineState {
  return { ...state, hoverId: planetId };
}

export function setReducedMotion(state: EngineState, reducedMotion: boolean): EngineState {
  if (!reducedMotion || !hasActiveTransitions(state)) return { ...state, reducedMotion };
  return { ...state, reducedMotion, presence: settlePresence(state.presence) };
}

function settlePresence(current: Readonly<Record<string, PresenceEntry>>): Record<string, PresenceEntry> {
  const settled: Record<string, PresenceEntry> = {};
  for (const [id, entry] of Object.entries(current)) {
    if (entry.target === 1) settled[id] = { value: 1, target: 1 };
  }
  return settled;
}

function stepPresence(
  current: Readonly<Record<string, PresenceEntry>>,
  seconds: number,
): Readonly<Record<string, PresenceEntry>> {
  const delta = seconds / PRESENCE_DURATION_SECONDS;
  let changed = false;
  for (const entry of Object.values(current)) {
    if (entry.value !== entry.target) {
      changed = true;
      break;
    }
  }
  if (!changed) return current;
  const next: Record<string, PresenceEntry> = {};
  for (const [id, entry] of Object.entries(current)) {
    if (entry.value === entry.target) {
      if (entry.target === 1) next[id] = entry;
      continue;
    }
    const value = entry.target === 1 ? clamp01(entry.value + delta) : clamp01(entry.value - delta);
    if (entry.target === 0 && value <= 0) continue;
    next[id] = entry.exiting !== undefined ? { value, target: entry.target, exiting: entry.exiting } : { value, target: entry.target };
  }
  return next;
}

function orbitOfPlanet(planets: readonly EnginePlanet[], planetId: string | null): string | undefined {
  if (planetId === null) return undefined;
  return planets.find((planet) => planet.id === planetId)?.orbitId;
}

function speedFactorFor(planets: readonly EnginePlanet[], orbitId: string): number {
  const urgent = planets.some(
    (planet) => planet.orbitId === orbitId && !planet.hidden && planet.urgency === 'now',
  );
  return urgent ? URGENT_SPEED_FACTOR : 1;
}

function advancePhase(phase: number, orbit: OrbitConfig, speedFactor: number, seconds: number): number {
  if (isClockOrbit(orbit) || !(orbit.secondsPerRevolution > 0)) return normalizeAngle(phase);
  const radiansPerSecond = (TAU / orbit.secondsPerRevolution) * orbit.direction * speedFactor;
  return normalizeAngle(phase + radiansPerSecond * seconds);
}

/**
 * Advances the simulation by `dt` seconds (clamped to MAX_DT_SECONDS). Orbits whose
 * planet is hovered pause; under reduced motion no orbit moves, but time still advances.
 */
export function step(state: EngineState, dt: number): EngineState {
  const seconds = clampDt(dt);
  const time = state.time + seconds;
  const clockMs = state.clockMs + seconds * 1000;
  if (seconds === 0) return { ...state, time };
  if (state.reducedMotion) {
    const presence = hasActiveTransitions(state) ? settlePresence(state.presence) : state.presence;
    return { ...state, time, clockMs, presence };
  }

  const pausedOrbitId = orbitOfPlanet(state.planets, state.hoverId);
  const phases: Record<string, number> = {};
  for (const orbit of state.orbits) {
    const current = state.phases[orbit.id] ?? 0;
    phases[orbit.id] =
      orbit.id === pausedOrbitId || isClockOrbit(orbit)
        ? normalizeAngle(current)
        : advancePhase(current, orbit, speedFactorFor(state.planets, orbit.id), seconds);
  }
  const presence = stepPresence(state.presence, seconds);
  return { ...state, time, clockMs, phases, presence };
}
