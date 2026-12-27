// Runtime glue for the orbit: owns the controller, the renderer and the ticker, and feeds them DOM events.
// No drawing and no rules here: the controller decides, the renderer draws, the ticker schedules.
import { useEffect, useRef, useState } from 'react';
import { minuteClock } from '../../shared/minuteClock';
import type { RefObject } from 'react';
import { hitTestClockArc } from '../../engine';
import type { EnginePlanet, Scene } from '../../engine';
import type { PlanetDisplay } from '../../ipc/mapping';
import type { RendererStatus } from '../../renderer/contextRecovery';
import type { PlanetRenderMeta } from '../../renderer/layers';
import type { OrbitRenderer, OrbitRendererOptions } from '../../renderer/OrbitRenderer';
import { forcedColorsActive, forcedPalette, resolveFromDocument, watchForcedColors } from '../../renderer/forcedColors';
import { paletteFor } from '../../renderer/palette';
import { ipc } from '../../ipc/client';
import type { FrameDiag, FrameDiagLink } from '../../renderer/frameDiag';
import { startFrameDiag } from '../../renderer/frameDiag';
import { createTicker } from '../../renderer/ticker';
import type { Ticker } from '../../renderer/ticker';
import { isOverlayOpen, isShellVisible, useShellStore } from '../../state/shell.store';
import { useSettingsStore } from '../../state/settings.store';
import { useUiStore } from '../../state/ui.store';
import { DARK_COLORS, LIGHT_COLORS } from '../../ui/tokens';
import { OrbitController } from './OrbitController';
import type { OrbitIntent } from './OrbitController';

/** What the runtime needs of the renderer. Tests pass a fake. */
export type RendererLike = Pick<OrbitRenderer, 'draw' | 'setIcons' | 'setPalette' | 'resize' | 'destroy'> & {
  readonly setPlanetMeta?: OrbitRenderer['setPlanetMeta'];
  readonly setAppImages?: OrbitRenderer['setAppImages'];
  readonly setParallax?: (nx: number, ny: number, reducedMotion: boolean, x?: number, y?: number) => void;
  readonly pointerLeave?: () => void;
  readonly pointerClick?: (x: number, y: number, reducedMotion: boolean) => void;
};
export type RendererFactory = (options: OrbitRendererOptions) => Promise<RendererLike>;

export interface HoverInfo {
  readonly id: string;
  readonly x: number;
  readonly y: number;
  readonly size: number;
}

export interface ArcHoverInfo {
  readonly planetId: string;
  readonly x: number;
  readonly y: number;
}

export interface OverflowBadge {
  readonly orbitId: string;
  readonly count: number;
  readonly x: number;
  readonly y: number;
}

export interface OrbitRuntimeInput {
  /** The element the renderer mounts its canvas in. Owned by the caller. */
  readonly hostRef: RefObject<HTMLDivElement | null>;
  readonly planets: readonly EnginePlanet[];
  readonly display: ReadonlyMap<string, PlanetDisplay>;
  readonly newlyAddedIds?: ReadonlySet<string>;
  readonly reducedMotion: boolean;
  readonly theme: 'dark' | 'light';
  readonly onIntent: (intent: OrbitIntent) => void;
  readonly onFirstHoverNew?: (planetId: string) => void;
  readonly onFrame?: (scene: Scene) => void;
  readonly createRenderer: RendererFactory;
}

export interface OrbitRuntime {
  readonly controller: OrbitController;
  readonly rendererStatus: RendererStatus;
  readonly focusedId: string | null;
  readonly hover: HoverInfo | null;
  readonly hoverArc: ArcHoverInfo | null;
  /** Planet ids in focus order (ring, then slot) for the screen-reader mirror. */
  readonly orderedIds: readonly string[];
  /** One "+N" badge per orbit that has overflow planets. */
  readonly overflow: readonly OverflowBadge[];
  /** Updates interactive background pointer state (parallax + cursor light/repulsion). */
  readonly setParallax: (nx: number, ny: number, x?: number, y?: number) => void;
  /** Checks for Day-ring arc hover at scene coordinates (x, y). */
  readonly inspectArc: (x: number, y: number) => void;
  /** Clears hovered Day-ring arc and notifies background pointer leave. */
  readonly pointerLeave: () => void;
  /** Triggers interactive background click ripple at scene coordinates (x, y). */
  readonly pointerClick: (x: number, y: number) => void;
}

