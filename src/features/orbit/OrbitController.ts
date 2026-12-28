// Orbit controller: pure TS, no Pixi and no DOM. It owns the EngineState, takes input events,
// decides which frame-rate tier applies and when a frame is needed, and emits intents.
// The renderer draws the Scene it returns; the ticker asks it when to run (the project plan §1.1, §1.6, §1.7).
import {
  FRAME_RATE_TIERS,
  buildScene,
  createEngineState,
  hasActiveTransitions,
  hitTest,
  moveFocus,
  reconcileFocus,
  selectTier,
  setClockMs,
  setHover,
  setReducedMotion,
  step,
  updateLayout,
} from '../../engine';
import type {
  EnginePlanet,
  EngineState,
  FocusAnchor,
  FocusKey,
  FrameTier,
  Scene,
  Viewport,
} from '../../engine';
import { orbitsForUnified } from '../../layout';

/** Interaction keeps the Interacting tier alive for this long after the last input (the project plan §1.7). */
export const INTERACTION_DECAY_MS = 1500;
/** Resting drift freezes after this long without input so long-idle CPU stays under 5% of one core. */
export const RESTING_FREEZE_MS = 15_000;

export type OrbitIntent =
  | { readonly type: 'activate'; readonly planetId: string }
  | { readonly type: 'openActionMenu'; readonly planetId: string }
  | { readonly type: 'openPalette'; readonly orbitId?: string }
  | { readonly type: 'back' }
  /** Click on the hub or on empty space. */
  | { readonly type: 'openOverlay' }
  /** Right-click on empty space: the pointer position in host pixels. */
  | { readonly type: 'openEmptyMenu'; readonly x: number; readonly y: number };

export interface KeyInput {
  readonly key: string;
  readonly shiftKey?: boolean;
  readonly ctrlKey?: boolean;
  readonly altKey?: boolean;
  readonly metaKey?: boolean;
}

export interface OrbitControllerOptions {
  readonly planets: readonly EnginePlanet[];
  readonly viewport: Viewport;
  readonly reducedMotion?: boolean;
  /** Milliseconds on a monotonic clock. Injected so tests control time. */
  readonly now?: () => number;
  /** Wall-clock epoch ms source for clock-positioned orbits. Injected so tests control time. */
  readonly wallClock?: () => number;
  readonly onIntent?: (intent: OrbitIntent) => void;
  readonly onFocusChange?: (planetId: string | null) => void;
  readonly onHoverChange?: (planetId: string | null) => void;
  /** Planet ids in focus order (ring, then slot) changed, after a new planet list or viewport. */
  readonly onLayoutChange?: (orderedIds: readonly string[]) => void;
  /** A frame is needed now, or the tier changed: the ticker must re-read the interval. */
  readonly onWake?: () => void;
}

/** The callbacks that can be replaced after construction. */
export type OrbitHandlers = Pick<
  OrbitControllerOptions,
  'onIntent' | 'onFocusChange' | 'onHoverChange' | 'onLayoutChange' | 'onWake'
>;

