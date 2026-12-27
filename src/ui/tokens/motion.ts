// UI motion tokens: CSS strings and Framer Motion transitions, all derived from src/shared/motion.ts.
import { DURATIONS_MS, EASING_POINTS, SPRING_PRESETS } from '../../shared/motion';
import type { BezierEasingToken, DurationToken, SpringToken } from '../../shared/motion';

export { DURATIONS_MS, EASING_POINTS, SPRING_PRESETS };
export type { BezierEasingToken, DurationToken, SpringToken };

export function cssEasing(token: BezierEasingToken): string {
  return `cubic-bezier(${EASING_POINTS[token].join(', ')})`;
}

export function cssDuration(token: DurationToken): string {
  return `${DURATIONS_MS[token]}ms`;
}

/** Framer Motion transition for a duration token (seconds) and a bezier easing. */
export function tween(
  duration: DurationToken,
  easing: BezierEasingToken = 'standard',
): { readonly duration: number; readonly ease: readonly [number, number, number, number] } {
  const points = EASING_POINTS[easing];
  return { duration: DURATIONS_MS[duration] / 1000, ease: [points[0], points[1], points[2], points[3]] };
}

export function spring(token: SpringToken): { readonly type: 'spring'; readonly stiffness: number; readonly damping: number } {
  return { type: 'spring', ...SPRING_PRESETS[token] };
}
