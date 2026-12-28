// The orbit screen: canvas host, screen-reader mirror, hub readout, hover label, action menu, and overflow badges.
// Split into small functions (<50 lines each) per the project plan §2.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { KeyboardEvent, PointerEvent, ReactElement, RefObject } from 'react';
import type { EnginePlanet, Scene } from '../../engine';
import { ipc } from '../../ipc/client';
import type { OrbitAppsInfo } from '../../ipc/generated';
import type { PlanetDisplay } from '../../ipc/mapping';
import { selectOrbitPlanets } from '../../layout/unified';
import { usePlanetsStore } from '../../state/planets.store';
import { isOnDesktop, isOverlayOpen, useShellStore } from '../../state/shell.store';
import { useToastStore } from '../../state/toast.store';
import { useUiStore } from '../../state/ui.store';
import { Settings } from '../../ui/icons';
import { Button, IconButton, Panel } from '../../ui/primitives';
import type { MenuCloseReason } from '../../ui/primitives';
import { useReducedMotion, useResolvedTheme } from '../../ui/styles';
import { FavoriteLabels } from './FavoriteLabels';
import { createLabelFrameState, positionFavoriteLabels } from './favoriteLabelFrame';
import type { LabelFrameState } from './favoriteLabelFrame';
import { HubOverlay } from './HubOverlay';
import { describePlanetChanges } from './labels';
import type { MirrorPlanet } from './labels';
import { OrbitActionMenu } from './OrbitActionMenu';
import { OrbitEmptyMenu } from './OrbitEmptyMenu';
import type { OrbitIntent } from './OrbitController';
import styles from './OrbitView.module.css';
import { useOrbitDebug } from './orbitDebug';
import { OverflowBadges } from './OverflowBadges';
import { PlanetMirror } from './PlanetMirror';
import { useDemoPlanets } from './useDemoPlanets';
import { useOrbitRuntime } from './useOrbitRuntime';
import type { RendererFactory } from './useOrbitRuntime';

const TOOLTIP_GAP_PX = 8;

async function loadAppImage(id: string): Promise<Uint8Array<ArrayBuffer>> {
  const result = await ipc.icons.get(id);
  if (!result.ok) throw new Error(result.error.message);
  return result.value;
}

/** Pixi loads in its own chunk, only when the orbit screen opens. */
const defaultFactory: RendererFactory = async (options) => {
  const { OrbitRenderer } = await import('../../renderer/OrbitRenderer');
  return OrbitRenderer.create({ ...options, loadAppImage });
};

export interface OrbitViewProps {
  readonly createRenderer?: RendererFactory;
  /** Development only: number of demo planets to use when the store is empty. `null` turns the demo off. */
  readonly demo?: number | null | undefined;
  /** When embedded inside ShellLayout, renders as a section and hides the standalone Settings button. */
  readonly embedded?: boolean;
  /** Optional ref to the orbit mirror listbox so surrounding panels can return focus on Esc. */
  readonly orbitListRef?: RefObject<HTMLUListElement | null>;
  /** Optional overrides when ShellLayout already resolved demo/store planets. */
  readonly planetsOverride?: readonly EnginePlanet[];
  readonly displayOverride?: ReadonlyMap<string, PlanetDisplay>;
  readonly orbitAppsOverride?: OrbitAppsInfo;
  readonly isDemoOverride?: boolean;
}

interface MenuState {
  readonly planetId: string;
  readonly orbitId: string;
  readonly slot: number;
  readonly x: number;
  readonly y: number;
}

interface EmptyMenuState {
  readonly x: number;
  readonly y: number;
}

function blurActiveElement(): void {
  if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
}

function mirrorItems(
  ids: readonly string[],
  planets: readonly EnginePlanet[],
  display: ReadonlyMap<string, PlanetDisplay>,
): MirrorPlanet[] {
  const urgency = new Map(planets.map((planet) => [planet.id, planet.urgency] as const));
  return ids.flatMap((id) => {
    const entry = display.get(id);
    if (entry === undefined) return [];
    return [{ id, title: entry.title, subtitle: entry.subtitle, badge: entry.badge, urgency: urgency.get(id) ?? 'none' }];
  });
}

