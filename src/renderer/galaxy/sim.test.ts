import { describe, expect, it } from 'vitest';
import { createPrng, fbm2d } from './prng';
import {
  CURSOR_RADIUS_PX,
  DEFAULT_STAR_COUNT,
  IDLE_DECAY_SEC,
  MAX_STAR_DISPLACE_PX,
  PARALLAX_FAR_PX,
  PARALLAX_MID_PX,
  PARALLAX_STARS_PX,
  RIPPLE_DURATION_SEC,
  clearGalaxyPointer,
  createGalaxyState,
  setGalaxyPointer,
  stepGalaxy,
  triggerGalaxyRipple,
} from './sim';
import { MAX_GALAXY_TEXTURE_BYTES, NEBULA_H, NEBULA_W, estimateGalaxyTextureBytes } from './textures';

describe('galaxy PRNG and noise', () => {
  it('is deterministic for the same seed and produces values in [0, 1)', () => {
    const a = createPrng(42);
    const b = createPrng(42);
    for (let i = 0; i < 20; i += 1) {
      const v = a();
      expect(v).toBe(b());
      expect(v).toBeGreaterThanOrEqual(0);
      expect(v).toBeLessThan(1);
    }
    const n1 = fbm2d(1.5, 2.25, 42, 4);
    const n2 = fbm2d(1.5, 2.25, 42, 4);
    expect(n1).toBe(n2);
    expect(n1).toBeGreaterThanOrEqual(0);
    expect(n1).toBeLessThanOrEqual(1);
  });
});

describe('galaxy simulation (ADR-0023)', () => {
  it('creates 250 deterministic stars across 3 depth tiers', () => {
    const first = createGalaxyState(1200, 800);
    const second = createGalaxyState(1200, 800);
    expect(first.stars).toHaveLength(DEFAULT_STAR_COUNT);
    expect(first.stars).toEqual(second.stars);
    expect(new Set(first.stars.map((s) => s.tier))).toEqual(new Set([0, 1, 2]));
  });

  it('bounds layer parallax to 4px far, 8px mid, and 12px stars', () => {
    const state = createGalaxyState(1000, 800);
    setGalaxyPointer(state, 1, -1, 1000, 0, false);
    for (let i = 0; i < 60; i += 1) {
      stepGalaxy(state, { dt: 1 / 60, reducedMotion: false, interacting: true });
    }
    expect(state.farParallaxX).toBeGreaterThan(3.5);
    expect(state.farParallaxX).toBeLessThanOrEqual(PARALLAX_FAR_PX);
    expect(state.midParallaxX).toBeGreaterThan(7);
    expect(state.midParallaxX).toBeLessThanOrEqual(PARALLAX_MID_PX);
    expect(state.starParallaxX).toBeGreaterThan(10.5);
    expect(state.starParallaxX).toBeLessThanOrEqual(PARALLAX_STARS_PX);
    expect(Math.abs(state.farParallaxY)).toBeLessThanOrEqual(PARALLAX_FAR_PX);
  });

  it('repels and brightens stars within 140px of cursor by at most 14px, then springs back', () => {
    const state = createGalaxyState(1000, 800);
    const target = state.stars[10]!;
    const cx = target.u * 1000 - 30;
    const cy = target.v * 800;
    setGalaxyPointer(state, 0, 0, cx, cy, false);
    for (let i = 0; i < 45; i += 1) {
      stepGalaxy(state, { dt: 1 / 60, reducedMotion: false, interacting: true });
    }
    const disp = Math.hypot(target.dx, target.dy);
    expect(disp).toBeGreaterThan(1);
    expect(disp).toBeLessThanOrEqual(MAX_STAR_DISPLACE_PX + 0.5);
    expect(target.bright).toBeGreaterThan(0.1);

    // A star far outside CURSOR_RADIUS_PX stays untouched.
    const farStar = state.stars.find(
      (s) => Math.hypot(s.u * 1000 - cx, s.v * 800 - cy) > CURSOR_RADIUS_PX + 80,
    );
    expect(farStar).toBeDefined();
    expect(Math.hypot(farStar!.dx, farStar!.dy)).toBeLessThan(0.1);

    // After pointer leaves and idle passes, stars spring back to 0 and settle.
    clearGalaxyPointer(state);
    for (let i = 0; i < 200; i += 1) {
      stepGalaxy(state, { dt: 1 / 30, reducedMotion: false, interacting: false });
    }
    expect(Math.hypot(target.dx, target.dy)).toBe(0);
    expect(target.bright).toBe(0);
    expect(state.starsSettled).toBe(true);
  });

  it('pools one click ripple for 600ms, displacing nearby stars and fading out', () => {
    const state = createGalaxyState(1000, 800);
    triggerGalaxyRipple(state, 500, 400, false);
    expect(state.ripple.active).toBe(true);
    stepGalaxy(state, { dt: 0.2, reducedMotion: false, interacting: true });
    expect(state.ripple.radius).toBeGreaterThan(0);
    expect(state.ripple.alpha).toBeGreaterThan(0);
    expect(state.ripple.alpha).toBeLessThan(1);

    // Complete the 600ms duration.
    for (let i = 0; i < 20; i += 1) {
      stepGalaxy(state, { dt: RIPPLE_DURATION_SEC / 10, reducedMotion: false, interacting: true });
    }
    expect(state.ripple.active).toBe(false);
    expect(state.ripple.alpha).toBe(0);
  });

  it('eases out after 2s idle and skips per-star updates in resting tier', () => {
    const state = createGalaxyState(1000, 800);
    setGalaxyPointer(state, 0.5, 0.5, 500, 400, false);
    expect(stepGalaxy(state, { dt: 1 / 60, reducedMotion: false, interacting: true })).toBe(true);
    // Advance past IDLE_DECAY_SEC + settle time without pointer movement.
    for (let i = 0; i < 180; i += 1) {
      stepGalaxy(state, { dt: 1 / 20, reducedMotion: false, interacting: false });
    }
    expect(state.idleSec).toBeGreaterThan(IDLE_DECAY_SEC);
    expect(state.starsSettled).toBe(true);
    // Resting drift translates far/mid layers only; returns false for per-star updates.
    expect(stepGalaxy(state, { dt: 1 / 20, reducedMotion: false, interacting: false })).toBe(false);
  });

  it('keeps the galaxy completely static under reduced motion', () => {
    const state = createGalaxyState(1000, 800);
    setGalaxyPointer(state, 1, 1, 500, 400, true);
    triggerGalaxyRipple(state, 500, 400, true);
    stepGalaxy(state, { dt: 1 / 60, reducedMotion: true, interacting: true });
    expect(state.ripple.active).toBe(false);
    expect(state.farParallaxX).toBe(0);
    expect(state.farDriftX).toBe(0);
    expect(state.cursor.alpha).toBe(0);
  });

  it('stays well within the 24MB texture budget and 1536x864 size cap', () => {
    expect(NEBULA_W).toBeLessThanOrEqual(1536);
    expect(NEBULA_H).toBeLessThanOrEqual(864);
    expect(estimateGalaxyTextureBytes()).toBeLessThanOrEqual(MAX_GALAXY_TEXTURE_BYTES);
  });
});
