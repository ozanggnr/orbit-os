import { describe, expect, it } from 'vitest';
import { MAX_DT_SECONDS, TAU } from './math';
import { createEngineState, setHover, setReducedMotion, step, updateLayout, URGENT_SPEED_FACTOR } from './orbit';
import { computeOrbitGaps } from './layout';
import { makeOrbits, makePlanet, makeViewport } from './fixtures';
import type { EngineState } from './types';

/** Every step uses the largest allowed dt; longer frames are clamped to it. */
const STEP = MAX_DT_SECONDS;

function baseState(overrides: Partial<EngineState> = {}): EngineState {
  return createEngineState({
    orbits: makeOrbits(),
    planets: [makePlanet('a', 'now'), makePlanet('b', 'projects'), makePlanet('c', 'tools')],
    viewport: makeViewport(),
    ...overrides,
  });
}

describe('createEngineState', () => {
  it('starts every orbit at phase zero with no hover and motion enabled', () => {
    const state = baseState();
    expect(state.time).toBe(0);
    expect(state.hoverId).toBeNull();
    expect(state.reducedMotion).toBe(false);
    expect(state.phases).toEqual({ now: 0, projects: 0, tools: 0 });
  });

  it('computes the slot assignment once, for every planet that is visible', () => {
    const state = baseState();
    expect(Object.keys(state.assignment.slots).sort()).toEqual(['a', 'b', 'c']);
  });
});

describe('updateLayout', () => {
  it('reassigns slots for a new planet list and keeps existing slots', () => {
    const state = baseState();
    const next = updateLayout(state, makeViewport(), [...state.planets, makePlanet('d', 'tools')]);
    expect(next.assignment.slots.a).toEqual(state.assignment.slots.a);
    expect(next.assignment.slots.d).toBeDefined();
  });

  it('keeps the previous assignment for planets that are still present when the viewport changes', () => {
    const state = baseState();
    const next = updateLayout(state, makeViewport({ width: 800, height: 600 }));
    for (const id of Object.keys(state.assignment.slots)) {
      expect(next.assignment.slots[id]?.slot).toBe(state.assignment.slots[id]?.slot);
    }
  });
});

describe('updateLayout with a waiting pin', () => {
  it('lands the pin when the viewport grows enough, and moves no other planet', () => {
    const small = makeViewport({ width: 400, height: 300 });
    const large = makeViewport({ width: 2560, height: 1440 });
    const smallGap = computeOrbitGaps(small, makeOrbits()).projects ?? 0;
    const largeGap = computeOrbitGaps(large, makeOrbits()).projects ?? 0;
    expect(largeGap).toBeLessThan(smallGap);
    const planets = [
      makePlanet('a', 'projects', { pinnedSlot: 0 }),
      makePlanet('b', 'projects', { pinnedSlot: largeGap }),
    ];

    const before = createEngineState({ orbits: makeOrbits(), planets, viewport: small });
    expect(before.assignment.slots.b?.slot).not.toBe(largeGap);
    const after = updateLayout(before, large);

    expect(after.assignment.slots.b?.slot).toBe(largeGap);
    expect(after.assignment.slots.a?.slot).toBe(0);
  });
});

describe('step', () => {
  it('advances each orbit by its speed and direction', () => {
    const next = step(baseState(), STEP);
    expect(next.phases.now).toBeCloseTo((TAU / 60) * STEP, 10);
    expect(next.phases.projects).toBeCloseTo(TAU - (TAU / 90) * STEP, 10);
    expect(next.phases.tools).toBeCloseTo((TAU / 120) * STEP, 10);
    expect(next.time).toBeCloseTo(STEP, 10);
  });

  it('clamps large steps to the maximum dt', () => {
    const state = baseState();
    expect(step(state, 10)).toEqual(step(state, MAX_DT_SECONDS));
  });

  it('ignores zero, negative and non-finite steps', () => {
    const state = baseState();
    for (const dt of [0, -1, Number.NaN]) {
      const next = step(state, dt);
      expect(next.phases).toEqual(state.phases);
      expect(next.time).toBe(state.time);
    }
  });

  it('is deterministic for the same input', () => {
    const state = baseState();
    expect(step(state, 0.016)).toEqual(step(state, 0.016));
  });

  it('keeps every phase normalized into [0, TAU)', () => {
    let state = baseState();
    for (let i = 0; i < 2000; i += 1) state = step(state, 0.05);
    for (const phase of Object.values(state.phases)) {
      expect(phase).toBeGreaterThanOrEqual(0);
      expect(phase).toBeLessThan(TAU);
    }
  });

  it('does not mutate the input state', () => {
    const state = baseState();
    const snapshot = structuredClone(state);
    step(state, STEP);
    expect(state).toEqual(snapshot);
  });

  it('leaves the slot assignment untouched (layout is never recomputed in step)', () => {
    const state = baseState();
    expect(step(state, STEP).assignment).toBe(state.assignment);
  });

  it('speeds up an orbit that holds a planet with urgency now', () => {
    const state = createEngineState({
      orbits: makeOrbits(),
      planets: [makePlanet('u', 'tools', { urgency: 'now' })],
      viewport: makeViewport(),
    });
    const next = step(state, STEP);
    expect(next.phases.tools).toBeCloseTo((TAU / 120) * URGENT_SPEED_FACTOR * STEP, 10);
  });

  it('ignores soon urgency and hidden urgent planets for speed', () => {
    const state = createEngineState({
      orbits: makeOrbits(),
      planets: [
        makePlanet('s', 'tools', { urgency: 'soon' }),
        makePlanet('h', 'now', { urgency: 'now', hidden: true }),
      ],
      viewport: makeViewport(),
    });
    const next = step(state, STEP);
    expect(next.phases.tools).toBeCloseTo((TAU / 120) * STEP, 10);
    expect(next.phases.now).toBeCloseTo((TAU / 60) * STEP, 10);
  });

  it('pauses only the orbit of the hovered planet', () => {
    const hovered = setHover(baseState(), 'b');
    const next = step(hovered, STEP);
    expect(next.phases.projects).toBe(0);
    expect(next.phases.now).toBeCloseTo((TAU / 60) * STEP, 10);
  });

  it('keeps planets static on their rings under reduced motion but advances time', () => {
    const state = setReducedMotion(baseState(), true);
    const next = step(state, STEP);
    expect(next.phases).toEqual(state.phases);
    expect(next.time).toBeCloseTo(STEP, 10);
  });

  it('treats a hovered id that is not in the planet list as no pause', () => {
    const state = setHover(baseState(), 'missing');
    expect(step(state, STEP).phases.now).toBeCloseTo((TAU / 60) * STEP, 10);
  });
});

describe('setHover and setReducedMotion', () => {
  it('returns new states and clears hover with null', () => {
    const state = baseState();
    const hovered = setHover(state, 'a');
    expect(hovered).not.toBe(state);
    expect(hovered.hoverId).toBe('a');
    expect(setHover(hovered, null).hoverId).toBeNull();
  });

  it('returns a new state when toggling reduced motion', () => {
    const state = baseState();
    expect(setReducedMotion(state, true).reducedMotion).toBe(true);
    expect(state.reducedMotion).toBe(false);
  });
});
