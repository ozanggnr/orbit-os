// Procedural canvas builders for the interactive galaxy background (ADR-0023).
// Pure browser 2D Canvas only: zero Pixi imports, zero remote assets, deterministic seeded PRNG.
import { createPrng, fbm2d } from './prng';
import { DEFAULT_GALAXY_SEED } from './sim';
import type { GalaxyStar } from './types';

/** Cached nebula dimensions (strictly <= 1536x864; total textures ~5.1 MB << 24 MB budget). */
export const NEBULA_W = 768;
export const NEBULA_H = 432;
export const CORE_PX = 512;
export const STAR_TEX_PX = 32;
export const CURSOR_TEX_PX = 128;
export const RIPPLE_TEX_PX = 256;
export const MAX_GALAXY_TEXTURE_BYTES = 24 * 1024 * 1024;

const NOISE_W = 256;
const NOISE_H = 144;

export interface GalaxyThemeColors {
  readonly isLight: boolean;
  readonly canvasCss: string;
}

/** Total uncompressed RGBA GPU texture footprint of all steady-state galaxy textures in bytes. */
export function estimateGalaxyTextureBytes(): number {
  const far = NEBULA_W * NEBULA_H * 4;
  const mid = NEBULA_W * NEBULA_H * 4;
  const staticStars = NEBULA_W * NEBULA_H * 4;
  const core = CORE_PX * CORE_PX * 4;
  const stars = 3 * STAR_TEX_PX * STAR_TEX_PX * 4;
  const cursor = CURSOR_TEX_PX * CURSOR_TEX_PX * 4;
  const ripple = RIPPLE_TEX_PX * RIPPLE_TEX_PX * 4;
  return far + mid + staticStars + core + stars + cursor + ripple;
}

function makeCanvas(width: number, height: number): { canvas: HTMLCanvasElement; ctx: CanvasRenderingContext2D } {
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d');
  if (ctx === null) throw new Error('2D canvas is not available');
  return { canvas, ctx };
}

/** Fast first-frame gradient fallback (<1ms) shown immediately while idle procedural textures build. */
export function buildFallbackBackdropCanvas(theme: GalaxyThemeColors): HTMLCanvasElement {
  const { canvas, ctx } = makeCanvas(256, 256);
  const grad = ctx.createRadialGradient(128, 128, 0, 128, 128, 160);
  if (theme.isLight) {
    grad.addColorStop(0, '#fcfaf5');
    grad.addColorStop(0.65, theme.canvasCss);
    grad.addColorStop(1, '#e8e2d6');
  } else {
    grad.addColorStop(0, '#121833');
    grad.addColorStop(0.6, theme.canvasCss);
    grad.addColorStop(1, '#03040a');
  }
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, 256, 256);
  return canvas;
}

function buildNoiseField(seed: number, scale: number, tintA: readonly [number, number, number], tintB: readonly [number, number, number], alphaScale: number): HTMLCanvasElement {
  const { canvas, ctx } = makeCanvas(NOISE_W, NOISE_H);
  const img = ctx.createImageData(NOISE_W, NOISE_H);
  const data = img.data;
  for (let y = 0; y < NOISE_H; y += 1) {
    for (let x = 0; x < NOISE_W; x += 1) {
      const nx = (x / NOISE_W) * scale;
      const ny = (y / NOISE_H) * scale;
      const n1 = fbm2d(nx, ny, seed, 4);
      const n2 = fbm2d(nx * 1.6 + 4.1, ny * 1.6 - 2.3, seed + 503, 3);
      const cloud = Math.max(0, (n1 - 0.36) * 1.65);
      const mix = Math.min(1, Math.max(0, n2));
      const o = (y * NOISE_W + x) * 4;
      data[o] = Math.round(tintA[0] * (1 - mix) + tintB[0] * mix);
      data[o + 1] = Math.round(tintA[1] * (1 - mix) + tintB[1] * mix);
      data[o + 2] = Math.round(tintA[2] * (1 - mix) + tintB[2] * mix);
      data[o + 3] = Math.min(255, Math.round(cloud * cloud * alphaScale * 255));
    }
  }
  ctx.putImageData(img, 0, 0);
  return canvas;
}

