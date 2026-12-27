// Where the canvas ring names ("FAVORITES", "FREQUENT", "DAY") and the Day ring hour labels sit.
// Pure geometry, no Pixi: rings.ts feeds it the Scene and measured text widths and draws the answer.
// A name slides along its ring to the nearest spot that no planet, the hub, another name, an hour label,
// the command bar or the window edge covers. When no such spot exists the name is hidden, not drawn
// under a planet; the caller shows it again while one of that orbit's planets is hovered or focused.
import type { Scene, ScenePlanet } from '../../engine';
import { PLANET_REACH_SHARE } from './planetMetrics';

export const RING_NAME_FONT_PX = 11;
export const RING_NAME_HALF_HEIGHT_PX = 8;
/** Measured widths can be wrong before the font loads; a name is never assumed narrower than this. */
export const RING_NAME_CHAR_WIDTH_PX = 9;
export const RING_NAME_SIDE_PAD_PX = 4;
/** Distance the name sits above the ring line. */
export const RING_NAME_LIFT_PX = 4;
/** Hour labels sit this far outside the Day ring. */
export const HOUR_LABEL_OFFSET_PX = 16;
export const HOUR_LABEL_HALF_WIDTH_PX = 9;
export const HOUR_LABEL_HALF_HEIGHT_PX = 8;
export const DAY_HOURS: readonly number[] = [6, 9, 12, 15, 18, 21];

const CLEARANCE_PX = 4;
/**
 * A name that already sits in a spot keeps it while planets stay this close or closer. A new spot needs the full
 * clearance, so a planet that drifts at the edge of the band cannot make a name flip back and forth.
 */
const HOLD_CLEARANCE_PX = 0;
const EDGE_MARGIN_PX = 4;
const STEP_DEG = 6;
const MAX_OFFSET_DEG = 120;
/** Bottom-left command bar (ShellLayout.module.css .commandBar): its pill, gear and the space-3 inset. */
export const COMMAND_BAR_WIDTH_PX = 368;
export const COMMAND_BAR_HEIGHT_PX = 80;

export interface Rect {
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
}

export interface RingNamePlacement {
  readonly id: string;
  /** Bottom-centre anchor of the text, in scene pixels. */
  readonly x: number;
  readonly y: number;
  readonly offsetDeg: number;
  /** True when no free spot exists; the caller draws nothing unless the orbit is hovered or focused. */
  readonly hidden: boolean;
  readonly rect: Rect;
}

export interface RingNameInput {
  readonly scene: Scene;
  /** Width of the drawn name for an orbit id, in px. Never trusted below the character estimate. */
  readonly widthOf: (orbitId: string) => number;
  /** Offsets chosen last time, to keep a name still while its spot stays free. */
  readonly previous: ReadonlyMap<string, number>;
}

export function ringNameWidth(orbitId: string, measured: number): number {
  return Math.max(measured, orbitId.length * RING_NAME_CHAR_WIDTH_PX);
}

export function commandBarRect(height: number): Rect {
  return { left: 0, top: height - COMMAND_BAR_HEIGHT_PX, right: COMMAND_BAR_WIDTH_PX, bottom: height };
}

/** Centres of the Day ring hour labels, or an empty list when the Day ring is not shown. */
export function hourLabelRects(scene: Scene): Rect[] {
  const day = scene.orbits.find((orbit) => orbit.positioning === 'clock' && orbit.radius > 0);
  if (day === undefined) return [];
  const radius = day.radius + HOUR_LABEL_OFFSET_PX;
  return DAY_HOURS.map((hour) => {
    const angle = -Math.PI / 2 + (hour / 24) * Math.PI * 2;
    const x = scene.hub.x + radius * Math.cos(angle);
    const y = scene.hub.y + radius * Math.sin(angle);
    return { left: x - HOUR_LABEL_HALF_WIDTH_PX, top: y - HOUR_LABEL_HALF_HEIGHT_PX, right: x + HOUR_LABEL_HALF_WIDTH_PX, bottom: y + HOUR_LABEL_HALF_HEIGHT_PX };
  });
}

export function rectsOverlap(a: Rect, b: Rect, gap = 0): boolean {
  return a.left < b.right + gap && a.right > b.left - gap && a.top < b.bottom + gap && a.bottom > b.top - gap;
}

export function rectHitsCircle(rect: Rect, x: number, y: number, radius: number): boolean {
  const nearestX = Math.max(rect.left, Math.min(x, rect.right));
  const nearestY = Math.max(rect.top, Math.min(y, rect.bottom));
  return (x - nearestX) ** 2 + (y - nearestY) ** 2 < radius * radius;
}

/** Radius of the circle a planet's drawing can reach, including hover, focus ring and badge. */
export function planetReachPx(planet: Pick<ScenePlanet, 'size'>): number {
  return planet.size * PLANET_REACH_SHARE;
}

