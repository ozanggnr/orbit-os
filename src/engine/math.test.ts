import { describe, expect, it } from 'vitest';
import { MAX_DT_SECONDS, TAU, circularDistance, clamp01, clampDt, fnv1a32, normalizeAngle } from './math';

describe('normalizeAngle', () => {
  it('maps negative angles into [0, TAU)', () => {
    expect(normalizeAngle(-Math.PI / 2)).toBeCloseTo((3 * Math.PI) / 2, 10);
  });

  it('maps a full turn to zero, never to -0', () => {
    expect(normalizeAngle(TAU)).toBe(0);
    expect(Object.is(normalizeAngle(-TAU), 0)).toBe(true);
  });

  it('never returns TAU, even for tiny negative inputs that round up', () => {
    expect(normalizeAngle(-Number.MIN_VALUE)).toBeLessThan(TAU);
    expect(normalizeAngle(-Number.MIN_VALUE)).toBeGreaterThanOrEqual(0);
  });

  it('returns zero for non-finite input', () => {
    expect(normalizeAngle(Number.NaN)).toBe(0);
    expect(normalizeAngle(Number.POSITIVE_INFINITY)).toBe(0);
  });
});

describe('circularDistance', () => {
  it('takes the short way around the circle', () => {
    expect(circularDistance(0.1, TAU - 0.1)).toBeCloseTo(0.2, 10);
  });

  it('is symmetric and zero for equal angles', () => {
    expect(circularDistance(1, 2)).toBeCloseTo(circularDistance(2, 1), 12);
    expect(circularDistance(3, 3)).toBe(0);
  });
});

describe('clamp01', () => {
  it('clamps to [0, 1] and maps NaN to 0', () => {
    expect(clamp01(-1)).toBe(0);
    expect(clamp01(2)).toBe(1);
    expect(clamp01(0.25)).toBe(0.25);
    expect(clamp01(Number.NaN)).toBe(0);
  });
});

describe('clampDt', () => {
  it('returns zero for negative, zero or non-finite steps', () => {
    expect(clampDt(-1)).toBe(0);
    expect(clampDt(0)).toBe(0);
    expect(clampDt(Number.NaN)).toBe(0);
  });

  it('passes small steps through and caps large ones', () => {
    expect(clampDt(0.05)).toBe(0.05);
    expect(clampDt(10)).toBe(MAX_DT_SECONDS);
  });
});

describe('fnv1a32', () => {
  it('matches the published FNV-1a 32-bit vectors', () => {
    expect(fnv1a32('')).toBe(0x811c9dc5);
    expect(fnv1a32('a')).toBe(0xe40c292c);
  });

  it('is stable for the same input', () => {
    expect(fnv1a32('planet-42')).toBe(fnv1a32('planet-42'));
  });
});
