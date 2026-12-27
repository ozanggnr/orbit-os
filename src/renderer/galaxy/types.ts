// Pure simulation types for the interactive galaxy background. Zero Pixi imports.

export type StarTier = 0 | 1 | 2;

export interface GalaxyStar {
  /** Base normalized coordinates in [0, 1]. */
  readonly u: number;
  readonly v: number;
  /** Depth tier: 0 = far, 1 = mid, 2 = near. */
  readonly tier: StarTier;
  /** Texture variant index (0..2). */
  readonly variant: 0 | 1 | 2;
  /** Palette tint bucket (0 = cool white, 1 = cyan, 2 = amber, 3 = violet). */
  readonly tintIndex: 0 | 1 | 2 | 3;
  readonly baseAlpha: number;
  readonly sizePx: number;
  /** Dynamic spring-smoothed radial displacement in logical px (mutated in place). */
  dx: number;
  dy: number;
  vx: number;
  vy: number;
  /** Dynamic brightness boost in [0, 1] when near the cursor. */
  bright: number;
}

export interface GalaxyRipple {
  active: boolean;
  x: number;
  y: number;
  elapsedSec: number;
  readonly durationSec: number;
  radius: number;
  readonly maxRadius: number;
  alpha: number;
}

export interface GalaxyCursor {
  /** Whether the pointer is currently inside the canvas. */
  inside: boolean;
  targetX: number;
  targetY: number;
  /** Spring-smoothed cursor-light position in logical px. */
  x: number;
  y: number;
  vx: number;
  vy: number;
  /** Smoothed intensity in [0, 1]; eases out after idle timeout. */
  alpha: number;
}

export interface GalaxyState {
  width: number;
  height: number;
  timeSec: number;
  /** Accumulated resting-tier drift time in seconds (pauses during pointer interaction). */
  driftSec: number;
  /** Seconds elapsed since the last pointer movement or click. */
  idleSec: number;
  /** Normalized pointer position in [-1, 1], target for parallax. */
  targetNx: number;
  targetNy: number;
  /** Smoothed parallax factor in [-1, 1] per axis. */
  parallaxNx: number;
  parallaxNy: number;
  /** Computed layer offsets in logical px (far <= 4, mid <= 8, stars <= 12). */
  farParallaxX: number;
  farParallaxY: number;
  midParallaxX: number;
  midParallaxY: number;
  starParallaxX: number;
  starParallaxY: number;
  /** Slow resting translation drift in logical px (bounded). */
  farDriftX: number;
  farDriftY: number;
  midDriftX: number;
  midDriftY: number;
  /** True once all interactive star displacements & ripple have settled to rest. */
  starsSettled: boolean;
  /** True when interactive effects are enabled (toggleable for perf benchmarks). */
  effectsEnabled: boolean;
  readonly cursor: GalaxyCursor;
  readonly ripple: GalaxyRipple;
  readonly stars: readonly GalaxyStar[];
}

export interface GalaxyStepInput {
  readonly dt: number;
  readonly reducedMotion: boolean;
  readonly interacting: boolean;
}
