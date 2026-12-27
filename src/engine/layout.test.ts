import { describe, expect, it } from 'vitest';
import { fnv1a32 } from './math';
import {
  HUB_RADIUS,
  LAYOUT_PADDING,
  MIN_HIT_SIZE,
  PLANET_MAX_SIZE,
  SLOT_ANGLE,
  SLOT_COUNT,
  computeOrbitRadii,
  layoutPlanets,
  planetSize,
} from './layout';
import { makeOrbits, makePlanet, makePlanets, makeViewport } from './fixtures';
import type { EnginePlanet, PlacedPlanet } from './types';

/** Finds an id whose hashed preferred slot equals `target`. */
function idWithPreferredSlot(target: number, prefix: string): string {
  for (let n = 0; ; n += 1) {
    const id = `${prefix}-${n}`;
    if (fnv1a32(id) % SLOT_COUNT === target) return id;
  }
}

function radiusOf(radii: Readonly<Record<string, number>>, orbitId: string): number {
  const radius = radii[orbitId];
  if (radius === undefined) throw new Error(`no radius for ${orbitId}`);
  return radius;
}

/** Chord distance between two placed planets on the same orbit. */
function chordBetween(a: PlacedPlanet, b: PlacedPlanet, radius: number): number {
  const steps = Math.abs(a.slot - b.slot);
  const circular = Math.min(steps, SLOT_COUNT - steps);
  return 2 * radius * Math.sin((circular * SLOT_ANGLE) / 2);
}

describe('planetSize', () => {
  it('never goes below the 44px minimum hit area', () => {
    expect(planetSize(0)).toBe(MIN_HIT_SIZE);
    expect(planetSize(Number.NaN)).toBe(MIN_HIT_SIZE);
  });

  it('grows with weight up to the maximum size', () => {
    expect(planetSize(0.5)).toBe(48);
    expect(planetSize(1)).toBe(PLANET_MAX_SIZE);
    expect(planetSize(2)).toBe(PLANET_MAX_SIZE);
  });
});

describe('computeOrbitRadii', () => {
  it('returns an empty map when there are no orbits', () => {
    expect(computeOrbitRadii(makeViewport(), [])).toEqual({});
  });

  it('spaces rings outward by ring index, fitting the outermost ring inside the smaller viewport side', () => {
    const viewport = makeViewport({ width: 1600, height: 900 });
    const radii = computeOrbitRadii(viewport, makeOrbits());
    const outermost = radiusOf(radii, 'tools');
    expect(radiusOf(radii, 'now')).toBeLessThan(radiusOf(radii, 'projects'));
    expect(radiusOf(radii, 'projects')).toBeLessThan(outermost);
    expect(outermost + PLANET_MAX_SIZE / 2 + LAYOUT_PADDING).toBeLessThanOrEqual(900 / 2);
  });

  it('keeps the hub radius reserved inside the innermost ring', () => {
    const radii = computeOrbitRadii(makeViewport(), makeOrbits());
    expect(radiusOf(radii, 'now')).toBeGreaterThan(HUB_RADIUS);
  });

  it('shrinks rings on a small viewport without going negative', () => {
    const radii = computeOrbitRadii(makeViewport({ width: 40, height: 40 }), makeOrbits());
    for (const radius of Object.values(radii)) {
      expect(radius).toBeGreaterThanOrEqual(0);
    }
  });
});

