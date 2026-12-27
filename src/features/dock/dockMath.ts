// Pure TypeScript math and state machines for the UI-4 bottom dock (ADR-0026).
// Zero React, DOM, Pixi, Tauri, or IPC imports; injected monotonic clock for deterministic tests.

export const DOCK_BAR_THICKNESS_DIP = 48;
export const DOCK_RADIUS_DIP = 14;
export const DOCK_CELL_DEFAULT_DIP = 36;
export const DOCK_CELL_MIN_DIP = 28;
export const DOCK_GAP_DIP = 4;
export const DOCK_PADDING_X_DIP = 8;
export const DOCK_BATTERY_WIDTH_DIP = 64;
export const DOCK_SEPARATOR_WIDTH_DIP = 13;
export const DOCK_EDGE_MARGIN_DIP = 16;

export const DOCK_MAGNIFY_REACH_SLOTS = 2.0;
export const DOCK_MAX_SCALE = 1.35;
export const DOCK_MAX_SWELL_DIP = 10;

export const CARD_AIM_DWELL_MS = 300;
export const CARD_CLOSE_GRACE_MS = 360;

export interface MagnificationResult {
  readonly scales: readonly number[];
  readonly swellDip: number;
}

/**
 * Cosine-squared lens magnification centered on `pointerX` along the dock axis:
 * peak +35% growth (`1.35x`) with 2.0-slot reach and up to +10 DIP dock thickness swell.
 * Disabled when `!enabled`, `reducedMotion`, or `pointerX === null`.
 */
export function computeMagnification(
  centersX: readonly number[],
  pointerX: number | null,
  slotPitchPx: number,
  enabled: boolean,
  reducedMotion: boolean,
): MagnificationResult {
  if (!enabled || reducedMotion || pointerX === null || centersX.length === 0 || slotPitchPx <= 0) {
    return { scales: centersX.map(() => 1), swellDip: 0 };
  }
  const reachPx = slotPitchPx * DOCK_MAGNIFY_REACH_SLOTS;
  let maxFactor = 0;
  const scales = centersX.map((cx) => {
    const norm = Math.abs(pointerX - cx) / reachPx;
    if (norm >= 1) return 1;
    const c = Math.cos((Math.PI / 2) * norm);
    const factor = c * c;
    if (factor > maxFactor) maxFactor = factor;
    return Number((1 + (DOCK_MAX_SCALE - 1) * factor).toFixed(4));
  });
  const swellDip = Number((DOCK_MAX_SWELL_DIP * maxFactor).toFixed(2));
  return { scales, swellDip };
}

export interface DockWidthLayout {
  readonly cellDip: number;
  readonly barWidthDip: number;
  readonly scrollable: boolean;
}

/**
 * Fits dock items inside `workAreaWidthDip - 16`: compresses cells from 36 DIP down to 28 DIP,
 * then caps bar width and enables horizontal scrolling so the dock never exceeds the work area.
 */
export function computeDockWidthLayout(
  itemCount: number,
  hasSeparator: boolean,
  hasBattery: boolean,
  workAreaWidthDip: number,
): DockWidthLayout {
  const maxBarWidth = Math.max(120, Math.floor(workAreaWidthDip - DOCK_EDGE_MARGIN_DIP));
  const fixedExtras =
    DOCK_PADDING_X_DIP * 2 +
    (hasSeparator ? DOCK_SEPARATOR_WIDTH_DIP : 0) +
    (hasBattery ? DOCK_BATTERY_WIDTH_DIP : 0);
  const count = Math.max(itemCount, 1);
  const gaps = Math.max(count - 1, 0) * DOCK_GAP_DIP;
  const availableForCells = Math.max(DOCK_CELL_MIN_DIP, maxBarWidth - fixedExtras - gaps);
  const naturalWidth = fixedExtras + gaps + count * DOCK_CELL_DEFAULT_DIP;
  if (naturalWidth <= maxBarWidth) {
    return { cellDip: DOCK_CELL_DEFAULT_DIP, barWidthDip: naturalWidth, scrollable: false };
  }
  const compressedCell = Math.floor(availableForCells / count);
  if (compressedCell >= DOCK_CELL_MIN_DIP) {
    return {
      cellDip: compressedCell,
      barWidthDip: fixedExtras + gaps + count * compressedCell,
      scrollable: false,
    };
  }
  return { cellDip: DOCK_CELL_MIN_DIP, barWidthDip: maxBarWidth, scrollable: true };
}

export interface AimRect {
  readonly left: number;
  readonly right: number;
  readonly bottom: number;
}

function cross2d(ax: number, ay: number, bx: number, by: number, px: number, py: number): number {
  return (bx - ax) * (py - ay) - (by - ay) * (px - ax);
}

/**
 * Geometric triangle-aim test: returns true when `(px, py)` lies inside the triangle formed by the
 * anchor point on the dock button `(originX, originY)` and the bottom edge of the open card above it.
 */
export function pointInAimTriangle(
  px: number,
  py: number,
  originX: number,
  originY: number,
  card: AimRect,
): boolean {
  if (py > originY + 2 || py < card.bottom - 2) return false;
  const pad = 6;
  const lx = card.left - pad;
  const rx = card.right + pad;
  const by = card.bottom;
  const c1 = cross2d(originX, originY, lx, by, px, py);
  const c2 = cross2d(lx, by, rx, by, px, py);
  const c3 = cross2d(rx, by, originX, originY, px, py);
  const hasNeg = c1 < 0 || c2 < 0 || c3 < 0;
  const hasPos = c1 > 0 || c2 > 0 || c3 > 0;
  return !(hasNeg && hasPos);
}