const ARROW_KEYS: ReadonlySet<string> = new Set<FocusKey>(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown']);

function isArrowKey(key: string): key is FocusKey {
  return ARROW_KEYS.has(key);
}

function sameViewport(a: Viewport, b: Viewport): boolean {
  return (
    a.width === b.width &&
    a.height === b.height &&
    a.devicePixelRatio === b.devicePixelRatio &&
    a.monitorId === b.monitorId
  );
}

export class OrbitController {
  private engine: EngineState;
  private viewport: Viewport;
  private scene: Scene | null = null;
  private focusedId: string | null = null;
  private lastFocusedId: string | null = null;

  private dirty = true;
  /** True while no frame is scheduled: the ticker sleeps until onWake. */
  private idle = true;
  private notifiedTier: FrameTier | null = null;
  private lastTickMs: number | null = null;

  private visible = true;
  private overlay = false;
  private pointerInside = false;
  private lastInputMs = Number.NEGATIVE_INFINITY;
  private lastActivityMs: number;

  private readonly now: () => number;
  private readonly wallClock: () => number;
  private handlers: OrbitHandlers;
  private lastOrder: readonly string[] = [];

  constructor(options: OrbitControllerOptions) {
    this.handlers = options;
    this.now = options.now ?? ((): number => performance.now());
    this.wallClock = options.wallClock ?? ((): number => Date.now());
    this.lastActivityMs = this.now();
    this.viewport = options.viewport;
    this.engine = createEngineState({
      orbits: orbitsForUnified(options.planets),
      planets: options.planets,
      viewport: options.viewport,
      reducedMotion: options.reducedMotion ?? false,
      clockMs: this.wallClock(),
      clockTzOffsetMinutes: -new Date(this.wallClock()).getTimezoneOffset(),
    });
  }

  /** Replaces the callbacks. The owner calls this when its own callbacks change. */
  setHandlers(handlers: OrbitHandlers): void {
    this.handlers = handlers;
    this.lastOrder = [];
    this.reportOrder();
  }

  // --- Reads -------------------------------------------------------------------------------

  /** Scene of the last frame, built on demand when none exists or the layout changed. */
  getScene(): Scene {
    if (this.scene === null) {
      this.scene = buildScene(this.engine, this.viewport, { focusedId: this.focusedId });
    }
    return this.scene;
  }

  getFocusedId(): string | null {
    return this.focusedId;
  }

  getHoverId(): string | null {
    return this.engine.hoverId;
  }

  tier(): FrameTier {
    return selectTier({
      visible: this.visible,
      reducedMotion: this.engine.reducedMotion,
      interacting: this.isInteracting(),
    });
  }

  /** Time between frames for the current tier. Infinity means the ticker stays stopped. */
  frameIntervalMs(): number {
    const fps = FRAME_RATE_TIERS[this.tier()];
    return fps > 0 ? 1000 / fps : Number.POSITIVE_INFINITY;
  }

  /**
   * Continuous tiers always need frames; Static needs one only after a change. A hidden window needs
   * none, even under reduced motion (selectTier lets reduced motion win, the draw guard does not).
   */
  needsFrame(): boolean {
    if (!this.visible) return false;
    const tier = this.tier();
    if (tier === 'static' || (tier === 'resting' && this.isRestingFrozen())) {
      return this.dirty;
    }
    return true;
  }

  // --- Frame -------------------------------------------------------------------------------

  /** Advances the engine and returns the Scene to draw, or null when no draw is needed. */
  tick(): Scene | null {
    const tier = this.tier();
    const now = this.now();
    if (!this.visible || ((tier === 'static' || (tier === 'resting' && this.isRestingFrozen())) && !this.dirty)) {
      this.sleep(tier);
      return null;
    }
    const dt = this.lastTickMs === null ? 0 : (now - this.lastTickMs) / 1000;
    this.lastTickMs = now;
    this.engine = step(this.engine, dt);
    this.scene = buildScene(this.engine, this.viewport, { focusedId: this.focusedId });
    this.dirty = false;
    this.notifiedTier = tier;
    if (!this.needsFrame()) this.sleep(tier);
    else this.idle = false;
    return this.scene;
  }

  // --- Inputs ------------------------------------------------------------------------------

  pointerMove(x: number, y: number): void {
    this.pointerInside = true;
    this.touch();
    this.updateHover(hitTest(this.getScene(), x, y));
    this.invalidate();
  }

  pointerLeave(): void {
    this.pointerInside = false;
    this.touch();
    this.updateHover(null);
    this.invalidate();
  }

  click(x: number, y: number): void {
    this.touch();
    const id = hitTest(this.getScene(), x, y);
    this.emit(id === null ? { type: 'openOverlay' } : { type: 'activate', planetId: id });
    this.invalidate();
  }

  /** Right-click: the menu of the planet under the pointer, or the menu of empty space. Never activates anything. */
  contextMenu(x: number, y: number): void {
    this.touch();
    const id = hitTest(this.getScene(), x, y);
    this.emit(id === null ? { type: 'openEmptyMenu', x, y } : { type: 'openActionMenu', planetId: id });
    this.invalidate();
  }

  /** Returns true when the key was used, so the caller can preventDefault. Tab is never used. */
  handleKey(input: KeyInput): boolean {
    if (input.ctrlKey === true || input.altKey === true || input.metaKey === true) return false;
    if (isArrowKey(input.key)) {
      this.touch();
      this.setFocus(moveFocus(this.getScene(), this.focusedId, input.key));
      this.invalidate();
      return true;
    }
    switch (input.key) {
      case 'Enter':
        return this.activateFocused(input.shiftKey === true);
      case '/':
        this.touch();
        this.emit({ type: 'openPalette' });
        this.invalidate();
        return true;
      case 'Escape':
        this.touch();
        this.clearFocus();
        this.emit({ type: 'back' });
        this.invalidate();
        return true;
      default:
        return false;
    }
  }

  focusPlanet(planetId: string): void {
    if (!this.getScene().planets.some((planet) => planet.id === planetId)) return;
    this.touch();
    this.setFocus(planetId);
    this.invalidate();
  }

  /** The orbit got DOM focus (Tab in): restore the last planet or start at the first. */
  enterFocus(): void {
    const scene = this.getScene();
    const restorable = scene.planets.some((planet) => planet.id === this.lastFocusedId);
    this.setFocus(restorable ? this.lastFocusedId : moveFocus(scene, null, 'ArrowRight'));
    this.invalidate();
  }

  /** The orbit lost DOM focus: hide the focus ring but remember the planet. */
  leaveFocus(): void {
    this.setFocus(null);
    this.invalidate();
  }

  setViewport(viewport: Viewport): void {
    if (sameViewport(this.viewport, viewport)) return;
    this.viewport = viewport;
    this.engine = updateLayout(this.engine, viewport);
    this.scene = null;
    this.reportOrder();
    this.invalidate();
  }

  /** New planet list. Orbits come from the unified layout; placed planets keep their slots and phases. */
  setPlanets(planets: readonly EnginePlanet[]): void {
    if (planets === this.engine.planets) return;
    this.applyLayout(planets);
  }

  /** Syncs the injected wall-clock time for clock-positioned orbits (used on a 1-minute cadence). */
  syncWallClock(): void {
    const now = this.wallClock();
    this.engine = setClockMs(this.engine, now, -new Date(now).getTimezoneOffset());
    this.scene = null;
    this.invalidate();
  }

  private applyLayout(planets: readonly EnginePlanet[]): void {
    this.lastActivityMs = this.now();
    const anchor = this.focusAnchor();
    const orbits = orbitsForUnified(planets);
    this.engine = updateLayout(this.engine, this.viewport, planets, orbits);
    this.scene = null;
    if (this.focusedId !== null) {
      this.setFocus(reconcileFocus(this.getScene(), anchor));
    }
    this.reportOrder();
    this.invalidate();
  }

  /** Something outside the engine changed what is drawn (a theme, an icon texture): draw again. */
  requestRedraw(): void {
    this.invalidate();
  }

  setVisible(visible: boolean): void {
    if (this.visible === visible) return;
    this.visible = visible;
    if (visible) this.lastActivityMs = this.now();
    // The ticker ends its loop without another tick, so note here that it has to be woken again.
    if (!visible) this.sleep(this.tier());
    this.invalidate();
  }

  setReducedMotion(reducedMotion: boolean): void {
    if (this.engine.reducedMotion === reducedMotion) return;
    this.engine = setReducedMotion(this.engine, reducedMotion);
    if (!reducedMotion) this.lastActivityMs = this.now();
    this.invalidate();
  }

  /** Overlay open means interacting (the project plan §1.7). Fed by the `shell:state` event. */
  setOverlay(open: boolean): void {
    if (this.overlay === open) return;
    this.overlay = open;
    this.lastActivityMs = this.now();
    this.invalidate();
  }

  /** Losing window focus returns to Resting at once: hover and recent input stop counting. */
  setWindowFocused(focused: boolean): void {
    if (!focused) {
      this.pointerInside = false;
      this.lastInputMs = Number.NEGATIVE_INFINITY;
      this.updateHover(null);
    }
    this.invalidate();
  }

  // --- Internals ---------------------------------------------------------------------------

  private isInteracting(): boolean {
    return (
      this.overlay ||
      this.pointerInside ||
      hasActiveTransitions(this.engine) ||
      this.now() - this.lastInputMs < INTERACTION_DECAY_MS
    );
  }

  private isRestingFrozen(): boolean {
    return !this.isInteracting() && this.now() - this.lastActivityMs >= RESTING_FREEZE_MS;
  }

  private touch(): void {
    const now = this.now();
    this.lastInputMs = now;
    this.lastActivityMs = now;
  }

  private activateFocused(openMenu: boolean): boolean {
    if (this.focusedId === null) return false;
    this.touch();
    this.emit({ type: openMenu ? 'openActionMenu' : 'activate', planetId: this.focusedId });
    this.invalidate();
    return true;
  }

  private updateHover(planetId: string | null): void {
    if (this.engine.hoverId === planetId) return;
    this.engine = setHover(this.engine, planetId);
    this.handlers.onHoverChange?.(planetId);
  }

  private setFocus(planetId: string | null): void {
    if (planetId !== null) this.lastFocusedId = planetId;
    if (this.focusedId === planetId) return;
    this.focusedId = planetId;
    this.handlers.onFocusChange?.(planetId);
  }

  private emit(intent: OrbitIntent): void {
    this.handlers.onIntent?.(intent);
  }

  /** Reports the focus order after a layout change, but only when it differs from the last report. */
  private reportOrder(): void {
    const next = this.getScene()
      .planets.filter((planet) => planet.exiting !== true)
      .map((planet) => planet.id);
    const same = next.length === this.lastOrder.length && next.every((id, index) => id === this.lastOrder[index]);
    if (same) return;
    this.lastOrder = next;
    this.handlers.onLayoutChange?.(next);
  }

  private clearFocus(): void {
    this.lastFocusedId = null;
    this.setFocus(null);
  }

  private focusAnchor(): FocusAnchor | null {
    const current = this.focusedId;
    if (current === null) return null;
    const planet = this.getScene().planets.find((candidate) => candidate.id === current);
    return planet === undefined ? null : { id: planet.id, orbitId: planet.orbitId, slot: planet.slot };
  }

  /** Marks the scene stale and wakes the ticker when it sleeps or when the tier changed. */
  private invalidate(): void {
    this.dirty = true;
    const tier = this.tier();
    if (!this.needsFrame()) return;
    if (this.idle || tier !== this.notifiedTier) {
      this.idle = false;
      this.notifiedTier = tier;
      this.handlers.onWake?.();
    }
  }

  private sleep(tier: FrameTier): void {
    this.idle = true;
    this.lastTickMs = null;
    this.notifiedTier = tier;
  }
}
