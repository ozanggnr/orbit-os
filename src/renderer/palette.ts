// Turns the color tokens (CSS strings) into numbers for Pixi. Pure. Colors come from tokens only.
import type { ColorTokens } from '../ui/tokens';

export interface RenderColor {
  /** 0xRRGGBB */
  readonly color: number;
  readonly alpha: number;
}

const HEX_LONG = /^#([0-9a-f]{6})$/i;
const HEX_SHORT = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/i;
const RGB_FUNCTION = /^rgba?\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*(?:,\s*([\d.]+)\s*)?\)$/i;
const BYTE_MAX = 255;

function pack(red: number, green: number, blue: number): number {
  return (red << 16) | (green << 8) | blue;
}

export function parseColor(css: string): RenderColor {
  const text = css.trim();
  const long = HEX_LONG.exec(text);
  if (long?.[1] !== undefined) return { color: Number.parseInt(long[1], 16), alpha: 1 };
  const short = HEX_SHORT.exec(text);
  if (short?.[1] !== undefined && short[2] !== undefined && short[3] !== undefined) {
    return { color: Number.parseInt(`${short[1]}${short[1]}${short[2]}${short[2]}${short[3]}${short[3]}`, 16), alpha: 1 };
  }
  const fn = RGB_FUNCTION.exec(text);
  if (fn?.[1] !== undefined && fn[2] !== undefined && fn[3] !== undefined) {
    const channels = [fn[1], fn[2], fn[3]].map((part) => Math.min(BYTE_MAX, Number(part)));
    return { color: pack(channels[0] ?? 0, channels[1] ?? 0, channels[2] ?? 0), alpha: fn[4] === undefined ? 1 : Number(fn[4]) };
  }
  throw new Error(`Unsupported color: "${css}"`);
}

export interface RenderPalette {
  /** Forced colors: the background is a plain Canvas fill and the colors are system colors. */
  readonly flat: boolean;
  readonly canvas: RenderColor;
  readonly surface: RenderColor;
  readonly textMuted: RenderColor;
  readonly ring: RenderColor;
  readonly planetBody: RenderColor;
  readonly planetBodyHover: RenderColor;
  readonly planetBorder: RenderColor;
  readonly planetIcon: RenderColor;
  readonly domainEng: RenderColor;
  readonly domainTime: RenderColor;
  readonly domainTool: RenderColor;
  readonly orbitFavorites: RenderColor;
  readonly orbitFrequent: RenderColor;
  readonly orbitDay: RenderColor;
  readonly orbitNow: RenderColor;
  readonly orbitProjects: RenderColor;
  /** Text-grade variants of the orbit hues (>= 4.5:1 on the canvas and nebula), for names drawn on the canvas. */
  readonly orbitFavoritesText: RenderColor;
  readonly orbitFrequentText: RenderColor;
  readonly orbitDayText: RenderColor;
  readonly orbitNowText: RenderColor;
  readonly orbitProjectsText: RenderColor;
  readonly domainTimeText: RenderColor;
  readonly focus: RenderColor;
  readonly urgent: RenderColor;
  readonly warning: RenderColor;
  readonly accent: RenderColor;
  readonly hubCore: RenderColor;
  readonly hubGlow: RenderColor;
  readonly hubHighlight: RenderColor;
  readonly emptyRing: RenderColor;
}

export function isLightPalette(palette: RenderPalette): boolean {
  const c = palette.canvas.color;
  const r = (c >> 16) & 0xff;
  const g = (c >> 8) & 0xff;
  const b = c & 0xff;
  return (r * 299 + g * 587 + b * 114) / 1000 > 128;
}

/** The hue of one orbit, or undefined for an orbit without a tint. */
export function orbitTint(palette: RenderPalette, orbitId: string): RenderColor | undefined {
  switch (orbitId) {
    case 'favorites':
      return palette.orbitFavorites;
    case 'frequent':
      return palette.orbitFrequent;
    case 'day':
      return palette.orbitDay;
    case 'now':
      return palette.orbitNow;
    case 'projects':
      return palette.orbitProjects;
    default:
      return undefined;
  }
}

/** Text color for an orbit's name on the canvas: the text-grade hue, or muted text for an unknown orbit. */
export function orbitNameColor(palette: RenderPalette, orbitId: string): RenderColor {
  switch (orbitId) {
    case 'favorites':
      return palette.orbitFavoritesText;
    case 'frequent':
      return palette.orbitFrequentText;
    case 'day':
      return palette.orbitDayText;
    case 'now':
      return palette.orbitNowText;
    case 'projects':
      return palette.orbitProjectsText;
    default:
      return palette.textMuted;
  }
}

export function paletteFor(colors: ColorTokens): RenderPalette {
  return {
    flat: false,
    canvas: parseColor(colors.canvas),
    surface: parseColor(colors.surface),
    textMuted: parseColor(colors.textMuted),
    ring: parseColor(colors.border),
    planetBody: parseColor(colors.raised),
    planetBodyHover: parseColor(colors.overlay),
    planetBorder: parseColor(colors.borderStrong),
    planetIcon: parseColor(colors.text),
    domainEng: parseColor(colors.domainEng),
    domainTime: parseColor(colors.domainTime),
    domainTool: parseColor(colors.domainTool),
    orbitFavorites: parseColor(colors.orbitFavorites),
    orbitFrequent: parseColor(colors.orbitFrequent),
    orbitDay: parseColor(colors.orbitDay),
    orbitNow: parseColor(colors.orbitNow),
    orbitProjects: parseColor(colors.orbitProjects),
    orbitFavoritesText: parseColor(colors.orbitFavoritesText),
    orbitFrequentText: parseColor(colors.orbitFrequentText),
    orbitDayText: parseColor(colors.orbitDayText),
    orbitNowText: parseColor(colors.orbitNowText),
    orbitProjectsText: parseColor(colors.orbitProjectsText),
    domainTimeText: parseColor(colors.domainTimeText),
    focus: parseColor(colors.focus),
    urgent: parseColor(colors.warning),
    warning: parseColor(colors.warning),
    accent: parseColor(colors.accentText),
    hubCore: parseColor(colors.surface),
    hubGlow: parseColor(colors.glow),
    hubHighlight: parseColor(colors.highlight),
    emptyRing: parseColor(colors.textMuted),
  };
}

const CHANNEL_MASK = 0xff;

/** Linear mix of two 0xRRGGBB colors: t=0 gives `from`, t=1 gives `to`. */
export function mixColors(from: number, to: number, t: number): number {
  const mixChannel = (shift: number): number => {
    const a = (from >> shift) & CHANNEL_MASK;
    const b = (to >> shift) & CHANNEL_MASK;
    return Math.round(a + (b - a) * t);
  };
  return pack(mixChannel(16), mixChannel(8), mixChannel(0));
}

/** `#rrggbb` for canvas gradients. */
export function toCss(color: number): string {
  return `#${color.toString(16).padStart(6, '0')}`;
}
