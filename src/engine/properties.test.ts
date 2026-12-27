import { describe, expect, it } from 'vitest';
import fc from 'fast-check';
import { buildScene } from './scene';
import { createEngineState, step } from './orbit';
import { moveFocus } from './focus';
import { TAU } from './math';
import type { EnginePlanet, EngineState, OrbitConfig, ScenePlanet, Viewport } from './types';

const ORBIT_IDS = ['o0', 'o1', 'o2', 'o3'] as const;
const URGENCIES = ['none', 'soon', 'now'] as const;
const KEYS = ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'] as const;

const orbitArb = fc.integer({ min: 10, max: 200 }).chain((seconds) =>
  fc.constantFrom(1 as const, -1 as const).map((direction) => ({ seconds, direction })),
);

const planetArb = (index: number): fc.Arbitrary<EnginePlanet> =>
  fc.record({
    orbitId: fc.constantFrom('o0', 'o1', 'o2', 'o3', 'missing'),
    weight: fc.double({ min: 0, max: 1, noNaN: true }),
    urgency: fc.constantFrom(...URGENCIES),
    pinnedSlot: fc.option(fc.integer({ min: 0, max: 200 }), { nil: null }),
    hidden: fc.boolean(),
  }).map((fields) => ({ id: `p${index}`, ...fields }));

const viewportArb: fc.Arbitrary<Viewport> = fc.record({
  width: fc.integer({ min: 200, max: 2000 }),
  height: fc.integer({ min: 200, max: 1400 }),
  devicePixelRatio: fc.constant(1),
  monitorId: fc.constant('primary'),
});

/** A state and the viewport it was laid out for. Scene positions depend on that viewport. */
interface LaidOutSample {
  readonly state: EngineState;
  readonly viewport: Viewport;
}

const sampleArb: fc.Arbitrary<LaidOutSample> = fc
  .tuple(
    viewportArb,
    fc.integer({ min: 1, max: ORBIT_IDS.length }),
    fc.array(orbitArb, { minLength: ORBIT_IDS.length, maxLength: ORBIT_IDS.length }),
    fc.integer({ min: 0, max: 60 }),
  )
  .chain(([viewport, orbitCount, orbitParams, planetCount]) =>
    fc.tuple(...Array.from({ length: planetCount }, (_, i) => planetArb(i))).map((planets) => {
      const orbits: OrbitConfig[] = ORBIT_IDS.slice(0, orbitCount).map((id, ringIndex) => {
        const params = orbitParams[ringIndex];
        return { id, ringIndex, secondsPerRevolution: params?.seconds ?? 60, direction: params?.direction ?? 1 };
      });
      return { state: createEngineState({ orbits, planets, viewport }), viewport };
    }),
  );

const dtListArb = fc.array(fc.double({ min: 0, max: 0.5, noNaN: true }), { maxLength: 20 });
const keysArb = fc.array(fc.constantFrom(...KEYS), { maxLength: 30 });

function distanceBetween(a: ScenePlanet, b: ScenePlanet): number {
  return Math.hypot(a.x - b.x, a.y - b.y);
}

