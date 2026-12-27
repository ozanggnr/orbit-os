// Textures for the renderer: compact pre-rendered sphere/ring/moon shapes, glass hub lens, and icon cache.
// Sized conservatively (96/128/192/64px) to stay well within the 250MB GPU private working set budget.
import { createElement } from 'react';
import { flushSync } from 'react-dom';
import { createRoot } from 'react-dom/client';
import { Texture } from 'pixi.js';
import * as uiIcons from '../ui/icons';
import { glyphExportName } from './glyphs';
import { composeAppImage } from '../shared/appImage/compose';
import type { AppImageChoice } from '../shared/appImage/compose';
import { IconCache, iconKey } from './iconCache';
import type { IconKeySource } from './iconCache';
import { isLightPalette, mixColors, toCss } from './palette';
import type { RenderPalette } from './palette';

const SHAPE_PX = 96;
const GLOW_PX = 128;
const HUB_PX = 256;
const HUB_TICKS = 60;
const GLYPH_PX = 64;
const ICON_CACHE_CAPACITY = 200;
const THIN_STROKE = 3;
const THICK_STROKE = 7;
const DASHED_STROKE = 4;
const EMPTY_DASH = [8, 10];
const EMPTY_STROKE = 4;

type Draw = (context: CanvasRenderingContext2D, size: number) => void;

function canvasTexture(size: number, draw: Draw): Texture {
  const canvas = document.createElement('canvas');
  canvas.width = size;
  canvas.height = size;
  const context = canvas.getContext('2d');
  if (context === null) throw new Error('2D canvas is not available');
  draw(context, size);
  return Texture.from(canvas);
}

function circlePath(context: CanvasRenderingContext2D, size: number, inset: number): void {
  context.beginPath();
  context.arc(size / 2, size / 2, size / 2 - inset, 0, Math.PI * 2);
}

export interface ShapeTextures {
  readonly disc: Texture;
  /** Pre-rendered sphere look: radial shading, rim light, subtle top-left specular, recessed icon lens. */
  readonly sphere: Texture;
  readonly ringThin: Texture;
  readonly ringThick: Texture;
  readonly ringDashed: Texture;
  readonly moon: Texture;
  readonly glow: Texture;
}

/** White/neutral shapes tinted at draw time, so one compact set serves both themes and all planets. */
export function createShapeTextures(): ShapeTextures {
  const ring = (stroke: number, dash?: number[]): Draw => (context, size) => {
    context.strokeStyle = '#ffffff';
    context.lineWidth = stroke;
    if (dash !== undefined) context.setLineDash(dash);
    circlePath(context, size, stroke / 2 + 1);
    context.stroke();
  };

  return {
    disc: canvasTexture(SHAPE_PX, (context, size) => {
      context.fillStyle = '#ffffff';
      circlePath(context, size, 1);
      context.fill();
    }),
    sphere: canvasTexture(SHAPE_PX, (context, size) => {
      const half = size / 2;
      // Neutral luminance sphere shading (no cool/blue cast so light-theme discs stay warm paper,
      // while dark-theme planets take their cool tint from palette.planetBody).
      const body = context.createRadialGradient(size * 0.36, size * 0.3, size * 0.04, half, half, half);
      body.addColorStop(0, '#ffffff');
      body.addColorStop(0.62, '#eceae6');
      body.addColorStop(1, '#c6c3be');
      context.fillStyle = body;
      circlePath(context, size, 1);
      context.fill();

      // Recessed inner icon lens.
      const lens = context.createRadialGradient(half, half, 0, half, half, size * 0.34);
      lens.addColorStop(0, 'rgba(255,255,255,0.16)');
      lens.addColorStop(1, 'rgba(0,0,0,0.14)');
      context.fillStyle = lens;
      context.beginPath();
      context.arc(half, half, size * 0.34, 0, Math.PI * 2);
      context.fill();

      // Subtle top-left specular highlight.
      const spec = context.createRadialGradient(size * 0.33, size * 0.25, 0, size * 0.33, size * 0.25, size * 0.22);
      spec.addColorStop(0, 'rgba(255,255,255,0.42)');
      spec.addColorStop(1, 'rgba(255,255,255,0)');
      context.fillStyle = spec;
      circlePath(context, size, 1);
      context.fill();

      // Top rim light hairline.
      context.strokeStyle = 'rgba(255,255,255,0.38)';
      context.lineWidth = 1.5;
      context.beginPath();
      context.arc(half, half, half - 2, -Math.PI * 0.85, -Math.PI * 0.15);
      context.stroke();
    }),
    ringThin: canvasTexture(SHAPE_PX, ring(THIN_STROKE)),
    ringThick: canvasTexture(SHAPE_PX, ring(THICK_STROKE)),
    ringDashed: canvasTexture(SHAPE_PX, ring(DASHED_STROKE, [14, 10])),
    moon: canvasTexture(32, (context, size) => {
      const half = size / 2;
      const g = context.createRadialGradient(size * 0.35, size * 0.3, 1, half, half, half);
      g.addColorStop(0, '#ffffff');
      g.addColorStop(1, '#cfd6e6');
      context.fillStyle = g;
      circlePath(context, size, 2);
      context.fill();
    }),
    glow: canvasTexture(GLOW_PX, (context, size) => {
      const gradient = context.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
      gradient.addColorStop(0, 'rgba(255,255,255,0.9)');
      gradient.addColorStop(0.55, 'rgba(255,255,255,0.28)');
      gradient.addColorStop(1, 'rgba(255,255,255,0)');
      context.fillStyle = gradient;
      context.fillRect(0, 0, size, size);
    }),
  };
}

