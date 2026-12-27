// Draws the engine Scene with PixiJS. No business logic and no IPC: the controller decides what and when.
// WebGL only (WebGPU is not preferred), transparent background, resolution min(devicePixelRatio, 2),
// its own ticker stopped (renderer/ticker.ts is the only ticker), and recovery from a lost WebGL context.
import 'pixi.js/unsafe-eval'; // Pixi's shader helpers use `new Function`, which the app CSP forbids.
import { Application, Container, Ticker as PixiTicker } from 'pixi.js';
import type { Scene } from '../engine';
import { IconAtlas, createHubTextures, createShapeTextures } from './atlas';
import type { AppImageLoader, HubTextures } from './atlas';
import { ContextRecovery } from './contextRecovery';
import type { RendererStatus } from './contextRecovery';
import type { AppImageChoice } from '../shared/appImage/compose';
import type { IconKeySource } from './iconCache';
import { HubLayer, PlanetLayer, RingLayer, BackgroundLayer } from './layers';
import type { PlanetRenderMeta } from './layers';
import type { RenderPalette } from './palette';

export const MAX_RESOLUTION = 1.5;
export const CONTEXT_RESTORE_TIMEOUT_MS = 2000;

export function resolutionFor(devicePixelRatio: number): number {
  return Math.min(Number.isFinite(devicePixelRatio) && devicePixelRatio > 0 ? devicePixelRatio : 1, MAX_RESOLUTION);
}

/** Pixi keeps a second, global loop at 60 fps for its housekeeping. It would run in the stopped tiers too. */
function stopPixiSystemTicker(): void {
  PixiTicker.system.autoStart = false;
  PixiTicker.system.stop();
}

export interface OrbitRendererOptions {
  readonly host: HTMLElement;
  readonly width: number;
  readonly height: number;
  readonly devicePixelRatio: number;
  readonly palette: RenderPalette;
  readonly onStatus: (status: RendererStatus) => void;
  /** A frame is needed outside the ticker's own schedule: an icon finished loading, or a ring name is still easing. */
  readonly onIconLoaded: () => void;
  readonly loadAppImage?: AppImageLoader | undefined;
}

interface Gpu {
  readonly app: Application;
  readonly hubTextures: HubTextures;
  readonly atlas: IconAtlas;
  readonly background: BackgroundLayer;
  readonly rings: RingLayer;
  readonly planets: PlanetLayer;
  readonly hub: HubLayer;
}

export class OrbitRenderer {
  private gpu: Gpu | null = null;
  private lastScene: Scene | null = null;
  private icons: ReadonlyMap<string, IconKeySource> = new Map();
  private appImages: AppImageChoice = 'auto';
  private planetMeta: ReadonlyMap<string, PlanetRenderMeta> = new Map();
  private reducedMotion = false;
  private interacting = false;
  private palette: RenderPalette;
  private width: number;
  private height: number;
  private devicePixelRatio: number;
  private destroyed = false;
  private readonly recovery: ContextRecovery;

  private constructor(private readonly options: OrbitRendererOptions) {
    this.palette = options.palette;
    this.width = options.width;
    this.height = options.height;
    this.devicePixelRatio = options.devicePixelRatio;
    this.recovery = new ContextRecovery({
      restoreTimeoutMs: CONTEXT_RESTORE_TIMEOUT_MS,
      reinit: () => this.reinit(),
      onStatus: (status) => {
        options.onStatus(status);
        if (status === 'ok') this.redraw();
      },
    });
  }

  /** Rejects when WebGL is not available; the caller shows the degraded message. */
  static async create(options: OrbitRendererOptions): Promise<OrbitRenderer> {
    const renderer = new OrbitRenderer(options);
    renderer.gpu = await renderer.build();
    return renderer;
  }

  get status(): RendererStatus {
    return this.recovery.status;
  }

  draw(scene: Scene): void {
    this.lastScene = scene;
    this.redraw();
  }

  /** Which picture apps get (UI-8a). A change drops the app textures; the next draw composes them again. */
  setAppImages(choice: AppImageChoice): void {
    this.appImages = choice;
    this.gpu?.atlas.setChoice(choice);
  }

  /** Planet id to icon reference. The next draw uses it. */
  setIcons(icons: ReadonlyMap<string, IconKeySource>): void {
    this.icons = icons;
    this.gpu?.planets.setIcons(icons);
  }

  /** Planet visual metadata (badge moons, git dirty segments, live pulse, past dimming). */
  setPlanetMeta(meta: ReadonlyMap<string, PlanetRenderMeta>, reducedMotion: boolean): void {
    this.planetMeta = meta;
    this.reducedMotion = reducedMotion;
    this.gpu?.planets.setMeta(meta, reducedMotion);
  }

  /** Updates interactive galaxy pointer state (parallax, cursor light, star repulsion). */
  setParallax(nx: number, ny: number, reducedMotion: boolean, x?: number, y?: number): void {
    this.reducedMotion = reducedMotion;
    this.interacting = !reducedMotion;
    this.gpu?.background.setParallax(nx, ny, reducedMotion, x, y);
  }

