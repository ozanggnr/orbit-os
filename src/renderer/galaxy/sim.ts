// Pure interactive galaxy simulation (ADR-0023). Zero Pixi imports, zero per-frame allocations.
import { createPrng } from './prng';
import type { GalaxyStar, GalaxyState, GalaxyStepInput, StarTier } from './types';

export const DEFAULT_GALAXY_SEED = 0x51a7_02b1;
export const DEFAULT_STAR_COUNT = 250;

/** Layer parallax limits in logical px. */
export const PARALLAX_FAR_PX = 4;
export const PARALLAX_MID_PX = 8;
export const PARALLAX_STARS_PX = 12;

/** Cursor interaction radius and max radial displacement in logical px. */
export const CURSOR_RADIUS_PX = 140;
export const MAX_STAR_DISPLACE_PX = 14;

/** Idle timeout after which interactive effects ease out to the resting tier. */
export const IDLE_DECAY_SEC = 2.0;
export const RIPPLE_DURATION_SEC = 0.6;
export const RIPPLE_MAX_RADIUS_PX = 240;
const RIPPLE_BAND_PX = 44;
const RIPPLE_PUSH_PX = 10;

const MAX_DT_SEC = 0.05;
const PARALLAX_LERP_RATE = 7;
const CURSOR_SPRING_K = 140;
const CURSOR_SPRING_DAMP = 18;
const STAR_SPRING_K = 95;
const STAR_SPRING_DAMP = 15;
const SETTLE_EPS = 0.04;
const DRIFT_FAR_PX = 3;
const DRIFT_MID_PX = 6;

const TIER_MULTIPLIER: readonly [number, number, number] = [0.35, 0.68, 1.0];

function tierForIndex(index: number, total: number): StarTier {
  const ratio = index / Math.max(1, total);
  if (ratio < 0.4) return 0;
  if (ratio < 0.76) return 1;
  return 2;
}

function clamp(v: number, min: number, max: number): number {
  return v < min ? min : v > max ? max : v;
}

function buildStars(seed: number, starCount: number): GalaxyStar[] {
  const rand = createPrng(seed);
  const stars: GalaxyStar[] = [];
  for (let i = 0; i < starCount; i += 1) {
    const tier = tierForIndex(i, starCount);
    const variant = (tier === 0 ? 0 : tier === 1 ? (i % 2 === 0 ? 0 : 1) : (i % 3 === 0 ? 2 : 1)) as 0 | 1 | 2;
    const tintRoll = rand();
    const tintIndex = (tintRoll < 0.62 ? 0 : tintRoll < 0.8 ? 1 : tintRoll < 0.92 ? 2 : 3) as 0 | 1 | 2 | 3;
    const sizePx = tier === 0 ? 2.2 + rand() * 1.4 : tier === 1 ? 3.2 + rand() * 2.0 : 4.4 + rand() * 2.6;
    const baseAlpha = tier === 0 ? 0.22 + rand() * 0.24 : tier === 1 ? 0.36 + rand() * 0.3 : 0.52 + rand() * 0.36;
    stars.push({
      u: rand(),
      v: rand(),
      tier,
      variant,
      tintIndex,
      baseAlpha,
      sizePx,
      dx: 0,
      dy: 0,
      vx: 0,
      vy: 0,
      bright: 0,
    });
  }
  return stars;
}