function usePlanetActivator(display: ReadonlyMap<string, PlanetDisplay>, isDemo: boolean) {
  const pushToast = useToastStore((state) => state.push);
  return useCallback(
    async (planetId: string, actionId: string | null = null): Promise<void> => {
      const title = display.get(planetId)?.title ?? 'planet';
      if (isDemo) {
        pushToast({ title: `Demo planet: ${title}`, description: 'Demo planets do not run actions.' });
        return;
      }
      const result = await ipc.planets.activate(planetId, actionId);
      if (!result.ok) pushToast({ tone: 'danger', title: `Could not open ${title}`, description: result.error.message });
      else if (result.value.message !== null) pushToast({ title: result.value.message });
    },
    [display, isDemo, pushToast],
  );
}

function formatArcTime(epochMs: number): string {
  return new Date(epochMs).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
}

function formatArcTooltip(planet: EnginePlanet | undefined, entry: PlanetDisplay | undefined): string | null {
  if (entry === undefined) return null;
  if (planet !== undefined && typeof planet.startsAt === 'number' && typeof planet.endsAt === 'number') {
    return `${formatArcTime(planet.startsAt)}–${formatArcTime(planet.endsAt)} · ${entry.title}`;
  }
  return entry.title;
}

function usePinHideActions(isDemo: boolean) {
  const pushToast = useToastStore((state) => state.push);
  const reload = usePlanetsStore((state) => state.load);
  const pinToggle = useCallback(
    async (menu: MenuState, isPinned: boolean): Promise<void> => {
      if (isDemo) return;
      const result = isPinned
        ? await ipc.planets.unpin(menu.planetId)
        : await ipc.planets.pin(menu.planetId, menu.orbitId, menu.slot);
      if (!result.ok) pushToast({ tone: 'danger', title: 'Could not update pin', description: result.error.message });
      else void reload();
    },
    [isDemo, pushToast, reload],
  );
  const favoriteToggle = useCallback(
    async (planetId: string, isFavorite: boolean): Promise<void> => {
      if (isDemo) return;
      const result = isFavorite ? await ipc.planets.unfavorite(planetId) : await ipc.planets.favorite(planetId);
      if (!result.ok) pushToast({ tone: 'danger', title: 'Could not update favorites', description: result.error.message });
      else void reload();
    },
    [isDemo, pushToast, reload],
  );
  const hide = useCallback(
    async (menu: MenuState): Promise<void> => {
      if (isDemo) return;
      const result = await ipc.planets.hide(menu.planetId, menu.orbitId);
      if (!result.ok) pushToast({ tone: 'danger', title: 'Could not hide planet', description: result.error.message });
      else void reload();
    },
    [isDemo, pushToast, reload],
  );
  return { pinToggle, favoriteToggle, hide };
}

function useDriftTracker(
  hoverIdRef: RefObject<string | null>,
  tooltipRef: RefObject<HTMLDivElement | null>,
  labelRefs: RefObject<Map<string, HTMLSpanElement>>,
  labelStateRef: RefObject<LabelFrameState>,
): (scene: Scene) => void {
  return useCallback(
    (scene: Scene): void => {
      const hoverId = hoverIdRef.current;
      const tooltip = tooltipRef.current;
      if (hoverId !== null && tooltip !== null) {
        const planet = scene.planets.find((p) => p.id === hoverId);
        if (planet !== undefined) {
          tooltip.style.left = `${planet.x}px`;
          tooltip.style.top = `${planet.y + planet.size / 2 + TOOLTIP_GAP_PX}px`;
        }
      }
      positionFavoriteLabels(labelStateRef, labelRefs, scene, hoverId);
      // The action menu is not moved here: it is placed once when it opens and stays there while the orbit drifts,
      // so that its items do not slide away from the pointer (M10c-1b).
    },
    [hoverIdRef, tooltipRef, labelRefs, labelStateRef],
  );
}

