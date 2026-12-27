import { describe, expect, it } from 'vitest';
import { DARK_COLORS, LIGHT_COLORS } from '../ui/tokens';
import { mixColors, orbitTint, paletteFor, parseColor, toCss } from './palette';
import type { RenderColor } from './palette';

describe('parseColor', () => {
  it('reads long and short hex', () => {
    expect(parseColor('#07070d')).toEqual({ color: 0x07070d, alpha: 1 });
    expect(parseColor('#fff')).toEqual({ color: 0xffffff, alpha: 1 });
  });

  it('reads rgb and rgba with spaces and fractional alpha', () => {
    expect(parseColor('rgba(139, 92, 246, 0.45)')).toEqual({ color: 0x8b5cf6, alpha: 0.45 });
    expect(parseColor('rgb(0,0,255)')).toEqual({ color: 0x0000ff, alpha: 1 });
  });

  it('throws for anything else, naming the input', () => {
    expect(() => parseColor('hotpink')).toThrow(/hotpink/);
    expect(() => parseColor('')).toThrow();
  });
});

describe('paletteFor', () => {
  it('reads every token in both themes without throwing', () => {
    for (const colors of [DARK_COLORS, LIGHT_COLORS]) {
      const palette = paletteFor(colors);
      expect(palette.flat).toBe(false);
      const entries = Object.values(palette).filter((value): value is RenderColor => typeof value === 'object');
      expect(entries.length).toBeGreaterThan(20);
      for (const entry of entries) {
        expect(entry.color).toBeGreaterThanOrEqual(0);
        expect(entry.alpha).toBeGreaterThan(0);
        expect(entry.alpha).toBeLessThanOrEqual(1);
      }
    }
  });

  it('differs between dark and light so a theme switch is visible', () => {
    expect(paletteFor(DARK_COLORS).planetBody.color).not.toBe(paletteFor(LIGHT_COLORS).planetBody.color);
  });
});

describe('orbit tints', () => {
  it('gives each of the five orbits its own hue, different per theme', () => {
    const dark = paletteFor(DARK_COLORS);
    const light = paletteFor(LIGHT_COLORS);
    const ids = ['favorites', 'frequent', 'day', 'now', 'projects'];
    expect(new Set(ids.map((id) => orbitTint(dark, id)?.color)).size).toBe(5);
    for (const id of ids) expect(orbitTint(dark, id)?.color).not.toBe(orbitTint(light, id)?.color);
  });

  it('returns undefined for an orbit without a tint so callers choose a neutral', () => {
    expect(orbitTint(paletteFor(DARK_COLORS), 'skills')).toBeUndefined();
  });
});

describe('mixColors and toCss', () => {
  it('mixes channel by channel and keeps the ends exact', () => {
    expect(mixColors(0x000000, 0xffffff, 0)).toBe(0x000000);
    expect(mixColors(0x000000, 0xffffff, 1)).toBe(0xffffff);
    expect(mixColors(0xff0000, 0x0000ff, 0.5)).toBe(0x800080);
  });

  it('writes six-digit css hex with leading zeros', () => {
    expect(toCss(0x07070d)).toBe('#07070d');
    expect(toCss(0)).toBe('#000000');
  });
});