/** Creates a deterministic galaxy simulation with `starCount` pooled stars across 3 depth tiers. */
export function createGalaxyState(
  width: number,
  height: number,
  seed: number = DEFAULT_GALAXY_SEED,
  starCount: number = DEFAULT_STAR_COUNT,
): GalaxyState {
  const stars = buildStars(seed, starCount);
  return {
    width: Math.max(1, width),
    height: Math.max(1, height),
    timeSec: 0,
    driftSec: 0,
    idleSec: IDLE_DECAY_SEC + 1,
    targetNx: 0,
    targetNy: 0,
    parallaxNx: 0,
    parallaxNy: 0,
    farParallaxX: 0,
    farParallaxY: 0,
    midParallaxX: 0,
    midParallaxY: 0,
    starParallaxX: 0,
    starParallaxY: 0,
    farDriftX: 0,
    farDriftY: 0,
    midDriftX: 0,
    midDriftY: 0,
    starsSettled: true,
    effectsEnabled: true,
    cursor: { inside: false, targetX: width / 2, targetY: height / 2, x: width / 2, y: height / 2, vx: 0, vy: 0, alpha: 0 },
    ripple: { active: false, x: 0, y: 0, elapsedSec: 0, durationSec: RIPPLE_DURATION_SEC, radius: 0, maxRadius: RIPPLE_MAX_RADIUS_PX, alpha: 0 },
    stars,
  };
}

export function resizeGalaxy(state: GalaxyState, width: number, height: number): void {
  state.width = Math.max(1, width);
  state.height = Math.max(1, height);
}

export function setGalaxyPointer(
  state: GalaxyState,
  nx: number,
  ny: number,
  x: number,
  y: number,
  reducedMotion: boolean,
): void {
  if (reducedMotion || !state.effectsEnabled) return;
  state.targetNx = clamp(nx, -1, 1);
  state.targetNy = clamp(ny, -1, 1);
  if (!state.cursor.inside) {
    state.cursor.x = x;
    state.cursor.y = y;
    state.cursor.vx = 0;
    state.cursor.vy = 0;
  }
  state.cursor.inside = true;
  state.cursor.targetX = x;
  state.cursor.targetY = y;
  state.idleSec = 0;
  state.starsSettled = false;
}

export function clearGalaxyPointer(state: GalaxyState): void {
  state.cursor.inside = false;
  state.targetNx = 0;
  state.targetNy = 0;
}

export function triggerGalaxyRipple(state: GalaxyState, x: number, y: number, reducedMotion: boolean): void {
  if (reducedMotion || !state.effectsEnabled) return;
  state.ripple.active = true;
  state.ripple.x = x;
  state.ripple.y = y;
  state.ripple.elapsedSec = 0;
  state.ripple.radius = 0;
  state.ripple.alpha = 1;
  state.idleSec = 0;
  state.starsSettled = false;
}

export function resetGalaxyEffects(state: GalaxyState): void {
  state.targetNx = 0;
  state.targetNy = 0;
  state.parallaxNx = 0;
  state.parallaxNy = 0;
  state.farParallaxX = 0;
  state.farParallaxY = 0;
  state.midParallaxX = 0;
  state.midParallaxY = 0;
  state.starParallaxX = 0;
  state.starParallaxY = 0;
  state.farDriftX = 0;
  state.farDriftY = 0;
  state.midDriftX = 0;
  state.midDriftY = 0;
  state.cursor.inside = false;
  state.cursor.alpha = 0;
  state.cursor.vx = 0;
  state.cursor.vy = 0;
  state.ripple.active = false;
  state.ripple.alpha = 0;
  state.ripple.radius = 0;
  for (let i = 0; i < state.stars.length; i += 1) {
    const s = state.stars[i]!;
    s.dx = 0;
    s.dy = 0;
    s.vx = 0;
    s.vy = 0;
    s.bright = 0;
  }
  state.starsSettled = true;
}

function stepRipple(state: GalaxyState, dt: number): void {
  const r = state.ripple;
  if (!r.active) return;
  r.elapsedSec += dt;
  const t = r.elapsedSec / r.durationSec;
  if (t >= 1) {
    r.active = false;
    r.alpha = 0;
    r.radius = r.maxRadius;
    return;
  }
  // Ease-out expansion, soft quadratic fade.
  const ease = 1 - (1 - t) * (1 - t);
  r.radius = ease * r.maxRadius;
  r.alpha = (1 - t) * (1 - t);
}