/** Procedural far nebula canvas (void-blue + violet/indigo/cyan clouds on dark; warm dawn mist on light). */
export function buildFarNebulaCanvas(theme: GalaxyThemeColors, seed: number = DEFAULT_GALAXY_SEED): HTMLCanvasElement {
  const { canvas, ctx } = makeCanvas(NEBULA_W, NEBULA_H);
  // Base radial void or warm archival paper gradient.
  const base = ctx.createRadialGradient(NEBULA_W * 0.48, NEBULA_H * 0.48, 0, NEBULA_W * 0.5, NEBULA_H * 0.5, NEBULA_W * 0.62);
  if (theme.isLight) {
    base.addColorStop(0, '#fcf9f2');
    base.addColorStop(0.65, theme.canvasCss);
    base.addColorStop(1, '#e6dfd2');
  } else {
    base.addColorStop(0, '#101530');
    base.addColorStop(0.58, theme.canvasCss);
    base.addColorStop(1, '#020308');
  }
  ctx.fillStyle = base;
  ctx.fillRect(0, 0, NEBULA_W, NEBULA_H);

  // Layer smooth fBm nebula clouds.
  const cloud = theme.isLight
    ? buildNoiseField(seed + 11, 3.2, [238, 186, 146], [174, 184, 224], 0.46)
    : buildNoiseField(seed + 11, 3.2, [96, 62, 188], [28, 128, 176], 0.52);
  ctx.imageSmoothingEnabled = true;
  ctx.drawImage(cloud, 0, 0, NEBULA_W, NEBULA_H);

  // Subtle seeded vignette so the edges stay calm.
  const vig = ctx.createRadialGradient(NEBULA_W * 0.5, NEBULA_H * 0.5, NEBULA_H * 0.28, NEBULA_W * 0.5, NEBULA_H * 0.5, NEBULA_W * 0.62);
  vig.addColorStop(0, 'rgba(0,0,0,0)');
  vig.addColorStop(1, theme.isLight ? 'rgba(28,25,23,0.08)' : 'rgba(2,3,8,0.52)');
  ctx.fillStyle = vig;
  ctx.fillRect(0, 0, NEBULA_W, NEBULA_H);

  // Light theme scrim keeps foreground text well above WCAG AA contrast.
  if (theme.isLight) {
    ctx.fillStyle = 'rgba(245, 242, 235, 0.34)';
    ctx.fillRect(0, 0, NEBULA_W, NEBULA_H);
  }
  return canvas;
}

/** Procedural mid cosmic dust layer (transparent background with soft drifting nebula bands). */
export function buildMidDustCanvas(theme: GalaxyThemeColors, seed: number = DEFAULT_GALAXY_SEED): HTMLCanvasElement {
  const { canvas, ctx } = makeCanvas(NEBULA_W, NEBULA_H);
  const dust = theme.isLight
    ? buildNoiseField(seed + 79, 4.8, [224, 172, 134], [148, 166, 206], 0.24)
    : buildNoiseField(seed + 79, 4.8, [44, 158, 194], [134, 88, 224], 0.34);
  ctx.imageSmoothingEnabled = true;
  ctx.drawImage(dust, 0, 0, NEBULA_W, NEBULA_H);

  // Add subtle diagonal dust wisps.
  const rand = createPrng(seed + 211);
  for (let i = 0; i < 6; i += 1) {
    const cx = (0.15 + rand() * 0.7) * NEBULA_W;
    const cy = (0.15 + rand() * 0.7) * NEBULA_H;
    const rx = 140 + rand() * 180;
    const grad = ctx.createRadialGradient(cx, cy, 0, cx, cy, rx);
    if (theme.isLight) {
      grad.addColorStop(0, i % 2 === 0 ? 'rgba(217, 148, 86, 0.09)' : 'rgba(120, 138, 198, 0.08)');
      grad.addColorStop(1, 'rgba(245, 242, 235, 0)');
    } else {
      grad.addColorStop(0, i % 2 === 0 ? 'rgba(34, 211, 238, 0.09)' : 'rgba(124, 58, 237, 0.11)');
      grad.addColorStop(1, 'rgba(6, 7, 15, 0)');
    }
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, NEBULA_W, NEBULA_H);
  }
  return canvas;
}

/** Off-center soft elliptical spiral galaxy core glow behind the hub. */
export function buildGalaxyCoreCanvas(theme: GalaxyThemeColors): HTMLCanvasElement {
  const { canvas, ctx } = makeCanvas(CORE_PX, CORE_PX);
  const half = CORE_PX / 2;
  ctx.save();
  ctx.translate(half, half);
  ctx.rotate(-0.34);
  ctx.scale(1.25, 0.72);

  const outer = ctx.createRadialGradient(0, 0, 4, 0, 0, half * 0.78);
  if (theme.isLight) {
    outer.addColorStop(0, 'rgba(217, 154, 96, 0.24)');
    outer.addColorStop(0.42, 'rgba(138, 132, 206, 0.14)');
    outer.addColorStop(1, 'rgba(245, 242, 235, 0)');
  } else {
    outer.addColorStop(0, 'rgba(167, 139, 250, 0.34)');
    outer.addColorStop(0.35, 'rgba(56, 189, 248, 0.16)');
    outer.addColorStop(0.7, 'rgba(76, 29, 149, 0.08)');
    outer.addColorStop(1, 'rgba(6, 7, 15, 0)');
  }
  ctx.fillStyle = outer;
  ctx.beginPath();
  ctx.arc(0, 0, half * 0.78, 0, Math.PI * 2);
  ctx.fill();

  // Two soft gaseous spiral-arm glow trails built from feathered radial puffs (no hard strokes).
  const puffRgb = theme.isLight ? '194, 138, 92' : '147, 197, 253';
  const puffAlpha = theme.isLight ? 0.032 : 0.045;
  for (let arm = 0; arm < 2; arm += 1) {
    const baseAngle = arm * Math.PI;
    for (let step = 1; step <= 14; step += 1) {
      const t = step / 14;
      const theta = baseAngle + t * 2.1;
      const r = 18 + t * (half * 0.52);
      const px = Math.cos(theta) * r;
      const py = Math.sin(theta) * r;
      const puffR = 26 + t * 34;
      const a = puffAlpha * (1 - t * 0.65);
      const puff = ctx.createRadialGradient(px, py, 0, px, py, puffR);
      puff.addColorStop(0, `rgba(${puffRgb}, ${a.toFixed(4)})`);
      puff.addColorStop(1, `rgba(${puffRgb}, 0)`);
      ctx.fillStyle = puff;
      ctx.beginPath();
      ctx.arc(px, py, puffR, 0, Math.PI * 2);
      ctx.fill();
    }
  }
  ctx.restore();
  return canvas;
}

