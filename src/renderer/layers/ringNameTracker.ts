// Keeps the ring names smooth (UI-8a). Each frame it solves the placement from that frame's scene (never from an
// earlier one), then eases the drawn offset toward the target with real, clamped elapsed time. Pure: the layer
// feeds it the scene, the time and the measured widths, and draws the answer. No Pixi, no clock, no DOM.
import type { Scene } from '../../engine';
import { nameAnchor, placeRingNames } from './ringNameLayout';
import { isEasing, restingMotion, stepNameMotion } from './ringNameMotion';
import type { NameMotion } from './ringNameMotion';

export interface TrackedName {
  readonly id: string;
  /** Bottom-centre anchor of the text at the drawn offset, in scene pixels. Sub-pixel on purpose. */
  readonly x: number;
  readonly y: number;
  /** The offset the solver wants, and the one that is drawn now. */
  readonly targetDeg: number;
  readonly shownDeg: number;
  readonly hidden: boolean;
}

export interface TrackerFrame {
  readonly names: readonly TrackedName[];
  /** True while any name is still easing, so the caller keeps frames coming until it settles. */
  readonly easing: boolean;
}

export class RingNameTracker {
  private readonly targets = new Map<string, number>();
  private readonly motions = new Map<string, NameMotion>();
  private lastMs: number | null = null;

  /** Forgets the ease state, for example after the layer was rebuilt. */
  reset(): void {
    this.targets.clear();
    this.motions.clear();
    this.lastMs = null;
  }

  update(
    scene: Scene,
    widthOf: (orbitId: string) => number,
    nowMs: number,
    reducedMotion: boolean,
  ): TrackerFrame {
    const dtMs = this.lastMs === null ? 0 : nowMs - this.lastMs;
    this.lastMs = nowMs;
    const placements = placeRingNames({ scene, widthOf, previous: this.targets });
    const radii = new Map(scene.orbits.map((orbit) => [orbit.id, orbit.radius] as const));
    const names: TrackedName[] = [];
    let easing = false;
    for (const placement of placements) {
      this.targets.set(placement.id, placement.offsetDeg);
      const known = this.motions.get(placement.id);
      const motion = known === undefined
        ? restingMotion(placement.offsetDeg)
        : stepNameMotion(known, placement.offsetDeg, dtMs, reducedMotion);
      this.motions.set(placement.id, motion);
      easing = easing || isEasing(motion);
      const anchor = nameAnchor(scene.hub, radii.get(placement.id) ?? 0, motion.shown);
      names.push({
        id: placement.id,
        x: anchor.x,
        y: anchor.y,
        targetDeg: placement.offsetDeg,
        shownDeg: motion.shown,
        hidden: placement.hidden,
      });
    }
    return { names, easing };
  }
}