export interface CardHoverState {
  readonly openGroupId: string | null;
  readonly pendingGroupId: string | null;
  readonly pendingSinceMs: number | null;
  readonly leaveSinceMs: number | null;
  readonly anchorX: number | null;
  readonly anchorY: number | null;
}

export type CardHoverEvent =
  | {
      readonly type: 'hover-item';
      readonly groupId: string | null;
      readonly hasWindows: boolean;
      readonly pointerX: number;
      readonly pointerY: number;
      readonly openCardRect: AimRect | null;
      readonly nowMs: number;
    }
  | { readonly type: 'enter-card' }
  | { readonly type: 'leave-all'; readonly nowMs: number }
  | { readonly type: 'tick'; readonly nowMs: number }
  | { readonly type: 'open-immediate'; readonly groupId: string; readonly anchorX: number; readonly anchorY: number }
  | { readonly type: 'close' };

export function createCardHoverState(): CardHoverState {
  return {
    openGroupId: null,
    pendingGroupId: null,
    pendingSinceMs: null,
    leaveSinceMs: null,
    anchorX: null,
    anchorY: null,
  };
}

export function stepCardHover(state: CardHoverState, event: CardHoverEvent): CardHoverState {
  switch (event.type) {
    case 'close':
      return createCardHoverState();
    case 'open-immediate':
      return {
        openGroupId: event.groupId,
        pendingGroupId: null,
        pendingSinceMs: null,
        leaveSinceMs: null,
        anchorX: event.anchorX,
        anchorY: event.anchorY,
      };
    case 'enter-card':
      return { ...state, pendingGroupId: null, pendingSinceMs: null, leaveSinceMs: null };
    case 'leave-all':
      if (state.openGroupId === null) {
        return { ...state, pendingGroupId: null, pendingSinceMs: null };
      }
      return {
        ...state,
        pendingGroupId: null,
        pendingSinceMs: null,
        leaveSinceMs: state.leaveSinceMs ?? event.nowMs,
      };
    case 'hover-item': {
      // Moving diagonally from the open item toward its card keeps the open card alive.
      if (
        state.openGroupId !== null &&
        event.groupId !== state.openGroupId &&
        state.anchorX !== null &&
        state.anchorY !== null &&
        event.openCardRect !== null &&
        pointInAimTriangle(event.pointerX, event.pointerY, state.anchorX, state.anchorY, event.openCardRect)
      ) {
        return { ...state, leaveSinceMs: null };
      }
      if (event.groupId === null || !event.hasWindows) {
        return state.openGroupId !== null
          ? { ...state, pendingGroupId: null, pendingSinceMs: null, leaveSinceMs: state.leaveSinceMs ?? event.nowMs }
          : { ...state, pendingGroupId: null, pendingSinceMs: null };
      }
      if (event.groupId === state.openGroupId) {
        return {
          ...state,
          pendingGroupId: null,
          pendingSinceMs: null,
          leaveSinceMs: null,
          anchorX: event.pointerX,
          anchorY: event.pointerY,
        };
      }
      if (state.pendingGroupId === event.groupId) {
        return { ...state, leaveSinceMs: null };
      }
      return {
        ...state,
        pendingGroupId: event.groupId,
        pendingSinceMs: event.nowMs,
        leaveSinceMs: null,
        anchorX: event.pointerX,
        anchorY: event.pointerY,
      };
    }
    case 'tick': {
      if (
        state.pendingGroupId !== null &&
        state.pendingSinceMs !== null &&
        event.nowMs - state.pendingSinceMs >= CARD_AIM_DWELL_MS
      ) {
        return {
          ...state,
          openGroupId: state.pendingGroupId,
          pendingGroupId: null,
          pendingSinceMs: null,
          leaveSinceMs: null,
        };
      }
      if (
        state.openGroupId !== null &&
        state.leaveSinceMs !== null &&
        event.nowMs - state.leaveSinceMs >= CARD_CLOSE_GRACE_MS
      ) {
        return createCardHoverState();
      }
      return state;
    }
  }
}

/** Immutable drag-reorder of pinned keys. Ignores keys not present in `pins`. */
export function reorderPins(pins: readonly string[], fromKey: string, toKey: string): readonly string[] {
  if (fromKey === toKey) return pins;
  const fromIdx = pins.indexOf(fromKey);
  const toIdx = pins.indexOf(toKey);
  if (fromIdx < 0 || toIdx < 0) return pins;
  const next = [...pins];
  const [moved] = next.splice(fromIdx, 1);
  if (moved === undefined) return pins;
  next.splice(toIdx, 0, moved);
  return next;
}

/** Moves a pinned key by `-1` (earlier) or `+1` (later). */
export function movePinByOffset(pins: readonly string[], key: string, delta: -1 | 1): readonly string[] {
  const idx = pins.indexOf(key);
  const target = idx + delta;
  if (idx < 0 || target < 0 || target >= pins.length) return pins;
  const targetKey = pins[target];
  return targetKey === undefined ? pins : reorderPins(pins, key, targetKey);
}

/** Wrapping toolbar arrow-key navigation. */
export function moveToolbarIndex(current: number, delta: number, total: number): number {
  if (total <= 0) return 0;
  return ((current + delta) % total + total) % total;
}
