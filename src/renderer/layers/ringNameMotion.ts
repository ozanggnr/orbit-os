// How a ring name moves when its placement changes (UI-8a). Pure: no Pixi, no clock of its own.
// The solver in ringNameLayout.ts picks a target offset along the ring every frame. This file turns a change of target
// into a short ease, driven by real elapsed time (clamped), so a name glides to its new spot instead of jumping, and
// a stalled frame cannot throw it across the ring. Reduced motion has no ease: the name is where the solver says.

/** A placement change takes this long. Inside the 120 to 160 ms range of the UI-8a brief. */
export const NAME_EASE_MS = 140;
/** One step never counts for more than this, so a long stall does not finish an ease in one frame. */
export const MAX_STEP_MS = 50;

export interface NameMotion {
  /** Offset in degrees that is drawn now. */
  readonly shown: number;
  readonly from: number;
  readonly to: number;
  readonly elapsedMs: number;
}

export function restingMotion(offsetDeg: number): NameMotion {
  return { shown: offsetDeg, from: offsetDeg, to: offsetDeg, elapsedMs: NAME_EASE_MS };
}

export function isEasing(motion: NameMotion): boolean {
  return motion.elapsedMs < NAME_EASE_MS && motion.shown !== motion.to;
}

/** Starts and ends slowly, so a name does not leap on the first frame of a flip. */
function easeInOutCubic(t: number): number {
  return t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2;
}

/**
 * One step. A new target starts an ease from where the name is drawn now, never from where it was meant to be, so
 * the path stays continuous even when the target changes in the middle of an ease.
 */
export function stepNameMotion(
  motion: NameMotion,
  targetDeg: number,
  dtMs: number,
  reducedMotion: boolean,
): NameMotion {
  if (reducedMotion) return restingMotion(targetDeg);
  const base = targetDeg === motion.to ? motion : { shown: motion.shown, from: motion.shown, to: targetDeg, elapsedMs: 0 };
  const step = Math.min(Math.max(dtMs, 0), MAX_STEP_MS);
  const elapsedMs = Math.min(NAME_EASE_MS, base.elapsedMs + step);
  const progress = elapsedMs / NAME_EASE_MS;
  const shown = progress >= 1 ? base.to : base.from + (base.to - base.from) * easeInOutCubic(progress);
  return { shown, from: base.from, to: base.to, elapsedMs };
}