describe('layoutPlanets', () => {
  it('returns nothing for an empty planet list', () => {
    const layout = layoutPlanets(makeViewport(), makeOrbits(), []);
    expect(layout.placed).toEqual([]);
    expect(layout.overflowIds).toEqual([]);
  });

  it('places every visible planet on a slot inside the grid with a valid size', () => {
    const layout = layoutPlanets(makeViewport(), makeOrbits(), makePlanets(12));
    expect(layout.placed).toHaveLength(12);
    for (const placed of layout.placed) {
      expect(placed.slot).toBeGreaterThanOrEqual(0);
      expect(placed.slot).toBeLessThan(SLOT_COUNT);
      expect(placed.size).toBeGreaterThanOrEqual(MIN_HIT_SIZE);
    }
  });

  it('puts a pinned planet on its pinned slot when that slot is free', () => {
    const planets: EnginePlanet[] = [makePlanet('pinned', 'projects', { pinnedSlot: 10 })];
    const layout = layoutPlanets(makeViewport(), makeOrbits(), planets);
    expect(layout.placed[0]?.slot).toBe(10);
  });

  it('wraps a pinned slot that exceeds the grid', () => {
    const planets: EnginePlanet[] = [makePlanet('pinned', 'projects', { pinnedSlot: SLOT_COUNT + 10 })];
    expect(layoutPlanets(makeViewport(), makeOrbits(), planets).placed[0]?.slot).toBe(10);
  });

  it('excludes hidden planets and planets on unknown orbits', () => {
    const planets = [
      makePlanet('hidden', 'projects', { hidden: true }),
      makePlanet('lost', 'no-such-orbit'),
      makePlanet('shown', 'projects'),
    ];
    const layout = layoutPlanets(makeViewport(), makeOrbits(), planets);
    expect(layout.placed.map((p) => p.id)).toEqual(['shown']);
    expect(layout.overflowIds).toEqual([]);
  });

  it('keeps planets on one orbit at least their minimum chord apart', () => {
    const viewport = makeViewport();
    const layout = layoutPlanets(viewport, makeOrbits(), makePlanets(60, ['projects']));
    const radius = radiusOf(layout.radii, 'projects');
    for (let i = 0; i < layout.placed.length; i += 1) {
      for (let j = i + 1; j < layout.placed.length; j += 1) {
        const a = layout.placed[i];
        const b = layout.placed[j];
        if (a === undefined || b === undefined) throw new Error('unreachable');
        expect(chordBetween(a, b, radius)).toBeGreaterThanOrEqual((a.size + b.size) / 2);
      }
    }
  });

  it('reports overflow when an orbit has no free slot left', () => {
    const tiny = makeViewport({ width: 200, height: 200 });
    const layout = layoutPlanets(tiny, makeOrbits(), makePlanets(30, ['projects']));
    expect(layout.overflowIds.length).toBeGreaterThan(0);
    expect(layout.placed.length + layout.overflowIds.length).toBe(30);
  });

  it('does not move existing planets when an added planet hits no collision', () => {
    const viewport = makeViewport();
    const base = [idWithPreferredSlot(5, 'a'), idWithPreferredSlot(30, 'b'), idWithPreferredSlot(55, 'c')].map(
      (id) => makePlanet(id, 'projects'),
    );
    const added = makePlanet(idWithPreferredSlot(17, 'd'), 'projects');

    const before = layoutPlanets(viewport, makeOrbits(), base);
    const after = layoutPlanets(viewport, makeOrbits(), [...base, added], before.assignment);

    for (const placed of before.placed) {
      expect(after.placed.find((p) => p.id === placed.id)?.slot).toBe(placed.slot);
    }
  });

  it('a colliding added planet moves no existing planet and keeps every pair apart', () => {
    const viewport = makeViewport();
    const planets = [makePlanet('A', 'projects', { pinnedSlot: 10 }), makePlanet('B', 'projects', { pinnedSlot: 11 })];
    const added = makePlanet(idWithPreferredSlot(9, 'c'), 'projects');
    const before = layoutPlanets(viewport, makeOrbits(), planets);
    const after = layoutPlanets(viewport, makeOrbits(), [...planets, added], before.assignment);
    const radius = radiusOf(after.radii, 'projects');

    for (const placed of before.placed) {
      expect(after.placed.find((p) => p.id === placed.id)?.slot).toBe(placed.slot);
    }
    expect(after.placed).toHaveLength(3);
    for (let i = 0; i < after.placed.length; i += 1) {
      for (let j = i + 1; j < after.placed.length; j += 1) {
        const a = after.placed[i];
        const b = after.placed[j];
        if (a === undefined || b === undefined) throw new Error('unreachable');
        expect(chordBetween(a, b, radius)).toBeGreaterThanOrEqual((a.size + b.size) / 2);
      }
    }
  });

  it('spaces two planets pinned next to each other by the orbit gap', () => {
    const planets = [makePlanet('p', 'projects', { pinnedSlot: 20, weight: 1 }), makePlanet('q', 'projects', { pinnedSlot: 21, weight: 1 })];
    const layout = layoutPlanets(makeViewport(), makeOrbits(), planets);
    const slots = layout.placed.map((p) => p.slot).sort((a, b) => a - b);
    expect((slots[1] ?? 0) - (slots[0] ?? 0)).toBeGreaterThan(1);
  });

  it('ignores non-finite pinned slots and viewport sizes instead of producing NaN', () => {
    const planets = [makePlanet('nan', 'projects', { pinnedSlot: Number.NaN }), makePlanet('inf', 'projects', { pinnedSlot: Number.POSITIVE_INFINITY })];
    const layout = layoutPlanets(makeViewport({ width: Number.NaN, height: 800 }), makeOrbits(), planets);
    for (const value of Object.values(layout.radii)) {
      expect(Number.isFinite(value)).toBe(true);
    }
    for (const placed of layout.placed) {
      expect(Number.isInteger(placed.slot)).toBe(true);
    }
  });
});

describe('layoutPlanets orbit ordering', () => {
  it('lays out orbits that share a ring index without depending on input order', () => {
    const orbits = [
      { id: 'beta', ringIndex: 0, secondsPerRevolution: 60, direction: 1 as const },
      { id: 'alpha', ringIndex: 0, secondsPerRevolution: 60, direction: 1 as const },
    ];
    const planets = [makePlanet('x', 'beta', { pinnedSlot: 4 }), makePlanet('y', 'alpha', { pinnedSlot: 4 })];
    const forward = layoutPlanets(makeViewport(), orbits, planets);
    const reversed = layoutPlanets(makeViewport(), [...orbits].reverse(), [...planets].reverse());
    expect(forward.radii).toEqual(reversed.radii);
    expect(forward.placed.find((p) => p.id === 'y')?.slot).toBe(4);
  });
});
