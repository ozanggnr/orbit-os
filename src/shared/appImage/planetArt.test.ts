import { describe, expect, it } from 'vitest';
import { ARCHETYPES, PLANET_BYTES, PLANET_PX, hashId, planetSpec } from './planetArt';

/** Background textures must stay under 24 MB (UI-8a budget). */
const TEXTURE_BUDGET_BYTES = 24 * 1024 * 1024;
const WORST_CASE_APPS = 100;

describe('planetSpec', () => {
  it('gives the same planet for the same id', () => {
    expect(planetSpec('app:one')).toEqual(planetSpec('app:one'));
    expect(hashId('app:one')).toBe(hashId('app:one'));
  });

  it('uses every archetype across many ids', () => {
    const seen = new Set(Array.from({ length: 400 }, (_, i) => planetSpec(`app:${i}`).archetype));
    expect(seen.size).toBe(ARCHETYPES.length);
  });

  it('keeps every value in range', () => {
    for (let i = 0; i < 200; i += 1) {
      const spec = planetSpec(`id-${i}`);
      expect(spec.hue).toBeGreaterThanOrEqual(0);
      expect(spec.hue).toBeLessThan(360);
      expect(spec.saturation).toBeLessThan(80);
      expect(spec.lightness).toBeGreaterThan(30);
      expect(spec.lightness).toBeLessThan(70);
    }
  });
});

describe('texture budget', () => {
  it('is 64 KiB per planet at 128 px', () => {
    expect(PLANET_PX).toBe(128);
    expect(PLANET_BYTES).toBe(65536);
  });

  it('keeps 100 planets under the 24 MB background budget with room to spare', () => {
    const worst = PLANET_BYTES * WORST_CASE_APPS;
    expect(worst).toBe(6_553_600);
    expect(worst).toBeLessThan(TEXTURE_BUDGET_BYTES / 3);
  });
});