const PRIMARY_MONITOR = 'primary';
const FALLBACK_SIZE_PX = 1;

/** The palette to draw with: system colors under forced colors, the theme tokens otherwise. */
function paletteOf(theme: 'dark' | 'light'): ReturnType<typeof paletteFor> {
  if (forcedColorsActive(window)) {
    try {
      return forcedPalette(resolveFromDocument(document));
    } catch {
      // A color the browser reports in a form we cannot read: keep the themed palette rather than a broken one.
    }
  }
  return paletteFor(theme === 'light' ? LIGHT_COLORS : DARK_COLORS);
}

/** Bumps when forced colors (or the system colors under it) change, so the canvas redraws with the new palette. */
function useForcedColorsEpoch(): number {
  const [epoch, setEpoch] = useState(0);
  useEffect(() => watchForcedColors(window, () => setEpoch((value) => value + 1)), []);
  return epoch;
}

function hoverOf(scene: Scene, id: string | null): HoverInfo | null {
  const planet = id === null ? undefined : scene.planets.find((candidate) => candidate.id === id);
  return planet === undefined ? null : { id: planet.id, x: planet.x, y: planet.y, size: planet.size };
}

function iconsOf(display: ReadonlyMap<string, PlanetDisplay>): ReadonlyMap<string, PlanetDisplay['icon']> {
  return new Map([...display].map(([id, entry]) => [id, entry.icon] as const));
}

function metaOf(
  planets: readonly EnginePlanet[],
  display: ReadonlyMap<string, PlanetDisplay>,
  newlyAddedIds?: ReadonlySet<string>,
): ReadonlyMap<string, PlanetRenderMeta> {
  const now = Date.now();
  const out = new Map<string, PlanetRenderMeta>();
  for (const planet of planets) {
    const entry = display.get(planet.id);
    if (entry === undefined) continue;
    const sub = (entry.subtitle ?? '').toLowerCase();
    const isDirtyRepo =
      entry.providerId === 'git' &&
      (sub.includes('dirty') || sub.includes('modified') || (typeof entry.badge === 'number' && entry.badge > 0));
    const isLiveSession =
      entry.providerId === 'claude-sessions' &&
      (planet.urgency === 'now' || entry.badge === 'live' || sub.includes('active'));
    const isPast =
      planet.orbitId === 'day' &&
      typeof planet.endsAt === 'number' &&
      planet.endsAt < now;
    out.set(planet.id, {
      hasBadge: entry.badge !== null,
      isDirtyRepo,
      isLiveSession,
      isPast,
      isNew: newlyAddedIds?.has(planet.id) ?? false,
    });
  }
  return out;
}

function overflowOf(scene: Scene, planets: readonly EnginePlanet[]): OverflowBadge[] {
  if (scene.overflowIds.length === 0) return [];
  const byId = new Map(planets.map((p) => [p.id, p.orbitId] as const));
  const counts = new Map<string, number>();
  for (const id of scene.overflowIds) {
    const orbitId = byId.get(id);
    if (orbitId !== undefined) counts.set(orbitId, (counts.get(orbitId) ?? 0) + 1);
  }
  const badges: OverflowBadge[] = [];
  for (const orbit of scene.orbits) {
    const count = counts.get(orbit.id) ?? 0;
    if (count > 0 && orbit.radius > 0) {
      badges.push({ orbitId: orbit.id, count, x: scene.hub.x + orbit.radius, y: scene.hub.y });
    }
  }
  return badges;
}

