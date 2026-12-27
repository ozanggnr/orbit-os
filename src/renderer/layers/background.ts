// Interactive galaxy background layer (ADR-0023): procedural cached far nebula & mid dust built in
// idle time, off-center core glow, 250 pooled batched star sprites in 3 depth tiers, spring-smoothed
// cursor light, and one pooled click ripple. No filters or shaders; zero per-frame allocations.
import { Container, Sprite, Texture } from 'pixi.js';
import type { Scene } from '../../engine';
import {
  DEFAULT_GALAXY_SEED,
  DEFAULT_STAR_COUNT,
  PARALLAX_FAR_PX,
  PARALLAX_MID_PX,
  buildCursorLightCanvas,
  buildFallbackBackdropCanvas,
  buildFarNebulaCanvas,
  buildGalaxyCoreCanvas,
  buildMidDustCanvas,
  buildRippleRingCanvas,
  buildStarCanvases,
  buildStaticStarsCanvas,
  clearGalaxyPointer,
  createGalaxyState,
  resetGalaxyEffects,
  resizeGalaxy,
  setGalaxyPointer,
  starTierMultiplier,
  stepGalaxy,
  triggerGalaxyRipple,
} from '../galaxy';
import type { GalaxyState, GalaxyThemeColors } from '../galaxy';
import { isLightPalette, toCss } from '../palette';
import type { RenderPalette } from '../palette';

const FAR_MARGIN_PX = PARALLAX_FAR_PX + 6;
const MID_MARGIN_PX = PARALLAX_MID_PX + 10;
const CURSOR_LIGHT_SIZE_PX = 180;
const DARK_STAR_TINTS: readonly [number, number, number, number] = [0xe8f0ff, 0x67e8f9, 0xfcd34d, 0xc4b5fd];
const LIGHT_STAR_TINTS: readonly [number, number, number, number] = [0x475569, 0x0e7490, 0xb45309, 0x6d28d9];

function themeColorsOf(palette: RenderPalette): GalaxyThemeColors {
  return { isLight: isLightPalette(palette), canvasCss: toCss(palette.canvas.color) };
}

/** One solid pixel of the canvas color, stretched over the scene (forced colors). */
function buildFlatCanvas(theme: GalaxyThemeColors): HTMLCanvasElement {
  const canvas = document.createElement('canvas');
  canvas.width = 1;
  canvas.height = 1;
  const ctx = canvas.getContext('2d');
  if (ctx) {
    ctx.fillStyle = theme.canvasCss;
    ctx.fillRect(0, 0, 1, 1);
  }
  return canvas;
}

function scheduleIdle(task: () => void): () => void {
  const win = typeof window !== 'undefined' ? (window as Window & {
    requestIdleCallback?: (cb: () => void, opts?: { timeout: number }) => number;
    cancelIdleCallback?: (id: number) => void;
  }) : undefined;
  if (win?.requestIdleCallback !== undefined && win.cancelIdleCallback !== undefined) {
    const id = win.requestIdleCallback(task, { timeout: 600 });
    return () => win.cancelIdleCallback?.(id);
  }
  const timer = setTimeout(task, 16);
  return () => clearTimeout(timer);
}

export class BackgroundLayer {
  readonly container = new Container();
  private readonly sim: GalaxyState;
  private readonly farSprite: Sprite;
  private readonly midSprite: Sprite;
  private readonly coreSprite: Sprite;
  private readonly staticStarsSprite: Sprite;
  private readonly starContainer = new Container();
  private readonly starSprites: Sprite[] = [];
  private readonly cursorSprite: Sprite;
  private readonly rippleSprite: Sprite;

  private farTex: Texture;
  private midTex: Texture | null = null;
  private staticStarsTex: Texture | null = null;
  private coreTex: Texture;
  private readonly starTextures: readonly [Texture, Texture, Texture];
  private readonly cursorTex: Texture;
  private readonly rippleTex: Texture;