function stepCursorAndParallax(state: GalaxyState, dt: number, active: boolean): void {
  const blend = 1 - Math.exp(-PARALLAX_LERP_RATE * dt);
  const goalNx = active ? state.targetNx : 0;
  const goalNy = active ? state.targetNy : 0;
  state.parallaxNx += (goalNx - state.parallaxNx) * blend;
  state.parallaxNy += (goalNy - state.parallaxNy) * blend;
  if (Math.abs(state.parallaxNx) < 0.001 && !active) state.parallaxNx = 0;
  if (Math.abs(state.parallaxNy) < 0.001 && !active) state.parallaxNy = 0;

  state.farParallaxX = state.parallaxNx * PARALLAX_FAR_PX;
  state.farParallaxY = state.parallaxNy * PARALLAX_FAR_PX;
  state.midParallaxX = state.parallaxNx * PARALLAX_MID_PX;
  state.midParallaxY = state.parallaxNy * PARALLAX_MID_PX;
  state.starParallaxX = state.parallaxNx * PARALLAX_STARS_PX;
  state.starParallaxY = state.parallaxNy * PARALLAX_STARS_PX;

  const c = state.cursor;
  const ax = (c.targetX - c.x) * CURSOR_SPRING_K - c.vx * CURSOR_SPRING_DAMP;
  const ay = (c.targetY - c.y) * CURSOR_SPRING_K - c.vy * CURSOR_SPRING_DAMP;
  c.vx += ax * dt;
  c.vy += ay * dt;
  c.x += c.vx * dt;
  c.y += c.vy * dt;

  const goalAlpha = active && c.inside ? 1 : 0;
  c.alpha += (goalAlpha - c.alpha) * blend;
  if (c.alpha < 0.005 && goalAlpha === 0) c.alpha = 0;
}

function stepSingleStar(
  s: GalaxyStar,
  state: GalaxyState,
  dt: number,
  cursorActive: boolean,
  radiusSq: number,
  brightBlend: number,
): boolean {
  const mult = TIER_MULTIPLIER[s.tier];
  const baseX = s.u * state.width + state.starParallaxX * mult;
  const baseY = s.v * state.height + state.starParallaxY * mult;
  let goalDx = 0;
  let goalDy = 0;
  let goalBright = 0;

  if (cursorActive) {
    const rx = baseX - state.cursor.x;
    const ry = baseY - state.cursor.y;
    const dSq = rx * rx + ry * ry;
    if (dSq > 0.01 && dSq < radiusSq) {
      const dist = Math.sqrt(dSq);
      const falloff = 1 - dist / CURSOR_RADIUS_PX;
      const push = falloff * falloff * MAX_STAR_DISPLACE_PX;
      goalDx += (rx / dist) * push;
      goalDy += (ry / dist) * push;
      goalBright = falloff;
    }
  }
  if (state.ripple.active) {
    const rx = baseX - state.ripple.x;
    const ry = baseY - state.ripple.y;
    const dist = Math.sqrt(rx * rx + ry * ry);
    const band = Math.abs(dist - state.ripple.radius);
    if (dist > 0.01 && band < RIPPLE_BAND_PX) {
      const wave = (1 - band / RIPPLE_BAND_PX) * state.ripple.alpha;
      const push = wave * RIPPLE_PUSH_PX;
      goalDx += (rx / dist) * push;
      goalDy += (ry / dist) * push;
      goalBright = Math.max(goalBright, wave * 0.7);
    }
  }
  const totalSq = goalDx * goalDx + goalDy * goalDy;
  if (totalSq > MAX_STAR_DISPLACE_PX * MAX_STAR_DISPLACE_PX) {
    const scale = MAX_STAR_DISPLACE_PX / Math.sqrt(totalSq);
    goalDx *= scale;
    goalDy *= scale;
  }
  s.vx += ((goalDx - s.dx) * STAR_SPRING_K - s.vx * STAR_SPRING_DAMP) * dt;
  s.vy += ((goalDy - s.dy) * STAR_SPRING_K - s.vy * STAR_SPRING_DAMP) * dt;
  s.dx += s.vx * dt;
  s.dy += s.vy * dt;
  s.bright += (goalBright - s.bright) * brightBlend;

  const moving =
    Math.abs(s.dx) > SETTLE_EPS ||
    Math.abs(s.dy) > SETTLE_EPS ||
    Math.abs(s.vx) > SETTLE_EPS ||
    Math.abs(s.vy) > SETTLE_EPS ||
    s.bright > 0.01;
  if (!moving && !cursorActive && !state.ripple.active) {
    s.dx = 0;
    s.dy = 0;
    s.vx = 0;
    s.vy = 0;
    s.bright = 0;
  }
  return moving;
}