export function OrbitView({
  createRenderer = defaultFactory,
  demo,
  embedded = false,
  orbitListRef,
  planetsOverride,
  displayOverride,
  orbitAppsOverride,
  isDemoOverride,
}: OrbitViewProps): ReactElement {
  const navigate = useUiStore((state) => state.navigate);
  const openPalette = useUiStore((state) => state.openPalette);
  const store = usePlanetsStore();
  const settled = store.status === 'ready' || store.status === 'error';
  const demoSet = useDemoPlanets(planetsOverride === undefined && settled && store.planets.length === 0, demo);
  const allPlanets = planetsOverride ?? demoSet?.planets ?? store.planets;
  const display = displayOverride ?? demoSet?.display ?? store.display;
  const orbitApps = orbitAppsOverride ?? demoSet?.orbitApps ?? store.orbitApps;
  const isDemo = isDemoOverride ?? demoSet !== null;

  const orbitPlanets = useMemo(
    () => selectOrbitPlanets(allPlanets, display, orbitApps),
    [allPlanets, display, orbitApps],
  );
  const favoriteSet = useMemo(() => new Set(orbitApps.favorites), [orbitApps.favorites]);
  const newlyAddedSet = useMemo(() => new Set(orbitApps.newlyAdded), [orbitApps.newlyAdded]);

  usePlanetsStart(planetsOverride === undefined);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [emptyMenu, setEmptyMenu] = useState<EmptyMenuState | null>(null);
  const internalListRef = useRef<HTMLUListElement>(null);
  const listRef = orbitListRef ?? internalListRef;
  const hostRef = useRef<HTMLDivElement>(null);
  const tooltipRef = useRef<HTMLDivElement>(null);
  const menuAnchorRef = useRef<HTMLDivElement>(null);
  const labelRefs = useRef(new Map<string, HTMLSpanElement>());
  const labelStateRef = useRef(createLabelFrameState());
  const menuOpenRef = useRef(false);
  const hoverIdRef = useRef<string | null>(null);
  const runtimeRef = useRef<ReturnType<typeof useOrbitRuntime> | null>(null);

  const activate = usePlanetActivator(display, isDemo);
  const { pinToggle, favoriteToggle, hide } = usePinHideActions(isDemo);
  const onFrame = useDriftTracker(hoverIdRef, tooltipRef, labelRefs, labelStateRef);
  const onFirstHoverNew = useCallback(
    (planetId: string): void => {
      store.markSeenLocally(planetId);
      if (!isDemo) void ipc.planets.markSeen(planetId);
    },
    [isDemo, store],
  );

  const onIntent = useCallback(
    (intent: OrbitIntent): void => {
      if (intent.type === 'activate') void activate(intent.planetId);
      else if (intent.type === 'openPalette') openPalette(intent.orbitId ?? null);
      else if (intent.type === 'back') {
        blurActiveElement();
        void ipc.shell.dismissOverlay();
      } else if (intent.type === 'openOverlay') {
        void ipc.shell.openOverlay();
      } else if (intent.type === 'openEmptyMenu') {
        menuOpenRef.current = true;
        setMenu(null);
        setEmptyMenu({ x: intent.x, y: intent.y });
      } else {
        const planet = runtimeRef.current?.controller.getScene().planets.find((p) => p.id === intent.planetId);
        if (planet === undefined) return;
        menuOpenRef.current = true;
        setEmptyMenu(null);
        setMenu({ planetId: planet.id, orbitId: planet.orbitId, slot: planet.slot, x: planet.x, y: planet.y });
      }
    },
    [activate, openPalette],
  );

  const runtime = useOrbitRuntime({
    hostRef,
    planets: orbitPlanets,
    display,
    newlyAddedIds: newlyAddedSet,
    reducedMotion: useReducedMotion(),
    theme: useResolvedTheme(),
    onIntent,
    onFirstHoverNew,
    onFrame,
    createRenderer,
  });
  useEffect(() => {
    runtimeRef.current = runtime;
    hoverIdRef.current = runtime.hover?.id ?? null;
  });
  useOrbitDebug(runtimeRef);

  const items = useMemo(() => mirrorItems(runtime.orderedIds, orbitPlanets, display), [runtime.orderedIds, orbitPlanets, display]);
  useOverlayFocus(listRef, items.length > 0);
  const announcement = useAnnouncement(items, settled || isDemo);
  const degraded = runtime.rendererStatus === 'degraded';
  useEffect(() => {
    if (degraded) useUiStore.getState().reportOrbitFrame();
  }, [degraded]);

  const closeMenu = (open: boolean, reason?: MenuCloseReason): void => {
    if (open) return;
    menuOpenRef.current = false;
    setMenu(null);
    setEmptyMenu(null);
    if (reason !== 'outside') listRef.current?.focus();
  };

  return (
    <OrbitCanvasShell
      embedded={embedded}
      hostRef={hostRef}
      listRef={listRef}
      tooltipRef={tooltipRef}
      labelRefs={labelRefs}
      menuAnchorRef={menuAnchorRef}
      menuOpenRef={menuOpenRef}
      runtime={runtime}
      items={items}
      allPlanets={allPlanets}
      orbitPlanets={orbitPlanets}
      display={display}
      favoriteSet={favoriteSet}
      newlyAddedSet={newlyAddedSet}
      menu={menu}
      emptyMenu={emptyMenu}
      isDemo={isDemo}
      degraded={degraded}
      showEmpty={(settled || isDemo) && items.length === 0 && !degraded}
      announcement={announcement}
      onActivate={(id, actionId) => void activate(id, actionId)}
      onCloseMenu={closeMenu}
      onPinToggle={(m, pinned) => void pinToggle(m, pinned)}
      onFavoriteToggle={(id, fav) => void favoriteToggle(id, fav)}
      onHide={(m) => void hide(m)}
      onOpenSettings={() => navigate('settings')}
      onOpenOrbitPalette={(orbitId) => openPalette(orbitId)}
    />
  );
}