  private paletteStamp: RenderPalette;
  private isLight: boolean;
  /** Forced colors: only a plain fill of the canvas color is drawn, and none of the galaxy textures are built. */
  private flat: boolean;
  private lastW = 0;
  private lastH = 0;
  private lastDrawMs = 0;
  private destroyed = false;
  private cancelIdle: (() => void) | null = null;

  constructor(
    palette: RenderPalette,
    private readonly onTexturesReady?: () => void,
  ) {
    this.paletteStamp = palette;
    this.isLight = isLightPalette(palette);
    this.flat = palette.flat;
    this.sim = createGalaxyState(1280, 720, DEFAULT_GALAXY_SEED, DEFAULT_STAR_COUNT);

    const theme = themeColorsOf(palette);
    this.farTex = Texture.from(this.flat ? buildFlatCanvas(theme) : buildFallbackBackdropCanvas(theme));
    this.coreTex = Texture.from(buildGalaxyCoreCanvas(theme));
    const [s0, s1, s2] = buildStarCanvases();
    this.starTextures = [Texture.from(s0), Texture.from(s1), Texture.from(s2)];
    this.cursorTex = Texture.from(buildCursorLightCanvas());
    this.rippleTex = Texture.from(buildRippleRingCanvas());

    this.farSprite = new Sprite(this.farTex);
    this.midSprite = new Sprite(Texture.EMPTY);
    this.midSprite.visible = false;

    this.coreSprite = new Sprite(this.coreTex);
    this.coreSprite.anchor.set(0.5);

    this.staticStarsSprite = new Sprite(Texture.EMPTY);
    this.staticStarsSprite.visible = false;

    this.cursorSprite = new Sprite(this.cursorTex);
    this.cursorSprite.anchor.set(0.5);
    this.cursorSprite.width = CURSOR_LIGHT_SIZE_PX;
    this.cursorSprite.height = CURSOR_LIGHT_SIZE_PX;
    this.cursorSprite.visible = false;

    this.rippleSprite = new Sprite(this.rippleTex);
    this.rippleSprite.anchor.set(0.5);
    this.rippleSprite.visible = false;

    this.initStars();
    this.applyThemeVisuals();
    this.applyFlat();
    this.container.addChild(
      this.farSprite,
      this.midSprite,
      this.coreSprite,
      this.staticStarsSprite,
      this.starContainer,
      this.cursorSprite,
      this.rippleSprite,
    );
    if (!this.flat) this.scheduleProceduralUpgrade(theme);
  }

  /** Shows only the far sprite (a flat fill) in forced colors; the sprites stay hidden until the palette changes. */
  private applyFlat(): void {
    if (!this.flat) return;
    this.midSprite.visible = false;
    this.coreSprite.visible = false;
    this.staticStarsSprite.visible = false;
    this.starContainer.visible = false;
    this.cursorSprite.visible = false;
    this.rippleSprite.visible = false;
  }

  private initStars(): void {
    for (let i = 0; i < this.sim.stars.length; i += 1) {
      const star = this.sim.stars[i]!;
      const sprite = new Sprite(this.starTextures[star.variant]);
      sprite.anchor.set(0.5);
      sprite.width = star.sizePx;
      sprite.height = star.sizePx;
      this.starSprites.push(sprite);
      this.starContainer.addChild(sprite);
    }
  }

  private applyThemeVisuals(): void {
    const tints = this.isLight ? LIGHT_STAR_TINTS : DARK_STAR_TINTS;
    const alphaMult = this.isLight ? 0.34 : 1.0;
    for (let i = 0; i < this.sim.stars.length; i += 1) {
      const star = this.sim.stars[i]!;
      const sprite = this.starSprites[i]!;
      sprite.tint = tints[star.tintIndex];
      sprite.alpha = star.baseAlpha * alphaMult;
    }
    this.coreSprite.blendMode = this.isLight ? 'normal' : 'add';
    this.coreSprite.alpha = this.isLight ? 0.65 : 0.85;
    this.cursorSprite.blendMode = this.isLight ? 'normal' : 'add';
    this.cursorSprite.tint = this.isLight ? 0x6d28d9 : 0xffffff;
    this.rippleSprite.blendMode = this.isLight ? 'normal' : 'add';
    this.rippleSprite.tint = this.isLight ? 0x6d28d9 : 0xffffff;
  }