describe('engine properties', () => {
  it('step is deterministic for any state and sequence of steps', () => {
    fc.assert(
      fc.property(sampleArb, dtListArb, ({ state }, dts) => {
        const run = (): EngineState => dts.reduce((s, dt) => step(s, dt), state);
        expect(run()).toEqual(run());
      }),
      { numRuns: 200 },
    );
  });

  it('keeps every phase normalized into [0, TAU)', () => {
    fc.assert(
      fc.property(sampleArb, dtListArb, ({ state }, dts) => {
        const final = dts.reduce((s, dt) => step(s, dt), state);
        for (const phase of Object.values(final.phases)) {
          expect(phase).toBeGreaterThanOrEqual(0);
          expect(phase).toBeLessThan(TAU);
        }
      }),
      { numRuns: 200 },
    );
  });

  it('never places two planets on one orbit closer than their sizes allow', () => {
    fc.assert(
      fc.property(sampleArb, ({ state, viewport }) => {
        const scene = buildScene(state, viewport, { focusedId: null });
        for (let i = 0; i < scene.planets.length; i += 1) {
          for (let j = i + 1; j < scene.planets.length; j += 1) {
            const a = scene.planets[i];
            const b = scene.planets[j];
            if (!a || !b || a.orbitId !== b.orbitId) continue;
            expect(distanceBetween(a, b)).toBeGreaterThanOrEqual((a.size + b.size) / 2 - 1e-6);
          }
        }
      }),
      { numRuns: 200 },
    );
  });

  it('focus navigation only ever returns ids that are in the scene', () => {
    fc.assert(
      fc.property(sampleArb, keysArb, ({ state, viewport }, keys) => {
        const scene = buildScene(state, viewport, { focusedId: null });
        const ids = new Set(scene.planets.map((p) => p.id));
        let focused: string | null = null;
        for (const key of keys) {
          focused = moveFocus(scene, focused, key);
          if (focused !== null) expect(ids.has(focused)).toBe(true);
          if (ids.size === 0) expect(focused).toBeNull();
        }
      }),
      { numRuns: 200 },
    );
  });

  it('clock-positioned orbits preserve determinism, no-overlap, and valid focus traversal', () => {
    const dayBase = Date.UTC(2026, 5, 15, 0, 0, 0, 0);
    const clockEventArb = fc.record({
      startMin: fc.integer({ min: 6 * 60, max: 23 * 60 }),
      durMin: fc.integer({ min: 0, max: 120 }),
      weight: fc.double({ min: 0, max: 1, noNaN: true }),
    });
    const clockSampleArb = fc.record({
      events: fc.array(clockEventArb, { minLength: 0, maxLength: 6 }),
      nowMin: fc.integer({ min: 0, max: 24 * 60 - 1 }),
      reducedMotion: fc.boolean(),
    });
    const viewport: Viewport = { width: 1280, height: 900, devicePixelRatio: 1, monitorId: 'primary' };
    const orbit: OrbitConfig = {
      id: 'day',
      ringIndex: 0,
      secondsPerRevolution: 86_400,
      direction: 1,
      positioning: 'clock',
      windowStartHour: 6,
      windowEndHour: 24,
    };

    fc.assert(
      fc.property(clockSampleArb, keysArb, ({ events, nowMin, reducedMotion }, keys) => {
        const planets: EnginePlanet[] = events.map((ev, index) => ({
          id: `cal:${index}`,
          orbitId: 'day',
          weight: ev.weight,
          urgency: 'none',
          pinnedSlot: null,
          hidden: false,
          startsAt: dayBase + ev.startMin * 60_000,
          endsAt: ev.durMin > 0 ? dayBase + (ev.startMin + ev.durMin) * 60_000 : null,
        }));
        const clockMs = dayBase + nowMin * 60_000;
        const a = buildScene(
          createEngineState({ orbits: [orbit], planets, viewport, clockMs, reducedMotion }),
          viewport,
          { focusedId: null },
        );
        const b = buildScene(
          createEngineState({ orbits: [orbit], planets, viewport, clockMs, reducedMotion }),
          viewport,
          { focusedId: null },
        );
        expect(a).toEqual(b);

        for (let i = 0; i < a.planets.length; i += 1) {
          for (let j = i + 1; j < a.planets.length; j += 1) {
            const p1 = a.planets[i]!;
            const p2 = a.planets[j]!;
            expect(distanceBetween(p1, p2)).toBeGreaterThanOrEqual((p1.size + p2.size) / 2 - 1e-6);
          }
        }

        const ids = new Set(a.planets.map((p) => p.id));
        let focused: string | null = null;
        for (const key of keys) {
          focused = moveFocus(a, focused, key);
          if (focused !== null) expect(ids.has(focused)).toBe(true);
        }
      }),
      { numRuns: 150 },
    );
  });
});
