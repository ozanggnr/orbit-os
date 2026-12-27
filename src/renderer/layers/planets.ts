// Planets: pooled pre-rendered spheres with domain-tinted rings, moon badges, git dirty ring segments,
// live Claude session pulse rings, and urgency-only glow. Zero per-frame allocation.
import { Container, Sprite } from 'pixi.js';
import type { Texture } from 'pixi.js';
import type { Scene, ScenePlanet } from '../../engine';
import type { IconAtlas, ShapeTextures } from '../atlas';
import type { IconKeySource } from '../iconCache';
import { isLightPalette, orbitTint } from '../palette';
import type { RenderPalette } from '../palette';
import { ViewPool } from '../viewPool';
import { PLANET_HOVER_SCALE } from './planetMetrics';

export const PLANET_RING_ALPHA_DARK = 0.65;
export const PLANET_RING_ALPHA_LIGHT = 0.88;
const HOVER_SCALE = PLANET_HOVER_SCALE;
const GLOW_SCALE = 2.1;
const FOCUS_RING_SCALE = 1.3;
const SEGMENT_RING_SCALE = 1.16;
const ICON_SCALE = 0.48;
/** App pictures are round and drawn with their own backing, so they fill more of the planet than a glyph. */
const APP_IMAGE_SCALE = 0.72;
const NO_TINT = 0xffffff;
const MOON_SCALE = 0.24;
const FALLBACK_DOT_SCALE = 0.18;
const FALLBACK_ALPHA = 0.6;
const GLOW_ALPHA_URGENT = 0.5;
const PAST_ALPHA = 0.48;

export interface PlanetRenderMeta {
  readonly hasBadge: boolean;
  readonly isDirtyRepo: boolean;
  readonly isLiveSession: boolean;
  readonly isPast: boolean;
  readonly isNew?: boolean;
}

interface PlanetView {
  readonly root: Container;
  readonly glow: Sprite;
  readonly body: Sprite;
  readonly border: Sprite;
  readonly statusRing: Sprite;
  readonly focusRing: Sprite;
  readonly icon: Sprite;
  readonly moon: Sprite;
}

function makeSprite(texture: Texture): Sprite {
  const sprite = new Sprite(texture);
  sprite.anchor.set(0.5);
  return sprite;
}

function setSize(sprite: Sprite, size: number): void {
  sprite.width = size;
  sprite.height = size;
}

function domainTintOf(orbitId: string, palette: RenderPalette): number {
  const tint = orbitTint(palette, orbitId);
  if (tint !== undefined) return tint.color;
  if (orbitId === 'day') return palette.domainTime.color;
  if (orbitId === 'favorites' || orbitId === 'tools') return palette.domainTool.color;
  return palette.domainEng.color;
}

export class PlanetLayer {
  readonly container = new Container();
  private readonly pool: ViewPool<PlanetView>;
  private icons: ReadonlyMap<string, IconKeySource> = new Map();
  private meta: ReadonlyMap<string, PlanetRenderMeta> = new Map();
  private reducedMotion = false;
  private pulsePhase = 0;

  constructor(
    private readonly shapes: ShapeTextures,
    private readonly atlas: IconAtlas,
  ) {
    this.pool = new ViewPool<PlanetView>({
      create: () => this.createView(),
      bind: (view) => {
        view.root.visible = true;
      },
      hide: (view) => {
        view.root.visible = false;
      },
      destroy: (view) => view.root.destroy({ children: true }),
    });
  }

  setIcons(icons: ReadonlyMap<string, IconKeySource>): void {
    this.icons = icons;
  }

  setMeta(meta: ReadonlyMap<string, PlanetRenderMeta>, reducedMotion: boolean): void {
    this.meta = meta;
    this.reducedMotion = reducedMotion;
  }

  draw(scene: Scene, palette: RenderPalette): void {
    if (!this.reducedMotion) this.pulsePhase = (this.pulsePhase + 0.04) % (Math.PI * 2);
    this.pool.beginFrame();
    for (const planet of scene.planets) this.update(this.pool.acquire(planet.id), planet, palette);
    this.pool.endFrame();
  }

  destroy(): void {
    this.pool.destroy();
    this.container.destroy({ children: true });
  }