export function useOrbitRuntime(input: OrbitRuntimeInput): OrbitRuntime {
  const { hostRef, planets, display, newlyAddedIds, reducedMotion, theme, onIntent, onFirstHoverNew, onFrame, createRenderer } = input;
  const rendererRef = useRef<RendererLike | null>(null);
  const appImages = useSettingsStore((state) => state.values.appImages);
  const tickerRef = useRef<Ticker | null>(null);
  const onFrameRef = useRef(onFrame);
  const newlyAddedRef = useRef(newlyAddedIds);
  const onFirstHoverNewRef = useRef(onFirstHoverNew);
  useEffect(() => {
    onFrameRef.current = onFrame;
    newlyAddedRef.current = newlyAddedIds;
    onFirstHoverNewRef.current = onFirstHoverNew;
  });
  const [rendererStatus, setRendererStatus] = useState<RendererStatus>('ok');
  const [focusedId, setFocusedId] = useState<string | null>(null);
  const [hover, setHover] = useState<HoverInfo | null>(null);
  const [hoverArc, setHoverArc] = useState<ArcHoverInfo | null>(null);
  const [orderedIds, setOrderedIds] = useState<readonly string[]>([]);
  const [overflow, setOverflow] = useState<readonly OverflowBadge[]>([]);

  const [controller] = useState(
    () =>
      new OrbitController({
        planets,
        viewport: { width: FALLBACK_SIZE_PX, height: FALLBACK_SIZE_PX, devicePixelRatio: 1, monitorId: PRIMARY_MONITOR },
        reducedMotion,
      }),
  );

  const planetsRef = useRef(planets);
  useEffect(() => {
    planetsRef.current = planets;
  });

  useEffect(() => {
    controller.setHandlers({
      onIntent,
      onFocusChange: setFocusedId,
      onHoverChange: (id) => {
        setHover(hoverOf(controller.getScene(), id));
        if (id !== null) {
          setHoverArc(null);
          if (newlyAddedRef.current?.has(id)) onFirstHoverNewRef.current?.(id);
        }
      },
      onLayoutChange: (ids) => {
        setOrderedIds(ids);
        setOverflow(overflowOf(controller.getScene(), planetsRef.current));
      },
      onWake: () => tickerRef.current?.wake(),
    });
  }, [controller, onIntent]);

  useEffect(() => controller.setPlanets(planets), [controller, planets]);
  useEffect(() => controller.setReducedMotion(reducedMotion), [controller, reducedMotion]);

  useEffect(() => {
    return minuteClock.subscribe(() => controller.syncWallClock());
  }, [controller]);

  useEffect(() => {
    rendererRef.current?.setIcons(iconsOf(display));
    rendererRef.current?.setPlanetMeta?.(metaOf(planets, display, newlyAddedIds), reducedMotion);
    controller.requestRedraw();
  }, [controller, planets, display, newlyAddedIds, reducedMotion]);

  useEffect(() => {
    rendererRef.current?.setAppImages?.(appImages);
    controller.requestRedraw();
  }, [controller, appImages]);

  const forcedEpoch = useForcedColorsEpoch();
  useEffect(() => {
    rendererRef.current?.setPalette(paletteOf(theme));
    controller.requestRedraw();
  }, [controller, theme, forcedEpoch]);

  useVisibility(controller);
  useRendererLifecycle({
    controller,
    hostRef,
    rendererRef,
    tickerRef,
    createRenderer,
    planets,
    display,
    newlyAddedIds,
    reducedMotion,
    theme,
    setRendererStatus,
    onFrameRef,
  });

  const setParallax = (nx: number, ny: number, x?: number, y?: number): void => {
    rendererRef.current?.setParallax?.(nx, ny, reducedMotion, x, y);
  };

  const inspectArc = (x: number, y: number): void => {
    const scene = controller.getScene();
    const arc = hitTestClockArc(scene, x, y);
    setHoverArc((prev) => (arc === null ? (prev === null ? null : null) : { planetId: arc.planetId, x, y }));
  };

  const pointerLeave = (): void => {
    setHoverArc(null);
    controller.pointerLeave();
    rendererRef.current?.pointerLeave?.();
  };

  const pointerClick = (x: number, y: number): void => {
    rendererRef.current?.pointerClick?.(x, y, reducedMotion);
  };

  return {
    controller,
    rendererStatus,
    focusedId,
    hover,
    hoverArc,
    orderedIds,
    overflow,
    setParallax,
    inspectArc,
    pointerLeave,
    pointerClick,
  };
}

