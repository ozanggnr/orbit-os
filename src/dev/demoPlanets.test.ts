import { describe, expect, it } from 'vitest';
import { DEMO_LARGE_COUNT, DEMO_SMALL_COUNT, demoCountFromSearch, demoPlanets } from './demoPlanets';

describe('demoPlanets', () => {
  it('makes the requested number of unique planets with matching display data', () => {
    const { planets, display } = demoPlanets(DEMO_SMALL_COUNT);
    expect(planets).toHaveLength(DEMO_SMALL_COUNT);
    expect(new Set(planets.map((planet) => planet.id)).size).toBe(DEMO_SMALL_COUNT);
    for (const planet of planets) expect(display.get(planet.id)?.title).toBeTruthy();
  });

  it('is deterministic', () => {
    expect(demoPlanets(40)).toEqual(demoPlanets(40));
  });

  it('spreads planets over several orbits with weights in range and some urgent and badged ones', () => {
    const { planets, display } = demoPlanets(DEMO_LARGE_COUNT);
    expect(new Set(planets.map((planet) => planet.orbitId)).size).toBeGreaterThanOrEqual(3);
    for (const planet of planets) {
      expect(planet.weight).toBeGreaterThanOrEqual(0);
      expect(planet.weight).toBeLessThanOrEqual(1);
    }
    expect(planets.some((planet) => planet.urgency === 'now')).toBe(true);
    expect([...display.values()].some((entry) => entry.badge !== null)).toBe(true);
  });

  it('uses glyph icons that exist in the UI icon set', () => {
    const { display } = demoPlanets(30);
    for (const entry of display.values()) expect(entry.icon.kind).toBe('glyph');
  });
});

describe('demoCountFromSearch', () => {
  it('is off without the flag', () => {
    expect(demoCountFromSearch('')).toBeNull();
    expect(demoCountFromSearch('?foo=1')).toBeNull();
  });

  it('uses the small set for ?demo and the 200 set for ?demo=200', () => {
    expect(demoCountFromSearch('?demo')).toBe(DEMO_SMALL_COUNT);
    expect(demoCountFromSearch('?demo=1')).toBe(DEMO_SMALL_COUNT);
    expect(demoCountFromSearch('?demo=200')).toBe(DEMO_LARGE_COUNT);
  });

  it('caps absurd counts and ignores junk', () => {
    expect(demoCountFromSearch('?demo=100000')).toBe(500);
    expect(demoCountFromSearch('?demo=abc')).toBe(DEMO_SMALL_COUNT);
    expect(demoCountFromSearch('?demo=-5')).toBe(DEMO_SMALL_COUNT);
  });
});
