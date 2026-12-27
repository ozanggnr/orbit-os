// Motion tokens, easing and spring math. Pure functions; no DOM, no clock.
import { DURATIONS_MS, EASING_POINTS, SPRING_PRESETS } from '../shared/motion';
import type { DurationToken } from '../shared/motion';
import { clamp01, clampDt } from './math';

// Motion constants have one source: src/shared/motion.ts. Re-exported so engine callers keep one import path.
export { DURATIONS_MS, SPRING_PRESETS };
export type { DurationToken };

export type Easing = (progress: number) => number;

const BISECTION_STEPS = 40;

function bezierAxis(p1: number, p2: number): (t: number) => number {
  const c = 3 * p1;
  const b = 3 * (p2 - p1) - c;
  const a = 1 - c - b;
  return (t) => ((a * t + b) * t + c) * t;
}

/** CSS-style cubic-bezier easing with endpoints fixed at (0,0) and (1,1). */
export function cubicBezier(x1: number, y1: number, x2: number, y2: number): Easing {
  const sampleX = bezierAxis(x1, x2);
  const sampleY = bezierAxis(y1, y2);
  return (input) => {
    if (input <= 0) return 0;
    if (input >= 1) return 1;
    let low = 0;
    let high = 1;
    let t = input;
    for (let step = 0; step < BISECTION_STEPS; step += 1) {
      t = (low + high) / 2;
      if (sampleX(t) < input) {
        low = t;
      } else {
        high = t;
      }
    }
    return sampleY(t);
  };
}

export const EASINGS = {
  linear: (progress: number): number => progress,
  standard: cubicBezier(...EASING_POINTS.standard),
  decelerate: cubicBezier(...EASING_POINTS.decelerate),
  accelerate: cubicBezier(...EASING_POINTS.accelerate),
} as const satisfies Record<string, Easing>;

export interface SpringConfig {
  readonly stiffness: number;
  readonly damping: number;
}

export interface SpringState {
  readonly position: number;
  readonly velocity: number;
}

/** Largest integration sub-step. Explicit Euler is unstable for stiff springs at MAX_DT_SECONDS. */
export const SPRING_SUBSTEP_SECONDS = 1 / 120;

function springSubstep(state: SpringState, target: number, seconds: number, config: SpringConfig): SpringState {
  const acceleration = -config.stiffness * (state.position - target) - config.damping * state.velocity;
  const velocity = state.velocity + acceleration * seconds;
  return { position: state.position + velocity * seconds, velocity };
}

/** Damped spring toward `target`, integrated in sub-steps of at most SPRING_SUBSTEP_SECONDS. dt is clamped. */
export function springStep(
  state: SpringState,
  target: number,
  dt: number,
  config: SpringConfig,
): SpringState {
  const seconds = clampDt(dt);
  if (seconds === 0) return state;
  const count = Math.ceil(seconds / SPRING_SUBSTEP_SECONDS);
  const subStep = seconds / count;
  let current = state;
  for (let index = 0; index < count; index += 1) {
    current = springSubstep(current, target, subStep, config);
  }
  return current;
}

/** Eased progress in [0, 1] for an elapsed time against a duration token. */
export function progressForElapsed(
  elapsedMs: number,
  token: DurationToken,
  easing: Easing = EASINGS.standard,
): number {
  return easing(clamp01(elapsedMs / DURATIONS_MS[token]));
}
