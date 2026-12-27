// Scene building: turns engine state, a viewport and interaction into drawable positions. Pure.
import { isClockOrbit, placeClockOrbit } from './clock';
import { SLOT_ANGLE, computeRingGeometry, planetSize } from './layout';
import { normalizeAngle } from './math';
import { EASINGS } from './motion';
import type {
  EnginePlanet,
  EngineState,
  Interaction,
  OrbitConfig,
  PlanetVisualState,
  Scene,
  SceneClockArc,
  SceneClockMarker,
  SceneOrbit,
  ScenePlanet,
  Viewport,
} from './types';

function compareIds(a: string, b: string): number {
  if (a < b) return -1;
  return a > b ? 1 : 0;
}

/** Visual state priority: focus, then hover, then urgent, then idle. */
function visualStateOf(planet: EnginePlanet, state: EngineState, interaction: Interaction): PlanetVisualState {
  if (interaction.focusedId === planet.id) return 'focus';
  if (state.hoverId === planet.id) return 'hover';
  if (planet.urgency === 'now') return 'urgent';
  return 'idle';
}

function sceneOrbits(orbits: readonly OrbitConfig[], radii: Readonly<Record<string, number>>): SceneOrbit[] {
  return [...orbits]
    .sort((a, b) => a.ringIndex - b.ringIndex || compareIds(a.id, b.id))
    .map((orbit) => ({
      id: orbit.id,
      ringIndex: orbit.ringIndex,
      radius: radii[orbit.id] ?? 0,
      positioning: orbit.positioning ?? 'slots',
    }));
}

function ringOrderOf(orbits: readonly SceneOrbit[]): Map<string, number> {
  return new Map(orbits.map((orbit) => [orbit.id, orbit.ringIndex]));
}

function easedPresence(value: number, target: 0 | 1): number {
  if (value <= 0) return 0;
  if (value >= 1) return 1;
  return target === 1 ? EASINGS.decelerate(value) : EASINGS.accelerate(value);
}

function presenceOf(state: EngineState, id: string): number {
  const p = state.presence[id];
  return p === undefined ? 1 : easedPresence(p.value, p.target);
}

/** Positions the stored slot assignment and any exiting planets on the current rings. */
function placedSlotPlanets(
  state: EngineState,
  radii: Readonly<Record<string, number>>,
  hubRadius: number,
  interaction: Interaction,
  centerX: number,
  centerY: number,
): ScenePlanet[] {
  const planetsById = new Map(state.planets.map((planet) => [planet.id, planet]));
  const result: ScenePlanet[] = [];
  for (const [id, entry] of Object.entries(state.assignment.slots)) {
    const source = planetsById.get(id);
    if (source === undefined || source.hidden) continue;
    const radius = radii[entry.orbitId] ?? 0;
    const angle = normalizeAngle(entry.slot * SLOT_ANGLE + (state.phases[entry.orbitId] ?? 0));
    result.push({
      id,
      orbitId: entry.orbitId,
      slot: entry.slot,
      x: centerX + radius * Math.cos(angle),
      y: centerY + radius * Math.sin(angle),
      size: planetSize(source.weight),
      angle,
      state: visualStateOf(source, state, interaction),
      presence: presenceOf(state, id),
    });
  }
  for (const [id, entry] of Object.entries(state.presence)) {
    if (entry.target !== 0 || entry.value <= 0 || entry.exiting === undefined) continue;
    const { orbitId, slot, weight } = entry.exiting;
    const radius = radii[orbitId] ?? hubRadius;
    const angle = normalizeAngle(slot * SLOT_ANGLE + (state.phases[orbitId] ?? 0));
    result.push({
      id,
      orbitId,
      slot,
      x: centerX + radius * Math.cos(angle),
      y: centerY + radius * Math.sin(angle),
      size: planetSize(weight),
      angle,
      state: 'idle',
      presence: easedPresence(entry.value, 0),
      exiting: true,
    });
  }
  return result;
}

/** Builds the drawable scene from slot assignments and clock orbits. Output order is ring, then slot, then id. */
export function buildScene(state: EngineState, viewport: Viewport, interaction: Interaction): Scene {
  const geometry = computeRingGeometry(viewport, state.orbits);
  const orbits = sceneOrbits(state.orbits, geometry.radii);
  const ringOf = ringOrderOf(orbits);
  const centerX = viewport.width / 2;
  const centerY = viewport.height / 2;
  const planets = placedSlotPlanets(state, geometry.radii, geometry.hubRadius, interaction, centerX, centerY);
  const clockMarkers: SceneClockMarker[] = [];
  const clockArcs: SceneClockArc[] = [];
  const tzOffsetMinutes = state.clockTzOffsetMinutes ?? 0;

  for (const orbit of state.orbits) {
    if (!isClockOrbit(orbit)) continue;
    const radius = geometry.radii[orbit.id] ?? 0;
    const placed = placeClockOrbit({
      orbit,
      radius,
      hubRadius: geometry.hubRadius,
      centerX,
      centerY,
      planets: state.planets,
      tzOffsetMinutes,
      clockMs: state.clockMs,
      reducedMotion: state.reducedMotion,
      visualState: (planet) => visualStateOf(planet, state, interaction),
      presenceOf: (id) => presenceOf(state, id),
    });
    planets.push(...placed.planets);
    clockArcs.push(...placed.arcs);
    clockMarkers.push(placed.marker);
  }

  planets.sort(
    (a, b) =>
      (ringOf.get(a.orbitId) ?? 0) - (ringOf.get(b.orbitId) ?? 0) || a.slot - b.slot || compareIds(a.id, b.id),
  );

  return {
    monitorId: viewport.monitorId,
    width: viewport.width,
    height: viewport.height,
    hub: { x: centerX, y: centerY, radius: geometry.hubRadius },
    orbits,
    planets,
    overflowIds: [...state.assignment.overflowIds],
    clockMarkers,
    clockArcs,
  };
}