export interface HubTextures {
  readonly body: Texture;
  readonly empty: Texture;
}

/** Glass instrument lens with concentric hairline rings and high-contrast backing for both themes. */
export function createHubTextures(palette: RenderPalette): HubTextures {
  const light = isLightPalette(palette);
  const base = palette.surface.color;
  const edge = light ? mixColors(base, 0x1c1917, 0.08) : mixColors(base, 0x06070f, 0.45);
  const rim = light ? 'rgba(28, 25, 23, 0.18)' : 'rgba(210, 224, 255, 0.22)';
  const innerRim = light ? 'rgba(28, 25, 23, 0.09)' : 'rgba(210, 224, 255, 0.1)';
  const topHighlight = light ? 'rgba(255, 255, 255, 0.9)' : 'rgba(255, 255, 255, 0.24)';

  return {
    body: canvasTexture(HUB_PX, (context, size) => {
      const half = size / 2;
      const fill = context.createRadialGradient(size * 0.42, size * 0.34, size * 0.06, half, half, half);
      fill.addColorStop(0, toCss(mixColors(base, 0xffffff, light ? 0.5 : 0.08)));
      fill.addColorStop(0.7, toCss(base));
      fill.addColorStop(1, toCss(edge));
      context.fillStyle = fill;
      circlePath(context, size, 2);
      context.fill();

      // Concentric instrument hairline rings.
      context.strokeStyle = rim;
      context.lineWidth = 1.5;
      circlePath(context, size, 2.5);
      context.stroke();

      context.strokeStyle = innerRim;
      context.lineWidth = 1;
      circlePath(context, size, 12);
      context.stroke();

      // Chart ticks: 60 hairline marks inside the rim, every fifth longer.
      context.strokeStyle = innerRim;
      context.lineWidth = 1;
      for (let i = 0; i < HUB_TICKS; i += 1) {
        const angle = (i / HUB_TICKS) * Math.PI * 2;
        const long = i % 5 === 0;
        const outer = half - 8;
        const inner = outer - (long ? 8 : 4);
        context.beginPath();
        context.moveTo(half + Math.cos(angle) * inner, half + Math.sin(angle) * inner);
        context.lineTo(half + Math.cos(angle) * outer, half + Math.sin(angle) * outer);
        context.stroke();
      }

      // Top inner lens highlight arc.
      context.strokeStyle = topHighlight;
      context.lineWidth = 2;
      context.beginPath();
      context.arc(half, half, half - 4, -Math.PI * 0.82, -Math.PI * 0.18);
      context.stroke();
    }),
    empty: canvasTexture(HUB_PX, (context, size) => {
      context.fillStyle = light ? 'rgba(28,25,23,0.03)' : 'rgba(255,255,255,0.04)';
      circlePath(context, size, 2);
      context.fill();
      context.strokeStyle = '#ffffff';
      context.lineWidth = EMPTY_STROKE;
      context.setLineDash(EMPTY_DASH);
      circlePath(context, size, EMPTY_STROKE);
      context.stroke();
    }),
  };
}