  pointerLeave(): void {
    this.interacting = false;
    this.gpu?.background.pointerLeave();
  }

  pointerClick(x: number, y: number, reducedMotion: boolean): void {
    this.reducedMotion = reducedMotion;
    if (!reducedMotion) this.interacting = true;
    this.gpu?.background.pointerClick(x, y, reducedMotion);
  }

  /** Toggles interactive galaxy effects (used by perf:orbit to benchmark effects on vs off). */
  setGalaxyEffectsEnabled(enabled: boolean): void {
    this.gpu?.background.setEffectsEnabled(enabled);
  }

  setPalette(palette: RenderPalette): void {
    if (palette === this.palette) return;
    this.palette = palette;
    const gpu = this.gpu;
    if (gpu === null) return;
    gpu.background.setPalette(palette);
    const next = createHubTextures(palette);
    gpu.hub.setTextures(next);
    gpu.hubTextures.body.destroy(true);
    gpu.hubTextures.empty.destroy(true);
    this.gpu = { ...gpu, hubTextures: next };
    this.redraw();
  }

  /** New size or devicePixelRatio. The resolution is capped at 1.5 and applied without a rebuild. */
  resize(width: number, height: number, devicePixelRatio: number): void {
    this.width = width;
    this.height = height;
    this.devicePixelRatio = devicePixelRatio;
    this.gpu?.app.renderer.resize(width, height, resolutionFor(devicePixelRatio));
    this.redraw();
  }

  destroy(): void {
    this.destroyed = true;
    this.recovery.destroy();
    this.teardown();
  }

  private redraw(): void {
    const gpu = this.gpu;
    const scene = this.lastScene;
    if (gpu === null || scene === null || this.destroyed || this.recovery.status === 'degraded') return;
    gpu.background.draw(scene, this.reducedMotion, this.interacting);
    gpu.rings.draw(scene, this.palette, performance.now(), this.reducedMotion);
    gpu.planets.draw(scene, this.palette);
    gpu.hub.draw(scene, this.palette, scene.planets.length === 0 && scene.overflowIds.length === 0);
    gpu.app.renderer.render(gpu.app.stage);
    // A ring name that is still easing needs the next frame, even when nothing else moves.
    if (gpu.rings.isEasing) this.options.onIconLoaded();
    PixiTicker.system.update(); // Pixi frees unused GPU resources from here; its own loop is stopped.
  }

  private async build(): Promise<Gpu> {
    const app = new Application();
    await app.init({
      preference: 'webgl',
      backgroundAlpha: 0,
      antialias: false,
      autoDensity: true,
      autoStart: false,
      sharedTicker: false,
      powerPreference: 'low-power',
      hello: false,
      width: this.width,
      height: this.height,
      resolution: resolutionFor(this.devicePixelRatio),
    });
    app.ticker.stop();
    stopPixiSystemTicker();
    if (this.destroyed) {
      app.destroy(true, { children: true });
      throw new Error('Renderer was destroyed while it started');
    }
    const canvas = app.canvas;
    canvas.setAttribute('aria-hidden', 'true');
    canvas.addEventListener('webglcontextlost', this.onContextLost);
    canvas.addEventListener('webglcontextrestored', this.onContextRestored);
    this.options.host.appendChild(canvas);

    const shapes = createShapeTextures();
    const hubTextures = createHubTextures(this.palette);
    const atlas = new IconAtlas(this.options.onIconLoaded, this.options.loadAppImage);
    atlas.setChoice(this.appImages);
    const background = new BackgroundLayer(this.palette, () => {
      if (!this.destroyed) this.redraw();
    });
    const rings = new RingLayer();
    const planets = new PlanetLayer(shapes, atlas);
    const hub = new HubLayer(shapes, hubTextures);
    planets.setIcons(this.icons);
    planets.setMeta(this.planetMeta, this.reducedMotion);
    const layers: Container = app.stage;
    layers.addChild(background.container, rings.container, planets.container, hub.container);
    return { app, hubTextures, atlas, background, rings, planets, hub };
  }

  private readonly onContextLost = (event: Event): void => {
    event.preventDefault(); // lets the browser restore the context
    this.recovery.lost();
  };

  private readonly onContextRestored = (): void => {
    this.recovery.restored();
  };

  private async reinit(): Promise<boolean> {
    this.teardown();
    try {
      this.gpu = await this.build();
      this.redraw(); // a restore event may have come before the build finished
      return true;
    } catch {
      return false;
    }
  }

  private teardown(): void {
    const gpu = this.gpu;
    this.gpu = null;
    if (gpu === null) return;
    gpu.app.canvas.removeEventListener('webglcontextlost', this.onContextLost);
    gpu.app.canvas.removeEventListener('webglcontextrestored', this.onContextRestored);
    gpu.background.destroy();
    gpu.atlas.destroy();
    gpu.app.destroy(true, { children: true, texture: true });
  }
}