interface OrbitCanvasShellProps {
  readonly embedded: boolean;
  readonly hostRef: RefObject<HTMLDivElement | null>;
  readonly listRef: RefObject<HTMLUListElement | null>;
  readonly tooltipRef: RefObject<HTMLDivElement | null>;
  readonly labelRefs: RefObject<Map<string, HTMLSpanElement>>;
  readonly menuAnchorRef: RefObject<HTMLDivElement | null>;
  readonly menuOpenRef: RefObject<boolean>;
  readonly runtime: ReturnType<typeof useOrbitRuntime>;
  readonly items: readonly MirrorPlanet[];
  readonly allPlanets: readonly EnginePlanet[];
  readonly orbitPlanets: readonly EnginePlanet[];
  readonly display: ReadonlyMap<string, PlanetDisplay>;
  readonly favoriteSet: ReadonlySet<string>;
  readonly newlyAddedSet: ReadonlySet<string>;
  readonly menu: MenuState | null;
  readonly emptyMenu: EmptyMenuState | null;
  readonly isDemo: boolean;
  readonly degraded: boolean;
  readonly showEmpty: boolean;
  readonly announcement: string;
  readonly onActivate: (planetId: string, actionId?: string | null) => void;
  readonly onCloseMenu: (open: boolean, reason?: MenuCloseReason) => void;
  readonly onPinToggle: (menu: MenuState, isPinned: boolean) => void;
  readonly onFavoriteToggle: (planetId: string, isFavorite: boolean) => void;
  readonly onHide: (menu: MenuState) => void;
  readonly onOpenSettings: () => void;
  readonly onOpenOrbitPalette: (orbitId: string | null) => void;
}

