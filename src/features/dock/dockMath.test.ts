import { describe, expect, it } from 'vitest';
import {
  CARD_AIM_DWELL_MS,
  CARD_CLOSE_GRACE_MS,
  DOCK_CELL_DEFAULT_DIP,
  DOCK_CELL_MIN_DIP,
  DOCK_MAX_SCALE,
  DOCK_MAX_SWELL_DIP,
  computeDockWidthLayout,
  computeMagnification,
  createCardHoverState,
  movePinByOffset,
  moveToolbarIndex,
  pointInAimTriangle,
  reorderPins,
  stepCardHover,
} from './dockMath';

describe('dockMath magnification', () => {
  const centers = [20, 60, 100, 140, 180];

  it('produces cosine-squared +35% peak and +10 DIP swell centered on pointer', () => {
    const res = computeMagnification(centers, 100, 40, true, false);
    expect(res.scales[2]).toBeCloseTo(DOCK_MAX_SCALE, 4);
    expect(res.scales[1]).toBeCloseTo(res.scales[3]!, 4);
    expect(res.scales[1]!).toBeGreaterThan(1);
    expect(res.scales[1]!).toBeLessThan(DOCK_MAX_SCALE);
    // 2.0 slots away (80px) hits zero growth.
    expect(res.scales[0]).toBe(1);
    expect(res.scales[4]).toBe(1);
    expect(res.swellDip).toBeCloseTo(DOCK_MAX_SWELL_DIP, 2);
  });

  it('disables magnification under reduced motion, when turned off, or without pointer', () => {
    expect(computeMagnification(centers, 100, 40, true, true)).toEqual({
      scales: [1, 1, 1, 1, 1],
      swellDip: 0,
    });
    expect(computeMagnification(centers, 100, 40, false, false)).toEqual({
      scales: [1, 1, 1, 1, 1],
      swellDip: 0,
    });
    expect(computeMagnification(centers, null, 40, true, false)).toEqual({
      scales: [1, 1, 1, 1, 1],
      swellDip: 0,
    });
  });
});

describe('dockMath overflow layout', () => {
  it('uses 36 DIP cells when items fit, compresses to 28 DIP, then scrolls without exceeding work area', () => {
    const fit = computeDockWidthLayout(6, true, true, 1440);
    expect(fit.cellDip).toBe(DOCK_CELL_DEFAULT_DIP);
    expect(fit.scrollable).toBe(false);
    expect(fit.barWidthDip).toBeLessThanOrEqual(1424);

    const compressed = computeDockWidthLayout(24, true, true, 900);
    expect(compressed.cellDip).toBeGreaterThanOrEqual(DOCK_CELL_MIN_DIP);
    expect(compressed.cellDip).toBeLessThan(DOCK_CELL_DEFAULT_DIP);
    expect(compressed.scrollable).toBe(false);
    expect(compressed.barWidthDip).toBeLessThanOrEqual(884);

    const overflow = computeDockWidthLayout(40, true, true, 800);
    expect(overflow.cellDip).toBe(DOCK_CELL_MIN_DIP);
    expect(overflow.scrollable).toBe(true);
    expect(overflow.barWidthDip).toBe(784);
  });
});

describe('dockMath triangle-aim card hover hysteresis', () => {
  const cardRect = { left: 100, right: 320, bottom: 140 };

  it('detects diagonal pointer movement from dock button toward its open card', () => {
    // Button anchor at (210, 190), card bottom at y=140 spanning x=100..320.
    expect(pointInAimTriangle(180, 165, 210, 190, cardRect)).toBe(true);
    expect(pointInAimTriangle(130, 145, 210, 190, cardRect)).toBe(true);
    // Moving horizontally along the dock bar far outside the triangle is not aiming at the card.
    expect(pointInAimTriangle(60, 188, 210, 190, cardRect)).toBe(false);
    expect(pointInAimTriangle(380, 188, 210, 190, cardRect)).toBe(false);
  });

  it('opens after 300ms dwell, holds while aiming diagonally over neighbor, and closes after grace', () => {
    let s = createCardHoverState();
    s = stepCardHover(s, {
      type: 'hover-item',
      groupId: 'app-a',
      hasWindows: true,
      pointerX: 210,
      pointerY: 190,
      openCardRect: null,
      nowMs: 100,
    });
    s = stepCardHover(s, { type: 'tick', nowMs: 100 + CARD_AIM_DWELL_MS - 1 });
    expect(s.openGroupId).toBeNull();
    s = stepCardHover(s, { type: 'tick', nowMs: 100 + CARD_AIM_DWELL_MS });
    expect(s.openGroupId).toBe('app-a');

    // Grazing neighbor app-b inside the aim triangle does NOT switch or close app-a's card.
    s = stepCardHover(s, {
      type: 'hover-item',
      groupId: 'app-b',
      hasWindows: true,
      pointerX: 175,
      pointerY: 162,
      openCardRect: cardRect,
      nowMs: 450,
    });
    s = stepCardHover(s, { type: 'tick', nowMs: 800 });
    expect(s.openGroupId).toBe('app-a');

    // Entering the card clears any leave timer.
    s = stepCardHover(s, { type: 'enter-card' });
    s = stepCardHover(s, { type: 'leave-all', nowMs: 1000 });
    s = stepCardHover(s, { type: 'tick', nowMs: 1000 + CARD_CLOSE_GRACE_MS - 1 });
    expect(s.openGroupId).toBe('app-a');
    s = stepCardHover(s, { type: 'tick', nowMs: 1000 + CARD_CLOSE_GRACE_MS });
    expect(s.openGroupId).toBeNull();
  });
});

describe('dockMath pin ordering and toolbar navigation', () => {
  it('reorders pins immutably and ignores unknown keys', () => {
    const pins = ['apps:a', 'apps:b', 'apps:c'];
    expect(reorderPins(pins, 'apps:c', 'apps:a')).toEqual(['apps:c', 'apps:a', 'apps:b']);
    expect(pins).toEqual(['apps:a', 'apps:b', 'apps:c']);
    expect(reorderPins(pins, 'apps:missing', 'apps:a')).toBe(pins);
    expect(movePinByOffset(pins, 'apps:b', -1)).toEqual(['apps:b', 'apps:a', 'apps:c']);
    expect(movePinByOffset(pins, 'apps:a', -1)).toBe(pins);
  });

  it('wraps toolbar focus indices cleanly', () => {
    expect(moveToolbarIndex(0, -1, 4)).toBe(3);
    expect(moveToolbarIndex(3, 1, 4)).toBe(0);
    expect(moveToolbarIndex(0, 1, 0)).toBe(0);
  });
});
