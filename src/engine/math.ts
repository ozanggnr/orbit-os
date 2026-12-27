// Pure numeric helpers shared by the engine. No DOM, no clock, no randomness.

export const TAU = Math.PI * 2;

/** Largest simulation step; longer frames are clamped so motion stays stable. */
export const MAX_DT_SECONDS = 0.1;

const FNV_OFFSET_BASIS = 0x811c9dc5;
const FNV_PRIME = 0x01000193;

export function clamp01(value: number): number {
  if (Number.isNaN(value)) return 0;
  return Math.min(1, Math.max(0, value));
}

/** Maps any finite angle into [0, TAU). Non-finite input maps to 0. */
export function normalizeAngle(angle: number): number {
  if (!Number.isFinite(angle)) return 0;
  const wrapped = angle % TAU;
  if (wrapped >= 0) return wrapped + 0;
  // Adding TAU to a tiny negative value can round up to exactly TAU; keep the range half-open.
  const shifted = wrapped + TAU;
  // `+ 0` turns -0 (from -TAU % TAU) into +0.
  return shifted >= TAU ? 0 : shifted + 0;
}

/** Shortest distance between two angles on the circle, in [0, PI]. */
export function circularDistance(a: number, b: number): number {
  const diff = Math.abs(normalizeAngle(a) - normalizeAngle(b));
  return Math.min(diff, TAU - diff);
}

/** Clamps a time step to [0, MAX_DT_SECONDS]. Negative and non-finite steps become 0. */
export function clampDt(dt: number): number {
  if (!Number.isFinite(dt) || dt <= 0) return 0;
  return Math.min(dt, MAX_DT_SECONDS);
}

/** 32-bit FNV-1a hash of a string. Stable across runs and platforms. */
export function fnv1a32(input: string): number {
  let hash = FNV_OFFSET_BASIS;
  for (let index = 0; index < input.length; index += 1) {
    hash ^= input.charCodeAt(index);
    hash = Math.imul(hash, FNV_PRIME);
  }
  return hash >>> 0;
}
