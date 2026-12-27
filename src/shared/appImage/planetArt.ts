// Generated planet pictures for apps that have no usable icon (UI-8a, ADR-0038). Deterministic from the app's stable id,
// ten archetypes, coloured from the orbit tints with small variations, drawn once to a 128 px canvas. No external
// assets. The spec is pure data (tested without a canvas); `drawPlanet` only needs a 2D context.

export const PLANET_PX = 128;
/** Bytes of one planet texture, RGBA. */
export const PLANET_BYTES = PLANET_PX * PLANET_PX * 4;

export type PlanetArchetype =
  | 'rocky'
  | 'gas-bands'
  | 'ice'
  | 'lava'
  | 'ocean'
  | 'crescent'
  | 'ringed'
  | 'desert'
  | 'storm'
  | 'forest';

export const ARCHETYPES: readonly PlanetArchetype[] = [
  'rocky',
  'gas-bands',
  'ice',
  'lava',
  'ocean',
  'crescent',
  'ringed',
  'desert',
  'storm',
  'forest',
];

/** Base hues in degrees, taken from the orbit tints (favorites, frequent, day, now, projects) and their neighbours. */
const BASE_HUES: readonly number[] = [262, 190, 38, 12, 150, 320, 215, 95];

export interface PlanetSpec {
  readonly archetype: PlanetArchetype;
  /** Degrees, 0 to 360. */
  readonly hue: number;
  /** A second hue for bands, seas or ice caps. */
  readonly accentHue: number;
  readonly saturation: number;
  readonly lightness: number;
  /** Light direction in radians. */
  readonly light: number;
  /** Tilt of bands and rings in radians. */
  readonly tilt: number;
  /** Seed for the small features, 0 to 1 sequence. */
  readonly seed: number;
}

/** FNV-1a 32: the same id gives the same planet on every machine and every run. */
export function hashId(id: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < id.length; i += 1) {
    hash ^= id.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash >>> 0;
}

