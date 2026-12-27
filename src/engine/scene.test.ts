import { describe, expect, it } from 'vitest';
import { buildScene } from './scene';
import { createEngineState, setHover, step } from './orbit';
import { SLOT_ANGLE, SLOT_COUNT } from './layout';
import { TAU, normalizeAngle } from './math';
import { makeOrbits, makePlanet, makePlanets, makeViewport } from './fixtures';
import type { EngineState } from './types';

function stateWith(planets = makePlanets(6), viewport = makeViewport()): EngineState {
  return createEngineState({ orbits: makeOrbits(), planets, viewport });
}

describe('buildScene', () => {
  it('centres the hub and reports the viewport and monitor', () => {
    const scene = buildScene(stateWith(), makeViewport({ width: 1000, height: 600, monitorId: 'primary' }), {
      focusedId: null,
    });
    expect(scene.hub.x).toBe(500);
    expect(scene.hub.y).toBe(300);
    expect(scene.hub.radius).toBeGreaterThan(0);
    expect(scene.width).toBe(1000);
    expect(scene.height).toBe(600);
    expect(scene.monitorId).toBe('primary');
  });

  it('places each planet on its orbit radius at its normalized angle', () => {
    const state = stateWith([makePlanet('a', 'projects', { pinnedSlot: 0 })]);
    const scene = buildScene(state, makeViewport(), { focusedId: null });
    const orbit = scene.orbits.find((o) => o.id === 'projects');
    const planet = scene.planets[0];
    if (!orbit || !planet) throw new Error('missing scene data');
    const expectedAngle = normalizeAngle(0 * SLOT_ANGLE + (state.phases.projects ?? 0));
    expect(planet.angle).toBeCloseTo(expectedAngle, 10);
    expect(Math.hypot(planet.x - scene.hub.x, planet.y - scene.hub.y)).toBeCloseTo(orbit.radius, 6);
  });

  it('applies orbit phase to every planet angle after stepping', () => {
    const stepped = step(stateWith([makePlanet('a', 'now', { pinnedSlot: 5 })]), 1);
    const scene = buildScene(stepped, makeViewport(), { focusedId: null });
    const planet = scene.planets[0];
    if (!planet) throw new Error('missing planet');
    expect(planet.angle).toBeCloseTo(normalizeAngle(5 * SLOT_ANGLE + (stepped.phases.now ?? 0)), 10);
    expect(planet.angle).toBeGreaterThanOrEqual(0);
    expect(planet.angle).toBeLessThan(TAU);
  });

  it('marks the focused planet as focus', () => {
    const scene = buildScene(stateWith(), makeViewport(), { focusedId: 'p1' });
    expect(scene.planets.find((p) => p.id === 'p1')?.state).toBe('focus');
  });

  it('marks the hovered planet as hover and urgent planets as urgent', () => {
    const state = setHover(stateWith([makePlanet('h', 'now'), makePlanet('u', 'projects', { urgency: 'now' })]), 'h');
    const scene = buildScene(state, makeViewport(), { focusedId: null });
    expect(scene.planets.find((p) => p.id === 'h')?.state).toBe('hover');
    expect(scene.planets.find((p) => p.id === 'u')?.state).toBe('urgent');
  });

  it('gives focus priority over hover and hover priority over urgency', () => {
    const state = setHover(stateWith([makePlanet('x', 'now', { urgency: 'now' })]), 'x');
    expect(buildScene(state, makeViewport(), { focusedId: 'x' }).planets[0]?.state).toBe('focus');
    expect(buildScene(state, makeViewport(), { focusedId: null }).planets[0]?.state).toBe('hover');
  });

  it('leaves hidden planets out of the scene', () => {
    const state = stateWith([makePlanet('shown', 'now'), makePlanet('hidden', 'now', { hidden: true })]);
    expect(buildScene(state, makeViewport(), { focusedId: null }).planets.map((p) => p.id)).toEqual(['shown']);
  });

  it('reports planets that did not fit as overflow', () => {
    const tiny = makeViewport({ width: 220, height: 220 });
    const state = stateWith(makePlanets(40, ['projects']), tiny);
    const scene = buildScene(state, tiny, { focusedId: null });
    expect(scene.overflowIds.length).toBeGreaterThan(0);
    expect(scene.planets.length + scene.overflowIds.length).toBe(40);
  });

  it('orders planets by ring, then slot, then id', () => {
    const state = stateWith([
      makePlanet('a', 'now', { pinnedSlot: 20 }),
      makePlanet('b', 'now', { pinnedSlot: 3 }),
      makePlanet('c', 'now', { pinnedSlot: 40 }),
      makePlanet('z', 'projects', { pinnedSlot: 0 }),
    ]);
    const ids = buildScene(state, makeViewport(), { focusedId: null }).planets.map((p) => p.id);
    expect(ids).toEqual(['b', 'a', 'c', 'z']);
    expect(SLOT_COUNT).toBe(72);
  });

  it('is pure: same input yields the same scene and the state is not mutated', () => {
    const state = stateWith();
    const snapshot = structuredClone(state);
    const first = buildScene(state, makeViewport(), { focusedId: 'p2' });
    const second = buildScene(state, makeViewport(), { focusedId: 'p2' });
    expect(first).toEqual(second);
    expect(state).toEqual(snapshot);
  });
});

describe('buildScene orbit ordering', () => {
  it('breaks ring ties by orbit id so output is deterministic', () => {
    const orbits = [
      { id: 'beta', ringIndex: 0, secondsPerRevolution: 60, direction: 1 as const },
      { id: 'alpha', ringIndex: 0, secondsPerRevolution: 60, direction: 1 as const },
    ];
    const state = createEngineState({
      orbits,
      planets: [makePlanet('x', 'beta'), makePlanet('y', 'alpha')],
      viewport: makeViewport(),
    });
    const scene = buildScene(state, makeViewport(), { focusedId: null });
    expect(scene.orbits.map((o) => o.id)).toEqual(['alpha', 'beta']);
  });
});