function stepStars(state: GalaxyState, dt: number, cursorActive: boolean): void {
  const radiusSq = CURSOR_RADIUS_PX * CURSOR_RADIUS_PX;
  const brightBlend = 1 - Math.exp(-10 * dt);
  let anyMoving = state.ripple.active;
  for (let i = 0; i < state.stars.length; i += 1) {
    if (stepSingleStar(state.stars[i]!, state, dt, cursorActive, radiusSq, brightBlend)) {
      anyMoving = true;
    }
  }
  state.starsSettled = !anyMoving && !cursorActive;
}

/**
 * Advances the galaxy simulation by `dt` seconds in place (zero per-frame allocation).
 * Returns whether per-star sprites need position/alpha updates this frame.
 */
export function stepGalaxy(state: GalaxyState, input: GalaxyStepInput): boolean {
  if (input.reducedMotion) {
    if (!state.starsSettled || state.farDriftX !== 0 || state.midDriftX !== 0 || state.parallaxNx !== 0) {
      resetGalaxyEffects(state);
      return true;
    }
    return false;
  }

  const dt = clamp(input.dt, 0, MAX_DT_SEC);
  state.timeSec += dt;
  state.idleSec += dt;

  if (!state.effectsEnabled) {
    state.driftSec += dt;
    state.farDriftX = Math.sin(state.driftSec * 0.07) * DRIFT_FAR_PX;
    state.farDriftY = Math.cos(state.driftSec * 0.05) * DRIFT_FAR_PX;
    state.midDriftX = Math.cos(state.driftSec * 0.11) * DRIFT_MID_PX;
    state.midDriftY = Math.sin(state.driftSec * 0.09) * DRIFT_MID_PX;
    return false;
  }

  const pointerActive = input.interacting && state.idleSec <= IDLE_DECAY_SEC;
  if (!pointerActive) {
    // Slow continuous translation drift for far nebula and mid dust in the resting tier only.
    state.driftSec += dt;
    state.farDriftX = Math.sin(state.driftSec * 0.07) * DRIFT_FAR_PX;
    state.farDriftY = Math.cos(state.driftSec * 0.05) * DRIFT_FAR_PX;
    state.midDriftX = Math.cos(state.driftSec * 0.11) * DRIFT_MID_PX;
    state.midDriftY = Math.sin(state.driftSec * 0.09) * DRIFT_MID_PX;
  }
  stepRipple(state, dt);
  stepCursorAndParallax(state, dt, pointerActive);

  // In the resting tier with all star offsets settled, skip all 250 per-star updates!
  const needsStars =
    pointerActive ||
    state.ripple.active ||
    !state.starsSettled ||
    state.parallaxNx !== 0 ||
    state.parallaxNy !== 0;

  if (!needsStars) return false;
  stepStars(state, dt, pointerActive && state.cursor.inside);
  return true;
}

/** Logical screen position for a single star given the current state (no allocation). */
export function starTierMultiplier(tier: StarTier): number {
  return TIER_MULTIPLIER[tier];
}
