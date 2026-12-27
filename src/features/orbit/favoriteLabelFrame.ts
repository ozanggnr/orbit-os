// Per-frame placement of the persistent Favorites labels (DOM, no React render). Re-solves sides every few
// frames because planets drift slowly, and only writes style/data attributes whose value changed.
import { anchorFor, pickLabelSide } from './labelLayout';
import type { LabelCircle, LabelSide, PlacedRect } from './labelLayout';
import type { RefObject } from 'react';
import type { Scene } from '../../engine';

const SOLVE_INTERVAL_FRAMES = 12;
const DEFAULT_GAP_PX = 4;

interface Measured {
  el: HTMLElement;
  title: string;
  w: number;
  h: number;
}

export interface LabelFrameState {
  frame: number;
  readonly sides: Map<string, LabelSide | null>;
  readonly measured: Map<string, Measured>;
  readonly placed: PlacedRect[];
  readonly circles: LabelCircle[];
}

export function createLabelFrameState(): LabelFrameState {
  return { frame: SOLVE_INTERVAL_FRAMES, sides: new Map(), measured: new Map(), placed: [], circles: [] };
}

function measure(state: LabelFrameState, id: string, el: HTMLElement): Measured {
  const title = el.dataset['label'] ?? '';
  const cached = state.measured.get(id);
  if (cached !== undefined && cached.el === el && cached.title === title) return cached;
  const next: Measured = { el, title, w: el.offsetWidth, h: el.offsetHeight };
  state.measured.set(id, next);
  return next;
}

function solve(state: LabelFrameState, labels: Map<string, HTMLSpanElement>, scene: Scene): void {
  state.circles.length = 0;
  for (const p of scene.planets) state.circles.push(p);
  let placedCount = 0;
  const bounds = { width: scene.width, height: scene.height, hubX: scene.hub.x, hubY: scene.hub.y, hubRadius: scene.hub.radius };
  for (const planet of scene.planets) {
    const el = labels.get(planet.id);
    if (el === undefined) continue;
    const m = measure(state, planet.id, el);
    const preferred = state.sides.get(planet.id) ?? null;
    const side = pickLabelSide(planet, m.w, m.h, state.circles, bounds, state.placed, placedCount, preferred);
    state.sides.set(planet.id, side);
    if (side === null) continue;
    const a = anchorFor(side, planet, DEFAULT_GAP_PX);
    const slot = state.placed[placedCount] ?? { left: 0, top: 0, w: 0, h: 0 };
    slot.left = side === 'right' ? a.x : side === 'left' ? a.x - m.w : a.x - m.w / 2;
    slot.top = side === 'above' ? a.y - m.h : side === 'below' ? a.y : a.y - m.h / 2;
    slot.w = m.w;
    slot.h = m.h;
    state.placed[placedCount] = slot;
    placedCount += 1;
  }
}

/**
 * Moves each Favorites label beside its planet. A label hides when no side is free or when the hover tooltip
 * already names its planet. A label with no free side comes back while its planet has keyboard focus (the
 * tooltip is hover-only), drawn raised over its neighbours; hover on such a planet shows the tooltip instead.
 */
export function positionFavoriteLabels(
  stateRef: RefObject<LabelFrameState>,
  labelsRef: RefObject<Map<string, HTMLSpanElement>>,
  scene: Scene,
  hoverId: string | null,
): void {
  const state = stateRef.current;
  const labels = labelsRef.current;
  if (labels.size === 0) return;
  state.frame += 1;
  if (state.frame >= SOLVE_INTERVAL_FRAMES) {
    state.frame = 0;
    solve(state, labels, scene);
  }
  for (const planet of scene.planets) {
    const label = labels.get(planet.id);
    if (label === undefined) continue;
    const side = state.sides.get(planet.id) ?? 'below';
    const noFreeSide = state.sides.get(planet.id) === null;
    const revealed = noFreeSide && planet.state === 'focus';
    const hidden = hoverId === planet.id || (noFreeSide && !revealed);
    const a = anchorFor(side, planet, DEFAULT_GAP_PX);
    const x = `${Math.round(a.x)}px`;
    const y = `${Math.round(a.y)}px`;
    if (label.style.left !== x) label.style.left = x;
    if (label.style.top !== y) label.style.top = y;
    if (label.dataset['side'] !== side) label.dataset['side'] = side;
    const nextRevealed = revealed ? 'true' : 'false';
    if (label.dataset['revealed'] !== nextRevealed) label.dataset['revealed'] = nextRevealed;
    const nextOpacity = hidden ? '0' : '1';
    if (label.style.opacity !== nextOpacity) label.style.opacity = nextOpacity;
  }
}