/** The page knows when it is minimized; only Rust knows about covering windows and the overlay. */
function useVisibility(controller: OrbitController): void {
  const shellVisible = useShellStore(isShellVisible);
  const isOverlay = useShellStore(isOverlayOpen);
  useEffect(() => controller.setOverlay(isOverlay), [controller, isOverlay]);
  useEffect(() => {
    const onVisibility = (): void => controller.setVisible(shellVisible && document.visibilityState === 'visible');
    const onFocus = (): void => controller.setWindowFocused(true);
    const onBlur = (): void => controller.setWindowFocused(false);
    onVisibility();
    document.addEventListener('visibilitychange', onVisibility);
    window.addEventListener('focus', onFocus);
    window.addEventListener('blur', onBlur);
    return () => {
      document.removeEventListener('visibilitychange', onVisibility);
      window.removeEventListener('focus', onFocus);
      window.removeEventListener('blur', onBlur);
    };
  }, [controller, shellVisible]);
}

interface LifecycleInput {
  readonly controller: OrbitController;
  readonly hostRef: RefObject<HTMLDivElement | null>;
  readonly rendererRef: RefObject<RendererLike | null>;
  readonly tickerRef: RefObject<Ticker | null>;
  readonly createRenderer: RendererFactory;
  readonly planets: readonly EnginePlanet[];
  readonly display: ReadonlyMap<string, PlanetDisplay>;
  readonly newlyAddedIds?: ReadonlySet<string> | undefined;
  readonly reducedMotion: boolean;
  readonly theme: 'dark' | 'light';
  readonly setRendererStatus: (status: RendererStatus) => void;
  readonly onFrameRef: RefObject<((scene: Scene) => void) | undefined>;
}

interface Measured {
  readonly width: number;
  readonly height: number;
  readonly devicePixelRatio: number;
}

function measureHost(host: HTMLElement): Measured {
  return {
    width: Math.max(host.clientWidth, FALLBACK_SIZE_PX),
    height: Math.max(host.clientHeight, FALLBACK_SIZE_PX),
    devicePixelRatio: window.devicePixelRatio,
  };
}

interface AttachInput {
  readonly controller: OrbitController;
  readonly host: HTMLElement;
  readonly renderer: RendererLike;
  readonly latest: {
    readonly planets: readonly EnginePlanet[];
    readonly display: ReadonlyMap<string, PlanetDisplay>;
    readonly newlyAddedIds?: ReadonlySet<string> | undefined;
    readonly reducedMotion: boolean;
    readonly theme: 'dark' | 'light';
  };
  readonly onTicker: (ticker: Ticker) => void;
  readonly onFrameRef: RefObject<((scene: Scene) => void) | undefined>;
}