const GLYPHS: Readonly<Record<string, unknown>> = uiIcons;

function glyphMarkup(id: string): string {
  const Icon = GLYPHS[glyphExportName(id)];
  if (typeof Icon !== 'object' && typeof Icon !== 'function') throw new Error(`Unknown glyph "${id}"`);
  const host = document.createElement('div');
  const root = createRoot(host);
  flushSync(() => root.render(createElement(Icon as typeof uiIcons.Orbit, { size: GLYPH_PX, color: '#ffffff' })));
  const markup = host.innerHTML;
  flushSync(() => root.unmount());
  return markup.includes('xmlns=') ? markup : markup.replace('<svg', '<svg xmlns="http://www.w3.org/2000/svg"');
}

async function rasterizeGlyph(id: string): Promise<Texture> {
  const image = new Image();
  image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(glyphMarkup(id))}`;
  await image.decode();
  return canvasTexture(GLYPH_PX, (context, size) => context.drawImage(image, 0, 0, size, size));
}

/** The PNG of an app icon, by its key. Given by the caller: the renderer does not use IPC. */
export type AppImageLoader = (id: string) => Promise<Uint8Array<ArrayBuffer>>;

/**
 * The app's picture: its icon on a backing disc, or a generated planet (UI-8a). Decoded from bytes, so the content
 * security policy needs no new image source. A failed read is not a failed load: the app still gets a planet.
 */
async function composeAppTexture(id: string, load: AppImageLoader | undefined, choice: AppImageChoice): Promise<Texture> {
  const bytes = choice === 'planets' || load === undefined ? null : await load(id).catch(() => null);
  const { canvas } = await composeAppImage(id, bytes, choice);
  return Texture.from(canvas);
}

/** `image` refs have no source yet; they fail once and show the fallback dot. */
function loadIcon(key: string, loadApp: AppImageLoader | undefined, choice: AppImageChoice): Promise<Texture> {
  const separator = key.indexOf(':');
  const kind = key.slice(0, separator);
  const id = key.slice(separator + 1);
  if (kind === 'glyph') return rasterizeGlyph(id);
  if (kind === 'app') return composeAppTexture(id, loadApp, choice);
  return Promise.reject(new Error(`Icon kind "${kind}" is not available`));
}

/** Icon textures by IconRef, cached. `get` returns null until the texture is ready. */
export class IconAtlas {
  private readonly cache: IconCache<Texture>;
  /** Icon refs are stable objects, so their keys are built once, not per frame. */
  private readonly keys = new WeakMap<IconKeySource, string>();

  private choice: AppImageChoice = 'auto';

  constructor(onLoaded: () => void, loadApp?: AppImageLoader) {
    this.cache = new IconCache<Texture>({
      capacity: ICON_CACHE_CAPACITY,
      load: (key) => loadIcon(key, loadApp, this.choice),
      dispose: (texture) => texture.destroy(true),
      onLoaded,
    });
  }

  get(ref: IconKeySource): Texture | null {
    let key = this.keys.get(ref);
    if (key === undefined) {
      key = iconKey(ref);
      this.keys.set(ref, key);
    }
    const texture = this.cache.get(key);
    if (texture === undefined) this.cache.request(key);
    return texture ?? null;
  }

  /** Which picture apps get. A change drops the app textures so they are composed again. */
  setChoice(choice: AppImageChoice): void {
    if (choice === this.choice) return;
    this.choice = choice;
    this.cache.clear();
  }

  destroy(): void {
    this.cache.destroy();
  }
}