  private createView(): PlanetView {
    const root = new Container();
    const view: PlanetView = {
      root,
      glow: makeSprite(this.shapes.glow),
      body: makeSprite(this.shapes.sphere),
      border: makeSprite(this.shapes.ringThin),
      statusRing: makeSprite(this.shapes.ringDashed),
      focusRing: makeSprite(this.shapes.ringThick),
      icon: makeSprite(this.shapes.disc),
      moon: makeSprite(this.shapes.moon),
    };
    root.addChild(view.glow, view.body, view.border, view.statusRing, view.icon, view.moon, view.focusRing);
    this.container.addChild(root);
    return view;
  }

  private update(view: PlanetView, planet: ScenePlanet, palette: RenderPalette): void {
    const hovered = planet.state === 'hover';
    const info = this.meta.get(planet.id);
    const presence = planet.presence;
    const presenceScale = presence >= 1 ? 1 : 0.65 + 0.35 * presence;
    const size = (hovered ? planet.size * HOVER_SCALE : planet.size) * presenceScale;
    const domainColor = domainTintOf(planet.orbitId, palette);

    view.root.alpha = info?.isPast ? presence * PAST_ALPHA : presence;
    view.root.position.set(planet.x, planet.y);

    setSize(view.body, size);
    view.body.tint = hovered ? palette.planetBodyHover.color : palette.planetBody.color;

    setSize(view.border, size);
    view.border.tint = domainColor;
    const light = isLightPalette(palette);
    view.border.alpha = hovered ? (light ? 1 : 0.95) : light ? PLANET_RING_ALPHA_LIGHT : PLANET_RING_ALPHA_DARK;

    // Urgency is the only thing that glows.
    const urgent = planet.state === 'urgent';
    view.glow.visible = urgent;
    if (urgent) {
      setSize(view.glow, size * GLOW_SCALE);
      view.glow.tint = palette.urgent.color;
      view.glow.alpha = GLOW_ALPHA_URGENT;
    }

    this.updateStatusRing(view, info, size, domainColor, palette);

    view.focusRing.visible = planet.state === 'focus';
    if (view.focusRing.visible) {
      setSize(view.focusRing, size * FOCUS_RING_SCALE);
      view.focusRing.tint = palette.focus.color;
    }

    const showNew = info?.isNew === true;
    view.moon.visible = showNew || (info?.hasBadge ?? false);
    if (view.moon.visible) {
      const moonSize = Math.max(8, size * MOON_SCALE);
      setSize(view.moon, moonSize);
      view.moon.position.set(size * 0.36, -size * 0.36);
      view.moon.tint = showNew ? palette.accent.color : urgent ? palette.urgent.color : domainColor;
    }

    this.updateIcon(view, planet, size, palette);
  }

  private updateStatusRing(
    view: PlanetView,
    info: PlanetRenderMeta | undefined,
    size: number,
    domainColor: number,
    palette: RenderPalette,
  ): void {
    if (info?.isDirtyRepo) {
      view.statusRing.visible = true;
      setSize(view.statusRing, size * SEGMENT_RING_SCALE);
      view.statusRing.tint = palette.warning.color;
      view.statusRing.alpha = 0.85;
      return;
    }
    if (info?.isLiveSession) {
      view.statusRing.visible = true;
      const pulse = this.reducedMotion ? 0 : 0.5 + 0.5 * Math.sin(this.pulsePhase);
      setSize(view.statusRing, size * (1.14 + pulse * 0.1));
      view.statusRing.tint = domainColor;
      view.statusRing.alpha = this.reducedMotion ? 0.55 : 0.35 + pulse * 0.45;
      return;
    }
    view.statusRing.visible = false;
  }

  private updateIcon(view: PlanetView, planet: ScenePlanet, size: number, palette: RenderPalette): void {
    const ref = this.icons.get(planet.id);
    const texture = ref === undefined ? null : this.atlas.get(ref);
    const isApp = ref?.kind === 'app';
    // App pictures carry their own backing disc and colours, so they are never tinted (UI-8a).
    view.icon.tint = isApp ? NO_TINT : palette.planetIcon.color;
    if (texture === null) {
      if (view.icon.texture !== this.shapes.disc) view.icon.texture = this.shapes.disc;
      setSize(view.icon, size * FALLBACK_DOT_SCALE);
      view.icon.alpha = FALLBACK_ALPHA;
      return;
    }
    if (view.icon.texture !== texture) view.icon.texture = texture;
    setSize(view.icon, size * (isApp ? APP_IMAGE_SCALE : ICON_SCALE));
    view.icon.alpha = 1;
  }
}
