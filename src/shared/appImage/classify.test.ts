import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  BACKING_DARK,
  BACKING_LIGHT,
  DARK_LUMINANCE,
  LIGHT_LUMINANCE,
  MIN_CONTRAST,
  backingColor,
  classifyRgba,
  contrastRatio,
  pickBacking,
  relativeLuminance,
} from './classify';
import { classifyBitmap, resetClassifyScratchCanvas } from './compose';

const SIZE = 16;

/** A SIZE x SIZE bitmap; `paint` returns RGBA for a pixel. */
function bitmap(paint: (x: number, y: number) => readonly [number, number, number, number]): Uint8Array {
  const bytes = new Uint8Array(SIZE * SIZE * 4);
  for (let y = 0; y < SIZE; y += 1) {
    for (let x = 0; x < SIZE; x += 1) bytes.set(paint(x, y), (y * SIZE + x) * 4);
  }
  return bytes;
}

const inside = (x: number, y: number): boolean => x >= 3 && x < 13 && y >= 3 && y < 13;

describe('classifyRgba', () => {
  it('keeps a black silhouette on a transparent background and gives it a light backing', () => {
    const black = bitmap((x, y) => (inside(x, y) ? [0, 0, 0, 255] : [0, 0, 0, 0]));
    const verdict = classifyRgba(black);
    expect(verdict.usable).toBe(true);
    expect(verdict.stats.nearBlackShare).toBe(1);
    expect(verdict.backing).toBe('light');
  });

  it('keeps a white glyph on a transparent background and gives it a dark backing', () => {
    const white = bitmap((x, y) => (inside(x, y) ? [255, 255, 255, 255] : [0, 0, 0, 0]));
    const verdict = classifyRgba(white);
    expect(verdict.usable).toBe(true);
    expect(verdict.backing).toBe('dark');
  });

  it('refuses an icon whose alpha is zero everywhere', () => {
    const empty = bitmap(() => [200, 100, 50, 0]);
    expect(classifyRgba(empty).usable).toBe(false);
    expect(classifyRgba(empty).stats.coverage).toBe(0);
  });

  it('refuses a flat opaque tile of one colour', () => {
    const tile = bitmap(() => [20, 20, 20, 255]);
    expect(classifyRgba(tile).usable).toBe(false);
  });

  it('refuses a speck that covers less than 8% of the tile', () => {
    const speck = bitmap((x, y) => (x < 4 && y < 4 ? [255, 120, 0, 255] : [0, 0, 0, 0]));
    const verdict = classifyRgba(speck);
    expect(verdict.stats.coverage).toBeLessThan(0.08);
    expect(verdict.usable).toBe(false);
  });

  it('accepts a colourful icon', () => {
    const colourful = bitmap((x, y) => (inside(x, y) ? [(x * 40) % 256, (y * 40) % 256, 180, 255] : [0, 0, 0, 0]));
    const verdict = classifyRgba(colourful);
    expect(verdict.usable).toBe(true);
    expect(verdict.stats.variance).toBeGreaterThan(40);
  });

  it('survives an empty or tiny bitmap', () => {
    expect(classifyRgba(new Uint8Array(0)).usable).toBe(false);
    expect(classifyRgba(new Uint8Array([10, 20, 30, 255])).usable).toBe(false);
  });

  it('ignores half-transparent anti-aliasing when it measures the opaque pixels', () => {
    const soft = bitmap((x, y) => (inside(x, y) ? [255, 255, 255, 255] : [0, 0, 0, 90]));
    expect(classifyRgba(soft).stats.coverage).toBeCloseTo(100 / 256, 5);
  });
});

describe('backing choice', () => {
  it('gives at least 3:1 against the chosen backing for every mean luminance', () => {
    for (let step = 0; step <= 100; step += 1) {
      const luminance = step / 100;
      const backing = pickBacking(luminance);
      const against = backing === 'light' ? LIGHT_LUMINANCE : DARK_LUMINANCE;
      expect(contrastRatio(luminance, against)).toBeGreaterThanOrEqual(MIN_CONTRAST);
    }
  });

  it('uses the two backing colours', () => {
    expect(backingColor('light')).toBe(BACKING_LIGHT);
    expect(backingColor('dark')).toBe(BACKING_DARK);
    expect(relativeLuminance(255, 255, 255)).toBeCloseTo(1, 5);
    expect(relativeLuminance(0, 0, 0)).toBe(0);
  });
});

describe('classifyBitmap reused scratch canvas parity', () => {
  afterEach(() => {
    resetClassifyScratchCanvas();
    vi.restoreAllMocks();
  });

  it('produces identical verdicts to classifyRgba across fixtures in any order without leaking pixels', () => {
    const fixtures = [
      bitmap((x, y) => (inside(x, y) ? [0, 0, 0, 255] : [0, 0, 0, 0])),
      bitmap((x, y) => (inside(x, y) ? [255, 255, 255, 255] : [0, 0, 0, 0])),
      bitmap(() => [200, 100, 50, 0]),
      bitmap(() => [20, 20, 20, 255]),
      bitmap((x, y) => (x < 4 && y < 4 ? [255, 120, 0, 255] : [0, 0, 0, 0])),
      bitmap((x, y) => (inside(x, y) ? [(x * 40) % 256, (y * 40) % 256, 180, 255] : [0, 0, 0, 0])),
    ];
    let createdCanvases = 0;
    let activePixels = new Uint8ClampedArray(48 * 48 * 4);
    const fakeCtx = {
      canvas: { width: 48, height: 48 },
      clearRect: () => {
        activePixels = new Uint8ClampedArray(48 * 48 * 4);
      },
      drawImage: (source: unknown) => {
        const bytes = source as Uint8Array;
        activePixels = new Uint8ClampedArray(bytes);
      },
      getImageData: () => ({ data: activePixels }),
    };
    const origDoc = globalThis.document;
    vi.stubGlobal('document', {
      createElement: () => {
        createdCanvases += 1;
        return { width: 0, height: 0, getContext: () => fakeCtx };
      },
    });
    try {
      const expected = fixtures.map((bytes) => classifyRgba(bytes));
      const forward = fixtures.map((bytes) => classifyBitmap(bytes as unknown as ImageBitmap));
      const reverse = [...fixtures].reverse().map((bytes) => classifyBitmap(bytes as unknown as ImageBitmap)).reverse();
      expect(createdCanvases).toBe(1);
      expect(forward).toEqual(expected);
      expect(reverse).toEqual(expected);
    } finally {
      vi.stubGlobal('document', origDoc);
    }
  });
});