  private scheduleProceduralUpgrade(theme: GalaxyThemeColors): void {
    this.cancelIdle?.();
    this.cancelIdle = scheduleIdle(() => {
      this.cancelIdle = null;
      if (this.destroyed) return;
      const nextFar = Texture.from(buildFarNebulaCanvas(theme, DEFAULT_GALAXY_SEED));
      const nextMid = Texture.from(buildMidDustCanvas(theme, DEFAULT_GALAXY_SEED));
      const nextStaticStars = Texture.from(buildStaticStarsCanvas(this.sim.stars, theme.isLight));
      this.farSprite.texture = nextFar;
      this.farTex.destroy(true);
      this.farTex = nextFar;

      this.midSprite.texture = nextMid;
      this.midSprite.visible = true;
      this.midTex?.destroy(true);
      this.midTex = nextMid;

      this.staticStarsSprite.texture = nextStaticStars;
      this.staticStarsTex?.destroy(true);
      this.staticStarsTex = nextStaticStars;
      this.onTexturesReady?.();
    });
  }

  setEffectsEnabled(enabled: boolean): void {
    this.sim.effectsEnabled = enabled;
    if (!enabled) {
      resetGalaxyEffects(this.sim);
      this.syncStars();
      this.cursorSprite.visible = false;
      this.rippleSprite.visible = false;
    }
  }

  setParallax(nx: number, ny: number, reducedMotion: boolean, x?: number, y?: number): void {
    const px = x ?? ((nx + 1) / 2) * this.sim.width;
    const py = y ?? ((ny + 1) / 2) * this.sim.height;
    setGalaxyPointer(this.sim, nx, ny, px, py, reducedMotion);
  }

  pointerLeave(): void {
    clearGalaxyPointer(this.sim);
  }

  pointerClick(x: number, y: number, reducedMotion: boolean): void {
    triggerGalaxyRipple(this.sim, x, y, reducedMotion);
  }

  setPalette(palette: RenderPalette): void {
    if (palette === this.paletteStamp) return;
    this.paletteStamp = palette;
    this.isLight = isLightPalette(palette);
    this.flat = palette.flat;
    const theme = themeColorsOf(palette);

    const nextFallback = Texture.from(this.flat ? buildFlatCanvas(theme) : buildFallbackBackdropCanvas(theme));
    this.farSprite.texture = nextFallback;
    this.farTex.destroy(true);
    this.farTex = nextFallback;

    this.midSprite.visible = false;
    this.midSprite.texture = Texture.EMPTY;
    this.midTex?.destroy(true);
    this.midTex = null;

    this.staticStarsSprite.visible = false;
    this.staticStarsSprite.texture = Texture.EMPTY;
    this.staticStarsTex?.destroy(true);
    this.staticStarsTex = null;

    const nextCore = Texture.from(buildGalaxyCoreCanvas(theme));
    this.coreSprite.texture = nextCore;
    this.coreTex.destroy(true);
    this.coreTex = nextCore;

    this.applyThemeVisuals();
    this.coreSprite.visible = !this.flat;
    this.applyFlat();
    if (!this.flat) this.scheduleProceduralUpgrade(theme);
  }