/** Bottom-centre anchor of a name at an offset (degrees from the top of its ring). Pure geometry, any offset. */
export function nameAnchor(hub: { readonly x: number; readonly y: number }, radius: number, offsetDeg: number): { x: number; y: number } {
  const angle = (-90 + offsetDeg) * (Math.PI / 180);
  return { x: hub.x + radius * Math.cos(angle), y: hub.y + radius * Math.sin(angle) - RING_NAME_LIFT_PX };
}

function nameRect(scene: Scene, radius: number, halfWidth: number, offsetDeg: number): { rect: Rect; x: number; y: number } {
  const angle = (-90 + offsetDeg) * (Math.PI / 180);
  const x = scene.hub.x + radius * Math.cos(angle);
  const anchorY = scene.hub.y + radius * Math.sin(angle) - RING_NAME_LIFT_PX;
  return {
    x,
    y: anchorY,
    rect: { left: x - halfWidth, top: anchorY - 2 * RING_NAME_HALF_HEIGHT_PX, right: x + halfWidth, bottom: anchorY },
  };
}

function isFree(scene: Scene, rect: Rect, placed: readonly Rect[], fixed: readonly Rect[], clearance = CLEARANCE_PX): boolean {
  if (rect.left < EDGE_MARGIN_PX || rect.top < EDGE_MARGIN_PX) return false;
  if (rect.right > scene.width - EDGE_MARGIN_PX || rect.bottom > scene.height - EDGE_MARGIN_PX) return false;
  if (rectHitsCircle(rect, scene.hub.x, scene.hub.y, scene.hub.radius + clearance)) return false;
  for (const planet of scene.planets) {
    if (planet.presence <= 0) continue;
    if (rectHitsCircle(rect, planet.x, planet.y, planetReachPx(planet) + clearance)) return false;
  }
  for (const other of placed) if (rectOverlapsGap(rect, other)) return false;
  for (const other of fixed) if (rectOverlapsGap(rect, other)) return false;
  return true;
}

function rectOverlapsGap(a: Rect, b: Rect): boolean {
  return rectsOverlap(a, b, CLEARANCE_PX / 2);
}

/** Free offset nearest the top, trying the previous one first so a settled name does not jitter. */
function chooseOffset(scene: Scene, radius: number, halfWidth: number, previous: number | undefined, placed: readonly Rect[], fixed: readonly Rect[]): number | null {
  if (previous !== undefined && isFree(scene, nameRect(scene, radius, halfWidth, previous).rect, placed, fixed, HOLD_CLEARANCE_PX)) return previous;
  for (let step = 0; step * STEP_DEG <= MAX_OFFSET_DEG; step += 1) {
    const magnitude = step * STEP_DEG;
    if (isFree(scene, nameRect(scene, radius, halfWidth, magnitude).rect, placed, fixed)) return magnitude;
    if (magnitude !== 0 && isFree(scene, nameRect(scene, radius, halfWidth, -magnitude).rect, placed, fixed)) return -magnitude;
  }
  return null;
}

/**
 * Changes whenever the set of planets that can cover a name changes (a planet appears, disappears or the
 * window resizes), not while planets only drift. The caller re-places names on a new signature at once and on
 * a timer while planets drift; without it a name placed on the first frame, while every planet is still
 * fading in, stays under a planet once the ticker goes idle.
 */
export function placementSignature(scene: Scene): number {
  let visible = 0;
  for (const planet of scene.planets) if (planet.presence > 0) visible += 1;
  return visible + scene.orbits.length * 1_000 + Math.round(scene.width) * 1_000_000 + Math.round(scene.height) * 1_000_000_000;
}

/** Places every visible orbit name. Names are placed from the innermost ring out, each avoiding the earlier ones. */
export function placeRingNames(input: RingNameInput): RingNamePlacement[] {
  const { scene } = input;
  const fixed: Rect[] = [...hourLabelRects(scene), commandBarRect(scene.height)];
  const placed: Rect[] = [];
  const result: RingNamePlacement[] = [];
  for (const orbit of scene.orbits) {
    if (orbit.radius <= 0) continue;
    const halfWidth = ringNameWidth(orbit.id, input.widthOf(orbit.id)) / 2 + RING_NAME_SIDE_PAD_PX;
    const chosen = chooseOffset(scene, orbit.radius, halfWidth, input.previous.get(orbit.id), placed, fixed);
    const offsetDeg = chosen ?? 0;
    const spot = nameRect(scene, orbit.radius, halfWidth, offsetDeg);
    if (chosen !== null) placed.push(spot.rect);
    result.push({ id: orbit.id, x: spot.x, y: spot.y, offsetDeg, hidden: chosen === null, rect: spot.rect });
  }
  return result;
}