/** Connects a ready renderer: current icons and palette, the ticker, and size tracking. Returns the unsubscribe. */
function attachRenderer({ controller, host, renderer, latest, onTicker, onFrameRef }: AttachInput): () => void {
  // The inputs may have changed while the renderer was starting.
  renderer.setAppImages?.(useSettingsStore.getState().values.appImages);
  renderer.setIcons(iconsOf(latest.display));
  renderer.setPlanetMeta?.(metaOf(latest.planets, latest.display, latest.newlyAddedIds), latest.reducedMotion);
  renderer.setPalette(paletteOf(latest.theme));
  // Opt-in frame statistics (ORBIT_DIAG=1 on the Rust side). With diagnostics off `probe` stays null.
  let probe: FrameDiag | null = null;
  let diagLink: FrameDiagLink | null = null;
  let isDetached = false;
  // The first frame is drawn before the answer about diagnostics arrives, so its time is kept here.
  let firstFrameEpochMs: number | null = null;
  const onPointer = (event: PointerEvent): void => probe?.markPointer(event.timeStamp);
  void startFrameDiag(
    () => controller.tier(),
    async (report) => {
      const result = await ipc.diag.report(report);
      return result.ok && result.value;
    },
  ).then((link) => {
    if (link === null) return;
    if (isDetached) link.stop();
    else {
      diagLink = link;
      probe = link.diag;
      if (firstFrameEpochMs !== null) link.diag.markFirstFrame(firstFrameEpochMs);
      window.addEventListener('pointermove', onPointer, { passive: true });
    }
  });
  const ticker = createTicker(controller, () => {
    const startMs = probe === null ? 0 : performance.now();
    const scene = controller.tick();
    if (scene !== null) {
      const stepEndMs = probe === null ? 0 : performance.now();
      renderer.draw(scene);
      onFrameRef.current?.(scene);
      probe?.record(startMs, stepEndMs - startMs, performance.now() - stepEndMs);
    }
  });
  onTicker(ticker);
  const unwatch = watchSize(host, () => {
    const next = measureHost(host);
    controller.setViewport({ ...next, monitorId: PRIMARY_MONITOR });
    renderer.resize(next.width, next.height, next.devicePixelRatio);
  });
  // Drawn without the ticker: the window is still hidden at startup, and a hidden page gets no frames.
  const initial = controller.getScene();
  renderer.draw(initial);
  firstFrameEpochMs = performance.timeOrigin + performance.now();
  onFrameRef.current?.(initial);
  useUiStore.getState().reportOrbitFrame();
  ticker.wake();
  return () => {
    isDetached = true;
    window.removeEventListener('pointermove', onPointer);
    probe = null;
    diagLink?.stop();
    unwatch();
  };
}

/** Creates the renderer and the ticker for the host element, follows its size and devicePixelRatio. */
function useRendererLifecycle(input: LifecycleInput): void {
  const {
    controller,
    hostRef,
    rendererRef,
    tickerRef,
    createRenderer,
    planets,
    display,
    newlyAddedIds,
    reducedMotion,
    theme,
    setRendererStatus,
    onFrameRef,
  } = input;
  const latest = useRef({ planets, display, newlyAddedIds, reducedMotion, theme });
  useEffect(() => {
    latest.current = { planets, display, newlyAddedIds, reducedMotion, theme };
  });

  useEffect(() => {
    const host = hostRef.current;
    if (host === null) return undefined;
    let cancelled = false;
    let unwatch = (): void => undefined;
    const size = measureHost(host);
    controller.setViewport({ ...size, monitorId: PRIMARY_MONITOR });

    createRenderer({
      host,
      ...size,
      palette: paletteOf(latest.current.theme),
      onStatus: (status) => {
        if (!cancelled) setRendererStatus(status);
      },
      onIconLoaded: () => controller.requestRedraw(),
    }).then(
      (renderer) => {
        if (cancelled) {
          renderer.destroy();
          return;
        }
        rendererRef.current = renderer;
        unwatch = attachRenderer({
          controller,
          host,
          renderer,
          latest: latest.current,
          onTicker: (ticker) => {
            tickerRef.current = ticker;
          },
          onFrameRef,
        });
      },
      () => {
        if (!cancelled) setRendererStatus('degraded');
      },
    );

    return () => {
      cancelled = true;
      unwatch();
      tickerRef.current?.stop();
      tickerRef.current = null;
      rendererRef.current?.destroy();
      rendererRef.current = null;
    };
  }, [controller, hostRef, rendererRef, tickerRef, createRenderer, setRendererStatus, onFrameRef]);
}

/** Calls `onChange` when the element is resized or the devicePixelRatio changes. Returns the unsubscribe. */
function watchSize(host: HTMLElement, onChange: () => void): () => void {
  const observer = new ResizeObserver(onChange);
  observer.observe(host);
  let media: MediaQueryList | null = null;
  const onDprChange = (): void => {
    onChange();
    subscribeDpr();
  };
  function subscribeDpr(): void {
    media?.removeEventListener('change', onDprChange);
    media = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
    media.addEventListener('change', onDprChange, { once: true });
  }
  subscribeDpr();
  return () => {
    observer.disconnect();
    media?.removeEventListener('change', onDprChange);
  };
}
