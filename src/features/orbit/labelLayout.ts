// Collision-aware placement of the persistent Favorites labels. Pure geometry; the caller owns the DOM.
// Allocation-free after construction: candidate rectangles are written into scratch fields, not new objects.

export type LabelSide = 'below' | 'above' | 'right' | 'left';

/** Sides tried in order. The first free one wins; when none is free the label is hidden (hover names it). */
export const LABEL_SIDES: readonly LabelSide[] = ['below', 'above', 'right', 'left'];

export interface LabelCircle {
  readonly x: number;
  readonly y: number;
  readonly size: number;
}

export interface LabelBounds {
  readonly width: number;
  readonly height: number;
  readonly hubX: number;
  readonly hubY: number;
  readonly hubRadius: number;
}

export interface LabelAnchor {
  readonly side: LabelSide;
  /** Anchor point the CSS transform of the side hangs from. */
  readonly x: number;
  readonly y: number;
}

const GAP_PX = 4;
const EDGE_MARGIN_PX = 4;
const HUB_CLEARANCE_PX = 6;

export function anchorFor(side: LabelSide, planet: LabelCircle, gap: number = GAP_PX): LabelAnchor {
  const half = planet.size / 2;
  switch (side) {
    case 'below':
      return { side, x: planet.x, y: planet.y + half + gap };
    case 'above':
      return { side, x: planet.x, y: planet.y - half - gap };
    case 'right':
      return { side, x: planet.x + half + gap, y: planet.y };
    default:
      return { side, x: planet.x - half - gap, y: planet.y };
  }
}

/** Left/top of the label box for an anchor and the box size. */
export function boxFor(anchor: LabelAnchor, w: number, h: number): { readonly left: number; readonly top: number } {
  switch (anchor.side) {
    case 'below':
      return { left: anchor.x - w / 2, top: anchor.y };
    case 'above':
      return { left: anchor.x - w / 2, top: anchor.y - h };
    case 'right':
      return { left: anchor.x, top: anchor.y - h / 2 };
    default:
      return { left: anchor.x - w, top: anchor.y - h / 2 };
  }
}

function hitsCircle(left: number, top: number, w: number, h: number, cx: number, cy: number, r: number): boolean {
  const nearestX = Math.max(left, Math.min(cx, left + w));
  const nearestY = Math.max(top, Math.min(cy, top + h));
  return (cx - nearestX) ** 2 + (cy - nearestY) ** 2 < r * r;
}

function hitsRect(aL: number, aT: number, aW: number, aH: number, bL: number, bT: number, bW: number, bH: number): boolean {
  return aL < bL + bW && bL < aL + aW && aT < bT + bH && bT < aT + aH;
}

export interface PlacedRect {
  left: number;
  top: number;
  w: number;
  h: number;
}

/**
 * Picks the first side whose box touches no other planet, the hub, the viewport edge or an already placed label.
 * `placed` is the caller's scratch list of boxes taken so far in this pass. Returns null when every side is blocked.
 */
export function pickLabelSide(
  planet: LabelCircle,
  w: number,
  h: number,
  others: readonly LabelCircle[],
  bounds: LabelBounds,
  placed: readonly PlacedRect[],
  placedCount: number,
  preferred: LabelSide | null,
  sides: readonly LabelSide[] = LABEL_SIDES,
): LabelSide | null {
  const tryOrder = (side: LabelSide): boolean => {
    const box = boxFor(anchorFor(side, planet), w, h);
    if (box.left < EDGE_MARGIN_PX || box.top < EDGE_MARGIN_PX) return false;
    if (box.left + w > bounds.width - EDGE_MARGIN_PX || box.top + h > bounds.height - EDGE_MARGIN_PX) return false;
    if (hitsCircle(box.left, box.top, w, h, bounds.hubX, bounds.hubY, bounds.hubRadius + HUB_CLEARANCE_PX)) return false;
    for (const other of others) {
      if (other === planet) continue;
      if (hitsCircle(box.left, box.top, w, h, other.x, other.y, other.size / 2 + GAP_PX)) return false;
    }
    for (let i = 0; i < placedCount; i += 1) {
      const p = placed[i]!;
      if (hitsRect(box.left, box.top, w, h, p.left - GAP_PX, p.top - GAP_PX, p.w + 2 * GAP_PX, p.h + 2 * GAP_PX)) return false;
    }
    return true;
  };
  if (preferred !== null && tryOrder(preferred)) return preferred;
  for (const side of sides) {
    if (tryOrder(side)) return side;
  }
  return null;
}
