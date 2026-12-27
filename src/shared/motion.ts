// Single source of motion constants (the project plan §1.6). No imports: engine/ and ui/tokens/ both read this file.

/** Duration tokens in milliseconds. */
/** `instant` is for press feedback; `fast` for state changes; `base` for enters; `slow` for large moves. */
export const DURATIONS_MS = { instant: 80, fast: 120, lyric: 160, base: 200, slow: 320 } as const;
export type DurationToken = keyof typeof DURATIONS_MS;

/** Control points (x1, y1, x2, y2) of the cubic-bezier easings. `linear` has none. */
export type BezierPoints = readonly [x1: number, y1: number, x2: number, y2: number];

export const EASING_POINTS = {
  standard: [0.2, 0, 0, 1],
  decelerate: [0, 0, 0, 1],
  accelerate: [0.3, 0, 1, 1],
} as const satisfies Record<string, BezierPoints>;
export type BezierEasingToken = keyof typeof EASING_POINTS;

export interface SpringPreset {
  readonly stiffness: number;
  readonly damping: number;
}

export const SPRING_PRESETS = {
  gentle: { stiffness: 120, damping: 20 },
  snappy: { stiffness: 300, damping: 30 },
} as const satisfies Record<string, SpringPreset>;
export type SpringToken = keyof typeof SPRING_PRESETS;
