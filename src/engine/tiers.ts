// Frame-rate tier selection (the project plan §1.7). Pure: the renderer asks which tier applies and sets its ticker.

export type FrameTier = 'interacting' | 'resting' | 'hidden' | 'static';

/** Target frames per second per tier. 0 means the ticker stops. */
export const FRAME_RATE_TIERS: Readonly<Record<FrameTier, number>> = {
  interacting: 60,
  resting: 20,
  hidden: 0,
  static: 0,
};

export interface TierInput {
  /** False when the window is hidden or occluded. */
  readonly visible: boolean;
  readonly reducedMotion: boolean;
  /** True while the pointer or keyboard focus is in use (Overlay state). */
  readonly interacting: boolean;
}

/** Reduced motion wins over visibility; visibility wins over interaction. */
export function selectTier(input: TierInput): FrameTier {
  if (input.reducedMotion) return 'static';
  if (!input.visible) return 'hidden';
  return input.interacting ? 'interacting' : 'resting';
}
