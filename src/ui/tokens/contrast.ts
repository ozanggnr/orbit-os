// WCAG 2.x contrast math. Pure; used by the token tests and available to any checker.

export interface Rgba {
  readonly r: number;
  readonly g: number;
  readonly b: number;
  readonly a: number;
}

const HEX_RADIX = 16;
const RGBA_PATTERN = /^rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)\s*(?:,\s*([\d.]+)\s*)?\)$/;

/** Parses `#rgb`, `#rrggbb` and `rgb()/rgba()`. Throws on anything else so a bad token fails loudly. */
export function parseColor(value: string): Rgba {
  const text = value.trim().toLowerCase();
  if (text.startsWith('#')) {
    const digits = text.slice(1);
    const full = digits.length === 3 ? [...digits].map((d) => d + d).join('') : digits;
    if (!/^[0-9a-f]{6}$/.test(full)) throw new Error(`Unsupported color: ${value}`);
    return {
      r: parseInt(full.slice(0, 2), HEX_RADIX),
      g: parseInt(full.slice(2, 4), HEX_RADIX),
      b: parseInt(full.slice(4, 6), HEX_RADIX),
      a: 1,
    };
  }
  const match = RGBA_PATTERN.exec(text);
  if (!match) throw new Error(`Unsupported color: ${value}`);
  return { r: Number(match[1]), g: Number(match[2]), b: Number(match[3]), a: match[4] === undefined ? 1 : Number(match[4]) };
}

/** Source-over compositing of `top` onto an opaque `bottom`. */
export function composite(top: Rgba, bottom: Rgba): Rgba {
  const mix = (t: number, b: number): number => t * top.a + b * (1 - top.a);
  return { r: mix(top.r, bottom.r), g: mix(top.g, bottom.g), b: mix(top.b, bottom.b), a: 1 };
}

const CHANNEL_MAX = 255;
const LINEAR_THRESHOLD = 0.03928;

function linearChannel(channel: number): number {
  const c = channel / CHANNEL_MAX;
  return c <= LINEAR_THRESHOLD ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

export function relativeLuminance(color: Rgba): number {
  return 0.2126 * linearChannel(color.r) + 0.7152 * linearChannel(color.g) + 0.0722 * linearChannel(color.b);
}

/**
 * WCAG contrast ratio of `foreground` over `background`. Translucent colors are composited:
 * the background over `backdrop`, then the foreground over that.
 */
export function contrastRatio(foreground: string, background: string, backdrop: string): number {
  const base = composite(parseColor(backdrop), { r: 0, g: 0, b: 0, a: 1 });
  const bg = composite(parseColor(background), base);
  const fg = composite(parseColor(foreground), bg);
  const [lighter, darker] = [relativeLuminance(fg), relativeLuminance(bg)].sort((x, y) => y - x) as [number, number];
  return (lighter + 0.05) / (darker + 0.05);
}

/** WCAG AA thresholds. */
export const AA_NORMAL = 4.5;
export const AA_LARGE = 3;