/** Three small pooled star textures: pinpoint, soft halo, and subtle 4-point glint. */
export function buildStarCanvases(): readonly [HTMLCanvasElement, HTMLCanvasElement, HTMLCanvasElement] {
  const make = (variant: 0 | 1 | 2): HTMLCanvasElement => {
    const { canvas, ctx } = makeCanvas(STAR_TEX_PX, STAR_TEX_PX);
    const half = STAR_TEX_PX / 2;
    const grad = ctx.createRadialGradient(half, half, 0, half, half, half);
    grad.addColorStop(0, 'rgba(255,255,255,1)');
    grad.addColorStop(variant === 0 ? 0.35 : 0.28, 'rgba(255,255,255,0.75)');
    grad.addColorStop(variant === 0 ? 0.65 : 0.72, 'rgba(255,255,255,0.12)');
    grad.addColorStop(1, 'rgba(255,255,255,0)');
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, STAR_TEX_PX, STAR_TEX_PX);

    if (variant === 2) {
      ctx.strokeStyle = 'rgba(255,255,255,0.65)';
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(half, 3);
      ctx.lineTo(half, STAR_TEX_PX - 3);
      ctx.moveTo(3, half);
      ctx.lineTo(STAR_TEX_PX - 3, half);
      ctx.stroke();
    }
    return canvas;
  };
  return [make(0), make(1), make(2)];
}

/** Small additive cursor-light radial glow. */
export function buildCursorLightCanvas(): HTMLCanvasElement {
  const { canvas, ctx } = makeCanvas(CURSOR_TEX_PX, CURSOR_TEX_PX);
  const half = CURSOR_TEX_PX / 2;
  const grad = ctx.createRadialGradient(half, half, 0, half, half, half);
  grad.addColorStop(0, 'rgba(255,255,255,0.42)');
  grad.addColorStop(0.35, 'rgba(186,230,253,0.18)');
  grad.addColorStop(0.7, 'rgba(167,139,250,0.06)');
  grad.addColorStop(1, 'rgba(255,255,255,0)');
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, CURSOR_TEX_PX, CURSOR_TEX_PX);
  return canvas;
}

/** Pooled expanding click ripple ring. */
export function buildRippleRingCanvas(): HTMLCanvasElement {
  const { canvas, ctx } = makeCanvas(RIPPLE_TEX_PX, RIPPLE_TEX_PX);
  const half = RIPPLE_TEX_PX / 2;
  const r = half - 8;
  const grad = ctx.createRadialGradient(half, half, Math.max(1, r - 12), half, half, r + 6);
  grad.addColorStop(0, 'rgba(255,255,255,0)');
  grad.addColorStop(0.55, 'rgba(165,243,252,0.52)');
  grad.addColorStop(0.72, 'rgba(196,181,253,0.28)');
  grad.addColorStop(1, 'rgba(255,255,255,0)');
  ctx.fillStyle = grad;
  ctx.beginPath();
  ctx.arc(half, half, r + 6, 0, Math.PI * 2);
  ctx.fill();
  return canvas;
}

const DARK_STATIC_STAR_CSS = ['#e8f0ff', '#67e8f9', '#fcd34d', '#c4b5fd'] as const;
const LIGHT_STATIC_STAR_CSS = ['#475569', '#0e7490', '#b45309', '#6d28d9'] as const;

/** Pre-baked 1024x576 static starfield used in resting tier to avoid traversing 250 sprites per frame. */
export function buildStaticStarsCanvas(stars: readonly GalaxyStar[], isLight: boolean): HTMLCanvasElement {
  const { canvas, ctx } = makeCanvas(NEBULA_W, NEBULA_H);
  const tints = isLight ? LIGHT_STATIC_STAR_CSS : DARK_STATIC_STAR_CSS;
  const alphaMult = isLight ? 0.34 : 1.0;
  for (let i = 0; i < stars.length; i += 1) {
    const s = stars[i]!;
    const cx = s.u * NEBULA_W;
    const cy = s.v * NEBULA_H;
    const r = Math.max(0.7, (s.sizePx * 0.42) * (NEBULA_W / 1280));
    ctx.globalAlpha = Math.min(1, s.baseAlpha * alphaMult);
    ctx.fillStyle = tints[s.tintIndex];
    ctx.beginPath();
    ctx.arc(cx, cy, r, 0, Math.PI * 2);
    ctx.fill();
  }
  ctx.globalAlpha = 1;
  return canvas;
}