/** A small deterministic generator (mulberry32). */
export function sequence(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function planetSpec(id: string): PlanetSpec {
  const hash = hashId(id);
  const next = sequence(hash);
  const archetype = ARCHETYPES[hash % ARCHETYPES.length] ?? 'rocky';
  const base = BASE_HUES[Math.floor(next() * BASE_HUES.length)] ?? 262;
  const hue = (base + (next() - 0.5) * 24 + 360) % 360;
  return {
    archetype,
    hue,
    accentHue: (hue + 25 + next() * 50) % 360,
    saturation: 38 + next() * 30,
    lightness: 42 + next() * 14,
    light: -Math.PI * (0.55 + next() * 0.3),
    tilt: (next() - 0.5) * 0.7,
    seed: next(),
  };
}

function hsl(hue: number, saturation: number, lightness: number, alpha = 1): string {
  return `hsla(${hue.toFixed(1)}, ${saturation.toFixed(1)}%, ${lightness.toFixed(1)}%, ${alpha})`;
}

function featureColors(spec: PlanetSpec): { readonly base: string; readonly accent: string; readonly deep: string } {
  switch (spec.archetype) {
    case 'lava':
      return { base: hsl(8, 70, 30), accent: hsl(28, 95, 55), deep: hsl(0, 60, 14) };
    case 'ice':
      return { base: hsl(200, 45, 80), accent: hsl(210, 60, 94), deep: hsl(215, 40, 50) };
    case 'ocean':
      return { base: hsl(212, 62, 42), accent: hsl(145, 40, 48), deep: hsl(220, 60, 22) };
    case 'desert':
      return { base: hsl(34, 55, 58), accent: hsl(22, 50, 42), deep: hsl(28, 45, 28) };
    case 'forest':
      return { base: hsl(140, 38, 36), accent: hsl(96, 42, 50), deep: hsl(160, 40, 18) };
    default:
      return {
        base: hsl(spec.hue, spec.saturation, spec.lightness),
        accent: hsl(spec.accentHue, spec.saturation, Math.min(78, spec.lightness + 14)),
        deep: hsl(spec.hue, spec.saturation, Math.max(12, spec.lightness - 24)),
      };
  }
}

type Context = CanvasRenderingContext2D;

function disc(context: Context, size: number, inset: number): void {
  context.beginPath();
  context.arc(size / 2, size / 2, size / 2 - inset, 0, Math.PI * 2);
}

function bands(context: Context, size: number, spec: PlanetSpec, colors: ReturnType<typeof featureColors>): void {
  const next = sequence(Math.floor(spec.seed * 1e9));
  context.save();
  context.translate(size / 2, size / 2);
  context.rotate(spec.tilt);
  const count = spec.archetype === 'gas-bands' ? 9 : 5;
  for (let i = 0; i < count; i += 1) {
    const y = -size / 2 + (i + next() * 0.6) * (size / count);
    context.fillStyle = i % 2 === 0 ? colors.accent : colors.deep;
    context.globalAlpha = 0.28 + next() * 0.3;
    context.fillRect(-size / 2, y, size, (size / count) * (0.5 + next() * 0.7));
  }
  context.restore();
  context.globalAlpha = 1;
}

function spots(context: Context, size: number, spec: PlanetSpec, color: string, count: number, radius: number): void {
  const next = sequence(Math.floor(spec.seed * 1e9) + 7);
  context.fillStyle = color;
  for (let i = 0; i < count; i += 1) {
    const angle = next() * Math.PI * 2;
    const distance = Math.sqrt(next()) * size * 0.36;
    context.globalAlpha = 0.35 + next() * 0.4;
    context.beginPath();
    context.arc(size / 2 + Math.cos(angle) * distance, size / 2 + Math.sin(angle) * distance, radius * (0.5 + next()), 0, Math.PI * 2);
    context.fill();
  }
  context.globalAlpha = 1;
}

function shade(context: Context, size: number, spec: PlanetSpec): void {
  const x = size / 2 + Math.cos(spec.light) * size * 0.28;
  const y = size / 2 + Math.sin(spec.light) * size * 0.28;
  const gradient = context.createRadialGradient(x, y, size * 0.05, size / 2, size / 2, size * 0.55);
  gradient.addColorStop(0, 'rgba(255,255,255,0.28)');
  gradient.addColorStop(0.5, 'rgba(255,255,255,0)');
  gradient.addColorStop(1, 'rgba(0,0,0,0.5)');
  context.fillStyle = gradient;
  disc(context, size, 4);
  context.fill();
}

function ring(context: Context, size: number, spec: PlanetSpec, color: string, front: boolean): void {
  context.save();
  context.translate(size / 2, size / 2);
  context.rotate(spec.tilt - 0.35);
  context.scale(1, 0.32);
  context.strokeStyle = color;
  context.lineWidth = size * 0.07;
  context.globalAlpha = 0.85;
  context.beginPath();
  context.arc(0, 0, size * 0.47, front ? 0 : Math.PI, front ? Math.PI : Math.PI * 2);
  context.stroke();
  context.restore();
  context.globalAlpha = 1;
}

/** Draws the planet of `spec` on a canvas of `size` px (square, transparent outside the disc). */
export function drawPlanet(context: Context, size: number, spec: PlanetSpec): void {
  const colors = featureColors(spec);
  const ringed = spec.archetype === 'ringed';
  const inset = ringed ? size * 0.16 : 4;
  context.clearRect(0, 0, size, size);
  if (ringed) ring(context, size, spec, colors.accent, false);
  context.save();
  context.beginPath();
  context.arc(size / 2, size / 2, size / 2 - inset, 0, Math.PI * 2);
  context.clip();
  context.fillStyle = colors.base;
  context.fillRect(0, 0, size, size);
  switch (spec.archetype) {
    case 'gas-bands':
    case 'ringed':
      bands(context, size, spec, colors);
      break;
    case 'storm':
      bands(context, size, spec, colors);
      spots(context, size, spec, colors.accent, 1, size * 0.16);
      break;
    case 'ice':
      spots(context, size, spec, colors.deep, 6, size * 0.06);
      spots(context, size, spec, colors.accent, 4, size * 0.1);
      break;
    case 'lava':
      spots(context, size, spec, colors.accent, 9, size * 0.05);
      break;
    case 'ocean':
      spots(context, size, spec, colors.accent, 5, size * 0.11);
      break;
    case 'desert':
      bands(context, size, spec, colors);
      spots(context, size, spec, colors.deep, 5, size * 0.06);
      break;
    case 'forest':
      spots(context, size, spec, colors.accent, 7, size * 0.1);
      spots(context, size, spec, colors.deep, 4, size * 0.08);
      break;
    case 'crescent': {
      context.fillStyle = colors.deep;
      context.fillRect(0, 0, size, size);
      context.fillStyle = colors.accent;
      context.beginPath();
      context.arc(size / 2 + Math.cos(spec.light) * size * 0.26, size / 2 + Math.sin(spec.light) * size * 0.26, size * 0.42, 0, Math.PI * 2);
      context.fill();
      break;
    }
    default:
      spots(context, size, spec, colors.deep, 8, size * 0.07);
      spots(context, size, spec, colors.accent, 4, size * 0.05);
  }
  context.restore();
  shade(context, size, spec);
  if (ringed) ring(context, size, spec, colors.accent, true);
}