function OrbitCanvasShell({
  embedded,
  hostRef,
  listRef,
  tooltipRef,
  labelRefs,
  menuAnchorRef,
  menuOpenRef,
  runtime,
  items,
  allPlanets,
  orbitPlanets,
  display,
  favoriteSet,
  newlyAddedSet,
  menu,
  emptyMenu,
  isDemo,
  degraded,
  showEmpty,
  announcement,
  onActivate,
  onCloseMenu,
  onPinToggle,
  onFavoriteToggle,
  onHide,
  onOpenSettings,
  onOpenOrbitPalette,
}: OrbitCanvasShellProps): ReactElement {
  const { controller } = runtime;
  const onPointer = (event: PointerEvent<HTMLDivElement>, action: 'move' | 'click'): void => {
    const { offsetX, offsetY } = event.nativeEvent;
    if (action === 'move') {
      const w = event.currentTarget.clientWidth || 1;
      const h = event.currentTarget.clientHeight || 1;
      runtime.setParallax((offsetX / w) * 2 - 1, (offsetY / h) * 2 - 1, offsetX, offsetY);
      controller.pointerMove(offsetX, offsetY);
      if (runtime.hover === null) runtime.inspectArc(offsetX, offsetY);
    } else {
      runtime.pointerClick(offsetX, offsetY);
      controller.click(offsetX, offsetY);
    }
  };
  const onKeyDown = (event: KeyboardEvent<HTMLElement>): void => {
    if (controller.handleKey(event)) event.preventDefault();
  };
  const favoriteLabels = orbitPlanets.flatMap((planet) => {
    const title = planet.orbitId === 'favorites' ? display.get(planet.id)?.title : undefined;
    return title === undefined ? [] : [{ id: planet.id, title }];
  });
  const menuPlanet = menu === null ? undefined : display.get(menu.planetId);
  const menuEnginePlanet = menu === null ? undefined : orbitPlanets.find((p) => p.id === menu.planetId);
  const hoverEntry = runtime.hover === null ? undefined : display.get(runtime.hover.id);
  const arcText =
    runtime.hover === null && runtime.hoverArc !== null
      ? formatArcTooltip(
          allPlanets.find((p) => p.id === runtime.hoverArc?.planetId),
          display.get(runtime.hoverArc.planetId),
        )
      : null;
  const Container = embedded ? 'section' : 'main';

  return (
    <Container className={styles['root']} aria-label="Orbit">
      <div
        ref={hostRef}
        className={styles['host']}
        data-orbit-host=""
        data-hovering={runtime.hover !== null || runtime.hoverArc !== null}
        aria-hidden="true"
        onPointerMove={(event) => onPointer(event, 'move')}
        onPointerLeave={() => runtime.pointerLeave()}
        onClick={(event) => onPointer(event as unknown as PointerEvent<HTMLDivElement>, 'click')}
        onContextMenu={(event) => {
          // Orbit's own menu replaces the webview's: nothing is copied, nothing is saved.
          event.preventDefault();
          controller.contextMenu(event.nativeEvent.offsetX, event.nativeEvent.offsetY);
        }}
      />
      <PlanetMirror
        items={items}
        activeId={runtime.focusedId}
        announcement={announcement}
        listRef={listRef}
        onKeyDown={onKeyDown}
        onFocus={() => controller.enterFocus()}
        onBlur={() => {
          if (!menuOpenRef.current) controller.leaveFocus();
        }}
        onActivate={(id) => onActivate(id)}
      />
      <FavoriteLabels labels={favoriteLabels} labelRefs={labelRefs} />
      <HubOverlay planets={allPlanets} display={display} onOpenSettings={onOpenSettings} />
      <OverflowBadges badges={runtime.overflow} onOpenOrbit={onOpenOrbitPalette} />
      {runtime.hover !== null && hoverEntry !== undefined ? (
        <div
          ref={tooltipRef}
          className={styles['tooltip']}
          aria-hidden="true"
          style={{ left: runtime.hover.x, top: runtime.hover.y + runtime.hover.size / 2 + TOOLTIP_GAP_PX }}
        >
          {hoverEntry.title}
          {newlyAddedSet.has(runtime.hover.id) ? ' · new' : ''}
        </div>
      ) : arcText !== null && runtime.hoverArc !== null ? (
        <div
          className={styles['tooltip']}
          aria-hidden="true"
          style={{ left: runtime.hoverArc.x, top: runtime.hoverArc.y + TOOLTIP_GAP_PX }}
        >
          {arcText}
        </div>
      ) : null}
      {menu !== null && menuPlanet !== undefined ? (
        <OrbitActionMenu
          x={menu.x}
          y={menu.y}
          anchorRef={menuAnchorRef}
          planet={menuPlanet}
          isPinned={menuEnginePlanet?.pinnedSlot !== null && menuEnginePlanet?.pinnedSlot !== undefined}
          isFavorite={favoriteSet.has(menu.planetId)}
          isDemo={isDemo}
          onOpenChange={onCloseMenu}
          onRun={(actionId) => onActivate(menu.planetId, actionId)}
          onPinToggle={() => onPinToggle(menu, menuEnginePlanet?.pinnedSlot !== null)}
          onFavoriteToggle={() => onFavoriteToggle(menu.planetId, favoriteSet.has(menu.planetId))}
          onEdit={onOpenSettings}
          onHide={() => onHide(menu)}
        />
      ) : null}
      {emptyMenu !== null ? (
        <OrbitEmptyMenu
          x={emptyMenu.x}
          y={emptyMenu.y}
          anchorRef={menuAnchorRef}
          onOpenChange={onCloseMenu}
          onAddApp={() => onOpenOrbitPalette(null)}
          onSettings={onOpenSettings}
        />
      ) : null}
      {showEmpty ? (
        <div className={styles['empty']}>
          <p className={styles['emptyTitle']}>No orbit apps yet</p>
          <p className={styles['emptyHint']}>Pick favorites in Settings, or launch apps from search (/) to add them automatically.</p>
        </div>
      ) : null}
      {degraded ? <DegradedPanel items={items} onActivate={(id) => onActivate(id)} /> : null}
      {!embedded ? (
        <div className={styles['toolbar']}>
          <IconButton icon={Settings} label="Settings" onClick={onOpenSettings} />
        </div>
      ) : null}
    </Container>
  );
}

