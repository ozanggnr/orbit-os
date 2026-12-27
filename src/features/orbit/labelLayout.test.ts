import { describe, expect, it } from 'vitest';
import { anchorFor, boxFor, pickLabelSide } from './labelLayout';
import type { LabelBounds, LabelCircle, PlacedRect } from './labelLayout';

const BOUNDS: LabelBounds = { width: 1000, height: 700, hubX: 500, hubY: 350, hubRadius: 72 };
const W = 80;
const H = 16;
const planet = (x: number, y: number, size = 44): LabelCircle => ({ x, y, size });

describe('pickLabelSide', () => {
  it('prefers below when nothing is near', () => {
    const p = planet(200, 200);
    expect(pickLabelSide(p, W, H, [p], BOUNDS, [], 0, null)).toBe('below');
  });

  it('moves above when a neighbour sits under the planet', () => {
    const p = planet(200, 200);
    const below = planet(200, 262);
    expect(pickLabelSide(p, W, H, [p, below], BOUNDS, [], 0, null)).toBe('above');
  });

  it('avoids the hub lens', () => {
    const p = planet(500, 250);
    const side = pickLabelSide(p, W, H, [p], BOUNDS, [], 0, null);
    expect(side).toBe('above');
  });

  it('keeps the preferred side while it is still free', () => {
    const p = planet(200, 200);
    expect(pickLabelSide(p, W, H, [p], BOUNDS, [], 0, 'right')).toBe('right');
  });

  it('skips a side taken by an already placed label', () => {
    const p = planet(200, 200);
    const taken: PlacedRect[] = [{ left: 160, top: 226, w: W, h: H }];
    expect(pickLabelSide(p, W, H, [p], BOUNDS, taken, 1, null)).toBe('above');
  });

  it('stays inside the viewport', () => {
    const p = planet(30, 200);
    const side = pickLabelSide(p, W, H, [p], BOUNDS, [], 0, null);
    const box = boxFor(anchorFor(side ?? 'below', p), W, H);
    expect(box.left).toBeGreaterThanOrEqual(4);
  });

  it('returns null when every side is blocked', () => {
    const p = planet(200, 200);
    const ring = [planet(200, 262), planet(200, 138), planet(270, 200), planet(130, 200)];
    expect(pickLabelSide(p, W, H, [p, ...ring], BOUNDS, [], 0, null)).toBeNull();
  });
});