  draw(scene: Scene, reducedMotion = false, interacting = false): void {
    const now = typeof performance !== 'undefined' ? performance.now() : 0;
    const dtSec = this.lastDrawMs > 0 ? Math.max(0, (now - this.lastDrawMs) / 1000) : 0;
    this.lastDrawMs = now;

    const resized = scene.width !== this.lastW || scene.height !== this.lastH;
    if (resized) {
      this.lastW = scene.width;
      this.lastH = scene.height;
      resizeGalaxy(this.sim, scene.width, scene.height);
      this.farSprite.width = scene.width + FAR_MARGIN_PX * 2;
      this.farSprite.height = scene.height + FAR_MARGIN_PX * 2;
      this.midSprite.width = scene.width + MID_MARGIN_PX * 2;
      this.midSprite.height = scene.height + MID_MARGIN_PX * 2;
      this.staticStarsSprite.width = scene.width;
      this.staticStarsSprite.height = scene.height;
      const coreSize = Math.min(scene.width, scene.height) * 0.92;
      this.coreSprite.width = coreSize;
      this.coreSprite.height = coreSize;
    }

    if (this.flat) {
      this.farSprite.position.set(-FAR_MARGIN_PX, -FAR_MARGIN_PX);
      return;
    }

    const starsMoved = stepGalaxy(this.sim, { dt: dtSec, reducedMotion, interacting });

    this.farSprite.position.set(
      -FAR_MARGIN_PX + this.sim.farParallaxX + this.sim.farDriftX,
      -FAR_MARGIN_PX + this.sim.farParallaxY + this.sim.farDriftY,
    );
    this.midSprite.position.set(
      -MID_MARGIN_PX + this.sim.midParallaxX + this.sim.midDriftX,
      -MID_MARGIN_PX + this.sim.midParallaxY + this.sim.midDriftY,
    );
    this.coreSprite.position.set(
      scene.hub.x - scene.width * 0.04 + this.sim.farParallaxX + this.sim.farDriftX * 0.5,
      scene.hub.y - scene.height * 0.03 + this.sim.farParallaxY + this.sim.farDriftY * 0.5,
    );

    const useStaticStars =
      this.staticStarsTex !== null && (!this.sim.effectsEnabled || (!interacting && this.sim.starsSettled));
    this.staticStarsSprite.visible = useStaticStars;
    this.starContainer.visible = !useStaticStars;
    if (!useStaticStars && (resized || starsMoved)) {
      this.syncStars();
    }
    this.syncOverlays();
  }

  private syncStars(): void {
    const { stars, width, height, starParallaxX, starParallaxY } = this.sim;
    const baseMult = this.isLight ? 0.34 : 1.0;
    for (let i = 0; i < stars.length; i += 1) {
      const s = stars[i]!;
      const sprite = this.starSprites[i]!;
      const mult = starTierMultiplier(s.tier);
      sprite.position.set(s.u * width + starParallaxX * mult + s.dx, s.v * height + starParallaxY * mult + s.dy);
      sprite.alpha = Math.min(1, s.baseAlpha * baseMult + s.bright * (this.isLight ? 0.25 : 0.45));
    }
  }

  private syncOverlays(): void {
    const c = this.sim.cursor;
    const showCursor = this.sim.effectsEnabled && c.alpha > 0.01;
    this.cursorSprite.visible = showCursor;
    if (showCursor) {
      this.cursorSprite.position.set(c.x, c.y);
      this.cursorSprite.alpha = c.alpha * (this.isLight ? 0.14 : 0.65);
    }

    const r = this.sim.ripple;
    const showRipple = this.sim.effectsEnabled && r.active && r.alpha > 0.01;
    this.rippleSprite.visible = showRipple;
    if (showRipple) {
      const diameter = Math.max(4, r.radius * 2);
      this.rippleSprite.position.set(r.x, r.y);
      this.rippleSprite.width = diameter;
      this.rippleSprite.height = diameter;
      this.rippleSprite.alpha = r.alpha * (this.isLight ? 0.22 : 0.72);
    }
  }

  destroy(): void {
    this.destroyed = true;
    this.cancelIdle?.();
    this.cancelIdle = null;
    this.farTex.destroy(true);
    this.midTex?.destroy(true);
    this.staticStarsTex?.destroy(true);
    this.coreTex.destroy(true);
    for (const tex of this.starTextures) tex.destroy(true);
    this.cursorTex.destroy(true);
    this.rippleTex.destroy(true);
    this.container.destroy({ children: true });
  }
}