interface DegradedPanelProps {
  readonly items: readonly MirrorPlanet[];
  readonly onActivate: (planetId: string) => void;
}

/** Shown when WebGL cannot start or recover: the orbit cannot be drawn, but planets stay usable as a list. */
function DegradedPanel({ items, onActivate }: DegradedPanelProps): ReactElement {
  return (
    <Panel as="section" material="glass" elevation={2} className={styles['degraded']} role="alert">
      <p className={styles['emptyTitle']}>Graphics are unavailable</p>
      <p className={styles['emptyHint']}>The orbit cannot be drawn on this machine right now. Your planets are listed here instead.</p>
      <ul className={styles['degradedList']}>
        {items.map((item) => (
          <li key={item.id}>
            <Button size="sm" onClick={() => onActivate(item.id)}>
              {item.title}
            </Button>
          </li>
        ))}
      </ul>
    </Panel>
  );
}

/** Live-region text for list changes. The first list is not announced. */
function useAnnouncement(items: readonly MirrorPlanet[], settled: boolean): string {
  const previous = useRef<readonly MirrorPlanet[] | null>(null);
  const [text, setText] = useState('');
  useEffect(() => {
    if (!settled || (previous.current === null && items.length === 0)) return;
    const change = describePlanetChanges(previous.current, items);
    previous.current = items;
    if (change !== '') setText(change);
  }, [items, settled]);
  return text;
}

/**
 * On the desktop the overlay opens ready for the arrow keys, and the resting window has no focus at all.
 * A floating window keeps the normal focus behavior of a page.
 */
function useOverlayFocus(listRef: RefObject<HTMLUListElement | null>, hasPlanets: boolean): void {
  const onDesktop = useShellStore(isOnDesktop);
  const isOverlay = useShellStore(isOverlayOpen);
  const returning = useUiStore((state) => state.focusOrbitOnReturn);
  useEffect(() => {
    if (!onDesktop) return;
    if (!isOverlay) blurActiveElement();
    else if (hasPlanets && document.activeElement === document.body) listRef.current?.focus();
  }, [listRef, hasPlanets, onDesktop, isOverlay]);
  // Coming back from the palette or Settings, the keyboard picks up where the orbit left it (WCAG 2.4.3).
  useEffect(() => {
    if (!returning || !hasPlanets) return;
    if (onDesktop && !isOverlay) return;
    listRef.current?.focus();
    useUiStore.getState().clearOrbitReturn();
  }, [returning, hasPlanets, listRef, onDesktop, isOverlay]);
}

/** Starts the planets store (events first, then the list) for the life of the screen. */
function usePlanetsStart(enabled: boolean): void {
  const start = usePlanetsStore((state) => state.start);
  useEffect(() => {
    if (!enabled) return undefined;
    let stop = (): void => undefined;
    let active = true;
    void start().then((unlisten) => {
      if (active) stop = unlisten;
      else unlisten();
    });
    return () => {
      active = false;
      stop();
    };
  }, [enabled, start]);
}
