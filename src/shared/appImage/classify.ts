// Whether an app icon can be shown, and on which backing (UI-8a, ADR-0038). Pure: it reads RGBA bytes and nothing else.
//
// The extractor in Rust returns a valid picture for almost every app. What goes wrong on screen is a glyph that
// is drawn in the colour of its own background: a dark icon on a dark planet, or a light one on a light planet.
// So an icon always gets a backing disc whose colour is chosen from the icon itself, and an icon that carries no
// picture at all (too small a share of opaque pixels, or one flat tile) is replaced by a generated planet.

/** Share of pixels with an alpha of at least this much counts as opaque. */
const OPAQUE_ALPHA = 128;
/** Below this share of opaque pixels the icon is a speck, not a picture. */
export const MIN_COVERAGE = 0.08;
/** Variance of the luma (0 to 255) below which the opaque pixels are one flat colour. */
export const MIN_VARIANCE = 40;
/** A flat colour only hides the shape when it fills (almost) the whole tile. */
const FLAT_TILE_COVERAGE = 0.9;
/** Smallest contrast a glyph needs against its backing (WCAG 1.4.11). */
export const MIN_CONTRAST = 3;

export const BACKING_LIGHT = '#f4f4f5';
export const BACKING_DARK = '#18181b';

export type IconBacking = 'light' | 'dark';

export interface IconStats {
  /** Share of pixels that are opaque, 0 to 1. */
  readonly coverage: number;
  /** Mean relative luminance (WCAG) of the opaque pixels, 0 to 1. */
  readonly meanLuminance: number;
  /** Share of the opaque pixels that are close to black, 0 to 1. */
  readonly nearBlackShare: number;
  /** Variance of the luma (0 to 255) of the opaque pixels. */
  readonly variance: number;
}

export interface IconVerdict {
  readonly usable: boolean;
  readonly stats: IconStats;
  readonly backing: IconBacking;
}

function linear(channel: number): number {
  const value = channel / 255;
  return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
}

/** WCAG relative luminance of an sRGB colour with channels 0 to 255. */
export function relativeLuminance(r: number, g: number, b: number): number {
  return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
}

export function contrastRatio(first: number, second: number): number {
  const light = Math.max(first, second);
  const dark = Math.min(first, second);
  return (light + 0.05) / (dark + 0.05);
}

export const LIGHT_LUMINANCE = relativeLuminance(0xf4, 0xf4, 0xf5);
export const DARK_LUMINANCE = relativeLuminance(0x18, 0x18, 0x1b);

/** The backing that gives the icon's mean luminance the most contrast. Never below 4.5:1 for either choice. */
export function pickBacking(meanLuminance: number): IconBacking {
  return contrastRatio(meanLuminance, LIGHT_LUMINANCE) >= contrastRatio(meanLuminance, DARK_LUMINANCE) ? 'light' : 'dark';
}

export function backingColor(backing: IconBacking): string {
  return backing === 'light' ? BACKING_LIGHT : BACKING_DARK;
}

/** Pixel statistics of RGBA bytes (straight alpha, four bytes per pixel). */
export function measureIcon(rgba: ArrayLike<number>): IconStats {
  const pixels = Math.floor(rgba.length / 4);
  let opaque = 0;
  let luminanceSum = 0;
  let lumaSum = 0;
  let lumaSquares = 0;
  let nearBlack = 0;
  for (let i = 0; i < pixels; i += 1) {
    const base = i * 4;
    if ((rgba[base + 3] ?? 0) < OPAQUE_ALPHA) continue;
    const r = rgba[base] ?? 0;
    const g = rgba[base + 1] ?? 0;
    const b = rgba[base + 2] ?? 0;
    const luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    opaque += 1;
    luminanceSum += relativeLuminance(r, g, b);
    lumaSum += luma;
    lumaSquares += luma * luma;
    if (luma < 24) nearBlack += 1;
  }
  if (opaque === 0) return { coverage: 0, meanLuminance: 0, nearBlackShare: 0, variance: 0 };
  const meanLuma = lumaSum / opaque;
  return {
    coverage: opaque / pixels,
    meanLuminance: luminanceSum / opaque,
    nearBlackShare: nearBlack / opaque,
    variance: Math.max(0, lumaSquares / opaque - meanLuma * meanLuma),
  };
}

/**
 * A usable icon is a picture: enough opaque pixels, and not one flat tile. A black or white silhouette is usable,
 * because its backing is chosen to contrast with it.
 */
export function classifyIcon(stats: IconStats): IconVerdict {
  const speck = stats.coverage < MIN_COVERAGE;
  const flatTile = stats.variance < MIN_VARIANCE && stats.coverage > FLAT_TILE_COVERAGE;
  return { usable: !speck && !flatTile, stats, backing: pickBacking(stats.meanLuminance) };
}

export function classifyRgba(rgba: ArrayLike<number>): IconVerdict {
  return classifyIcon(measureIcon(rgba));
}
