// UI-3 real top island surface (ADR-0024, ADR-0025): code-split away from PixiJS,
// lazy-loaded per tab, zero polling (event-driven from Rust), tokens only.
import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { KeyboardEvent, MutableRefObject, ReactElement, WheelEvent } from 'react';
import { ipc } from '../../ipc/client';
import { useMinuteNow } from '../../shared/useMinuteNow';
import type { GoogleDataSnapshot, GoogleStatusSnapshot, IslandTabId, Motion, Theme } from '../../ipc/generated';
import { Calendar, CheckSquare, FileText, LayoutGrid, Music, Search, SlidersHorizontal, Terminal, X } from '../../ui/icons';
import { useAppearance } from '../../ui/styles';
import {
  CONTENT_GRACE_MS,
  HOVER_DWELL_IN_MS,
  HOVER_DWELL_OUT_MS,
  accumulateWheelStep,
  createIslandMachineState,
  deriveVisualState,
  keepIslandContent,
  moveTabIndex,
  stepIsland,
} from './islandMachine';
import type { IslandMachineState, IslandPlanetItem } from './islandMachine';
import styles from './Island.module.css';

const WorkbenchTab = lazy(() => import('./tabs/WorkbenchTab'));
const CalendarTab = lazy(() => import('../calendar/CalendarTab'));
const SearchTab = lazy(() => import('./tabs/SearchTab'));
const NotesTab = lazy(() => import('./tabs/NotesTab'));
const TasksTab = lazy(() => import('../tasks/TasksTab'));
const ControlsTab = lazy(() => import('./tabs/ControlsTab'));
import { ActiveAppChip, useActiveApp } from './ActiveAppChip';
import { TASKS_COPY } from '../tasks/copy';
import { useDueReminders } from '../tasks/useDueReminders';
const MusicTab = lazy(() => import('./tabs/MusicTab'));
const WidgetsTab = lazy(() => import('./tabs/WidgetsTab'));

const DEFAULT_TABS: readonly IslandTabId[] = [
  'workbench',
  'agenda',
  'search',
  'notes',
  'todo',
  'controls',
  'music',
  'widgets',
];

const TAB_META: Record<IslandTabId, { readonly label: string; readonly icon: ReactElement }> = {
  workbench: { label: 'Workbench', icon: <Terminal size={16} aria-hidden="true" /> },
  agenda: { label: 'Calendar', icon: <Calendar size={16} aria-hidden="true" /> },
  search: { label: 'Search', icon: <Search size={16} aria-hidden="true" /> },
  notes: { label: 'Notes', icon: <FileText size={16} aria-hidden="true" /> },
  todo: { label: 'Tasks', icon: <CheckSquare size={16} aria-hidden="true" /> },
  controls: { label: 'Controls', icon: <SlidersHorizontal size={16} aria-hidden="true" /> },
  music: { label: 'Music', icon: <Music size={16} aria-hidden="true" /> },
  widgets: { label: 'Widgets', icon: <LayoutGrid size={16} aria-hidden="true" /> },
};

function formatClockAndDate(d: Date): { readonly time: string; readonly date: string } {
  return {
    time: d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }),
    date: d.toLocaleDateString([], { weekday: 'short', month: 'short', day: 'numeric' }),
  };
}

function useClockAndDate(): { readonly time: string; readonly date: string } {
  const nowMs = useMinuteNow();
  const { time, date } = formatClockAndDate(new Date(nowMs));
  // The same strings give the same object, so the pill does not draw again for nothing.
  return useMemo(() => ({ time, date }), [time, date]);
}

interface IslandPrefs {
  readonly tabs: readonly IslandTabId[];
  readonly worldClocks: readonly string[];
  readonly weekNumbers: boolean;
}

function useIslandSettings(): IslandPrefs {
  const [theme, setTheme] = useState<Theme>('system');
  const [motion, setMotion] = useState<Motion>('system');
  const [tabs, setTabs] = useState<readonly IslandTabId[]>(DEFAULT_TABS);
  const [worldClocks, setWorldClocks] = useState<readonly string[]>([]);
  const [weekNumbers, setWeekNumbers] = useState(false);

  useAppearance(theme, motion);

  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    const apply = (values: {
      theme: Theme;
      motion: Motion;
      islandTabs: IslandTabId[];
      islandWorldClocks: string[];
      islandWeekNumbers: boolean;
    }): void => {
      if (!active) return;
      setTheme(values.theme);
      setMotion(values.motion);
      setWeekNumbers(values.islandWeekNumbers);
      setTabs(values.islandTabs.length > 0 ? values.islandTabs : DEFAULT_TABS);
      setWorldClocks((previous) =>
        previous.join('|') === values.islandWorldClocks.join('|') ? previous : values.islandWorldClocks,
      );
    };
    void ipc.settings.get().then((res) => {
      if (res.ok) apply(res.value.values);
    });
    void ipc.events
      .onSettingsChanged((res) => {
        if (res.ok) apply(res.value.values);
      })
      .then((fn) => {
        if (active) stop = fn;
        else fn();
      })
      .catch(() => undefined);
    return () => {
      active = false;
      stop?.();
    };
  }, []);

  return { tabs, worldClocks, weekNumbers };
}

function mapPlanetsResult(
  value: {
    readonly planets: readonly { readonly id: string; readonly orbitId: string; readonly weight: number; readonly startsAt?: number | null; readonly endsAt?: number | null }[];
    readonly display: ReadonlyMap<string, { readonly providerId?: string; readonly title: string; readonly subtitle?: string | null; readonly badge?: string | number | null }>;
  },
): IslandPlanetItem[] {
  return value.planets.map((p) => {
    const meta = value.display.get(p.id);
    return {
      id: p.id,
      providerId: meta?.providerId ?? p.id.split(':')[0] ?? 'unknown',
      orbit: p.orbitId,
      title: meta?.title ?? p.id,
      subtitle: meta?.subtitle ?? null,
      badge: meta?.badge ?? null,
      weight: p.weight,
      startsAt: p.startsAt ?? null,
      endsAt: p.endsAt ?? null,
    };
  });
}

function useIslandPlanets(enabled: boolean): {
  readonly planets: readonly IslandPlanetItem[];
  readonly loading: boolean;
  readonly error: string | null;
  readonly retry: () => void;
} {
  const [planets, setPlanets] = useState<readonly IslandPlanetItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const refreshRef = useRef<(() => void) | null>(null);

  const retry = useCallback((): void => {
    setLoading(true);
    setError(null);
    refreshRef.current?.();
  }, []);

  useEffect(() => {
    if (!enabled) return;
    let active = true;
    let stop: (() => void) | undefined;
    const refresh = (): void => {
      void ipc.planets.list().then((res) => {
        if (!active) return;
        setLoading(false);
        if (!res.ok) setError(res.error.message);
        else {
          setError(null);
          setPlanets(mapPlanetsResult(res.value));
        }
      });
    };
    refreshRef.current = refresh;
    refresh();
    void ipc.events
      .onPlanetsChanged(() => {
        if (active) refresh();
      })
      .then((fn) => {
        if (active) stop = fn;
        else fn();
      })
      .catch(() => undefined);
    return () => {
      active = false;
      refreshRef.current = null;
      stop?.();
      setPlanets([]);
      setLoading(true);
      setError(null);
    };
  }, [enabled]);

  return { planets, loading, error, retry };
}

function useIslandGoogle(enabled: boolean): {
  readonly status: GoogleStatusSnapshot | null;
  readonly data: GoogleDataSnapshot | null;
  readonly refresh: () => void;
} {
  const [status, setStatus] = useState<GoogleStatusSnapshot | null>(null);
  const [data, setData] = useState<GoogleDataSnapshot | null>(null);

  const refresh = useCallback((): void => {
    void ipc.google.refreshNow().then((res) => {
      if (res.ok) setStatus(res.value);
    });
    void ipc.google.data().then((res) => {
      if (res.ok) setData(res.value);
    });
  }, []);

  useEffect(() => {
    if (!enabled) return;
    let active = true;
    let stopStatus: (() => void) | undefined;
    let stopData: (() => void) | undefined;

    void ipc.google.status().then((res) => {
      if (active && res.ok) setStatus(res.value);
    });
    void ipc.google.data().then((res) => {
      if (active && res.ok) setData(res.value);
    });
    void ipc.events
      .onGoogleStatusChanged((res) => {
        if (active && res.ok) setStatus(res.value);
      })
      .then((fn) => {
        if (active) stopStatus = fn;
        else fn();
      })
      .catch(() => undefined);
    void ipc.events
      .onGoogleDataChanged((res) => {
        if (active && res.ok) setData(res.value);
      })
      .then((fn) => {
        if (active) stopData = fn;
        else fn();
      })
      .catch(() => undefined);

    return () => {
      active = false;
      stopStatus?.();
      stopData?.();
      setStatus(null);
      setData(null);
    };
  }, [enabled]);

  return { status, data, refresh };
}

interface TabBarProps {
  readonly tabs: readonly IslandTabId[];
  readonly activeTab: IslandTabId;
  readonly isExpanded: boolean;
  readonly tabRefs: MutableRefObject<Record<string, HTMLButtonElement | null>>;
  readonly onSelect: (id: IslandTabId) => void;
  readonly onKeyDown: (event: KeyboardEvent<HTMLDivElement>) => void;
  readonly onWheel: (event: WheelEvent<HTMLDivElement>) => void;
  readonly onCollapse: () => void;
}

function IslandTabBar({
  tabs,
  activeTab,
  isExpanded,
  tabRefs,
  onSelect,
  onKeyDown,
  onWheel,
  onCollapse,
}: TabBarProps): ReactElement {
  return (
    <header className={styles['tabHeader']} onWheel={onWheel}>
      <div className={styles['tabList']} role="tablist" aria-label="Island tabs" onKeyDown={onKeyDown}>
        {tabs.map((id) => {
          const selected = id === activeTab;
          return (
            <button
              key={id}
              ref={(el) => {
                tabRefs.current[id] = el;
              }}
              type="button"
              role="tab"
              id={`island-tab-${id}`}
              aria-selected={selected}
              aria-controls={`island-panel-${id}`}
              tabIndex={isExpanded && selected ? 0 : -1}
              className={styles['tabBtn']}
              aria-label={TAB_META[id].label}
              title={TAB_META[id].label}
              onClick={() => onSelect(id)}
            >
              {TAB_META[id].icon}
              {selected ? <span className={styles['tabLabel']}>{TAB_META[id].label}</span> : null}
              {selected ? <span className={styles['tabDot']} aria-hidden="true" /> : null}
            </button>
          );
        })}
      </div>
      <div className={styles['headerRight']}>
        <button
          type="button"
          className={styles['closeBtn']}
          aria-label="Collapse island"
          tabIndex={isExpanded ? 0 : -1}
          onClick={onCollapse}
        >
          <X size={16} aria-hidden="true" />
        </button>
      </div>
    </header>
  );
}

interface TabPanelProps {
  readonly activeTab: IslandTabId;
  readonly mounted: boolean;
  readonly planets: readonly IslandPlanetItem[];
  readonly loading: boolean;
  readonly error: string | null;
  readonly googleStatus: GoogleStatusSnapshot | null;
  readonly googleData: GoogleDataSnapshot | null;
  readonly onRetry: () => void;
  readonly onRefreshGoogle: () => void;
  readonly onOpenAccounts: () => void;
  readonly onFocusInput: () => void;
  readonly onActivate: (planetId: string, actionId?: string | null) => void;
  readonly onCollapse: () => void;
  readonly expanded: boolean;
  readonly onEscapeGuard: (guard: (() => boolean) | null) => void;
  readonly worldClocks: readonly string[];
  readonly weekNumbers: boolean;
}

function IslandTabPanel({
  activeTab,
  mounted,
  planets,
  loading,
  error,
  googleStatus,
  googleData,
  onRetry,
  onRefreshGoogle,
  onOpenAccounts,
  onFocusInput,
  onActivate,
  onCollapse,
  expanded,
  onEscapeGuard,
  worldClocks,
  weekNumbers,
}: TabPanelProps): ReactElement {
  return (
    <div
      id={`island-panel-${activeTab}`}
      role="tabpanel"
      aria-labelledby={`island-tab-${activeTab}`}
      data-scrollable={activeTab !== 'notes'}
      className={styles['tabPanel']}
    >
      {mounted ? (
        <Suspense fallback={<div className={styles['loadingBox']} role="status">Loading…</div>}>
          {activeTab === 'workbench' ? <WorkbenchTab planets={planets} loading={loading} error={error} onRetry={onRetry} onActivate={onActivate} /> : null}
          {activeTab === 'agenda' ? (
            <CalendarTab
              planets={planets}
              loading={loading}
              error={error}
              googleStatus={googleStatus}
              googleData={googleData}
              weekNumbers={weekNumbers}
              onRetry={onRetry}
              onRefreshGoogle={onRefreshGoogle}
              onOpenAccounts={onOpenAccounts}
              onActivate={onActivate}
            />
          ) : null}
          {activeTab === 'search' ? (
            <SearchTab
              planets={planets}
              loading={loading}
              error={error}
              onRetry={onRetry}
              onFocusInput={onFocusInput}
              onActivate={onActivate}
              onCollapse={onCollapse}
            />
          ) : null}
          {activeTab === 'notes' ? <NotesTab onFocusInput={onFocusInput} /> : null}
          {activeTab === 'todo' ? (
            <TasksTab
              googleStatus={googleStatus}
              expanded={expanded}
              onFocusInput={onFocusInput}
              onOpenAccounts={onOpenAccounts}
              onEscapeGuard={onEscapeGuard}
            />
          ) : null}
        {activeTab === 'controls' ? <ControlsTab visible={expanded} onEscapeGuard={onEscapeGuard} /> : null}
        {activeTab === 'music' ? <MusicTab /> : null}
        {activeTab === 'widgets' ? <WidgetsTab visible={expanded} worldClocks={worldClocks} /> : null}
        </Suspense>
      ) : null}
    </div>
  );
}

function useIslandStateSync(
  setMachine: React.Dispatch<React.SetStateAction<IslandMachineState>>,
  onExpanded: () => void,
): void {
  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    void ipc.events
      .onIslandState((res) => {
        if (!active || !res.ok) return;
        const p = res.value;
        if (p.expanded) onExpanded();
        setMachine((prev) => ({
          ...prev,
          presence: p.presence,
          expanded: p.expanded,
          hovering: p.state === 'collapsed' || p.expanded,
          inputFocused: p.inputFocused,
        }));
      })
      .then((fn) => {
        if (active) stop = fn;
        else fn();
      })
      .catch(() => undefined);
    return () => {
      active = false;
      stop?.();
    };
  }, [onExpanded, setMachine]);
}

export function IslandApp(): ReactElement {
  const { tabs, worldClocks, weekNumbers } = useIslandSettings();
  const activeApp = useActiveApp();
  const clock = useClockAndDate();
  const dueCount = useDueReminders();
  const [machine, setMachine] = useState<IslandMachineState>(() => createIslandMachineState());
  const [activeTab, setActiveTab] = useState<IslandTabId>('workbench');
  const [contentAlive, setContentAlive] = useState(false);
  const wheelAccRef = useRef(0);
  const dwellTimerRef = useRef<number | null>(null);
  const tabRefs = useRef<Record<string, HTMLButtonElement | null>>({});
  // A tab with an open confirmation takes the first Esc; the island collapses on the next one.
  const escapeGuard = useRef<(() => boolean) | null>(null);
  const setEscapeGuard = useCallback((guard: (() => boolean) | null): void => {
    escapeGuard.current = guard;
  }, []);

  const markExpanded = useCallback((): void => setContentAlive(true), []);
  useIslandStateSync(setMachine, markExpanded);
  const resolvedTab = tabs.includes(activeTab) ? activeTab : (tabs[0] ?? 'workbench');
  const visualState = deriveVisualState(machine);
  const isExpanded = visualState === 'expanded';
  const { planets, loading, error, retry } = useIslandPlanets(contentAlive);
  const needsGoogle = contentAlive && (resolvedTab === 'agenda' || resolvedTab === 'todo');
  const { status: googleStatus, data: googleData, refresh: refreshGoogle } = useIslandGoogle(needsGoogle);

  // UI-4 Step 0: drop tab content and planet data a short grace after collapsing so the island
  // renderer and GPU raster tiles shrink back while idle.
  useEffect(() => {
    if (isExpanded || !contentAlive) return;
    const collapsedAt = performance.now();
    const id = window.setTimeout(() => {
      if (!keepIslandContent(false, collapsedAt, performance.now())) setContentAlive(false);
    }, CONTENT_GRACE_MS);
    return () => window.clearTimeout(id);
  }, [isExpanded, contentAlive]);

  const collapse = useCallback((): void => {
    setMachine((prev) => stepIsland(prev, { type: 'escape', pointerInside: prev.hovering }));
    void ipc.island.collapse();
  }, []);
  const expandClick = useCallback((): void => {
    setContentAlive(true);
    setMachine((prev) => stepIsland(prev, { type: 'click-pill' }));
    void ipc.island.expand();
  }, []);
  const focusInput = useCallback((): void => {
    setContentAlive(true);
    setMachine((prev) => stepIsland(prev, { type: 'focus-input' }));
    void ipc.island.focusInput();
  }, []);
  // Real keyboard focus inside the panel counts like a focused input: the island stays open while the pointer
  // is away (WCAG 2.4.3). No focus event fires in a window that is not active, so a mouse click never gets here.
  const keepOpenWhileFocused = (): void => {
    if (isExpanded && !machine.inputFocused && document.hasFocus()) focusInput();
  };
  const activatePlanet = useCallback((planetId: string, actionId: string | null = null): void => {
    void ipc.planets.activate(planetId, actionId);
  }, []);
  const openAccounts = useCallback((): void => {
    void ipc.shell.openSettingsAccounts();
  }, []);

  useEffect(() => {
    const onKeyDown = (event: globalThis.KeyboardEvent): void => {
      if (event.key === 'Escape' && isExpanded) {
        event.preventDefault();
        if (escapeGuard.current?.() === true) return;
        collapse();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [collapse, isExpanded]);

  const scheduleHover = (entering: boolean): void => {
    if (dwellTimerRef.current !== null) window.clearTimeout(dwellTimerRef.current);
    setMachine((prev) => stepIsland(prev, { type: entering ? 'pointer-enter' : 'pointer-leave', nowMs: performance.now() }));
    dwellTimerRef.current = window.setTimeout(() => {
      setMachine((prev) => {
        const next = stepIsland(prev, { type: 'tick', nowMs: performance.now() });
        if (next.expanded) setContentAlive(true);
        return next;
      });
    }, entering ? HOVER_DWELL_IN_MS : HOVER_DWELL_OUT_MS);
  };

  const stepTab = (delta: number, wrap: boolean): void => {
    const idx = tabs.indexOf(resolvedTab);
    const nextTab = tabs[moveTabIndex(idx < 0 ? 0 : idx, delta, tabs.length, wrap)];
    if (!nextTab) return;
    setActiveTab(nextTab);
    tabRefs.current[nextTab]?.focus();
  };

  const onTabKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    if (event.key === 'ArrowRight') { event.preventDefault(); stepTab(1, true); }
    else if (event.key === 'ArrowLeft') { event.preventDefault(); stepTab(-1, true); }
    else if (event.key === 'Home' && tabs[0]) { event.preventDefault(); setActiveTab(tabs[0]); tabRefs.current[tabs[0]]?.focus(); }
    else if (event.key === 'End' && tabs[tabs.length - 1]) {
      event.preventDefault();
      const last = tabs[tabs.length - 1]!;
      setActiveTab(last);
      tabRefs.current[last]?.focus();
    }
  };

  const handleWheel = (delta: number): void => {
    const { step, remainder } = accumulateWheelStep(wheelAccRef.current, delta);
    wheelAccRef.current = remainder;
    if (step !== 0) stepTab(step, false);
  };

  return (
    <div className={styles['surface']} data-testid="island-surface" data-island-state={visualState}>
      <button
        type="button"
        className={styles['pillBtn']}
        data-state={visualState}
        data-testid="island-pill"
        data-alert={dueCount > 0}
        aria-label={`${activeApp === null || visualState !== 'collapsed' ? `Orbit island, ${clock.time}` : `Orbit island, ${clock.time} ${activeApp.name}, in front`}${dueCount > 0 ? `, ${TASKS_COPY.dueAnnouncement(dueCount).replace(/\.$/, '')}` : ''}`}
        aria-expanded={isExpanded}
        onClick={expandClick}
        onMouseEnter={() => scheduleHover(true)}
        onMouseLeave={() => scheduleHover(false)}
      >
        <span className={styles['pillClock']}>{clock.time}</span>
        {visualState === 'collapsed' && activeApp !== null ? (
          <>
            {/* A real space keeps the visible text equal to the accessible name ("time app"). */}
            {' '}
            <ActiveAppChip app={activeApp} />
          </>
        ) : null}
        {visualState === 'collapsed' && activeApp === null ? <span className={styles['pillDate']}>{clock.date}</span> : null}
        {dueCount > 0 && (visualState === 'collapsed' || visualState === 'idle') ? (
          <span className={styles['pillAlert']} aria-hidden="true">
            {dueCount} due
          </span>
        ) : null}
      </button>
      {/* Reminders that come due are announced politely while the panel is closed; the Tasks tab announces them when open. */}
      <div role="status" aria-live="polite" className={styles['srOnly']} data-testid="island-live">
        {dueCount > 0 && !isExpanded ? TASKS_COPY.dueAnnouncement(dueCount) : ''}
      </div>

      {visualState === 'collapsed' || isExpanded || contentAlive ? (
        <section
          className={styles['expandedCard']}
          data-open={isExpanded}
          data-testid="island-expanded"
          aria-label="Orbit island panel"
          aria-hidden={!isExpanded}
          onFocus={keepOpenWhileFocused}
          onMouseEnter={() => scheduleHover(true)}
          onMouseLeave={() => scheduleHover(false)}
          onWheel={(e) => {
            if (Math.abs(e.deltaX) > Math.abs(e.deltaY) && e.deltaX !== 0) handleWheel(e.deltaX);
          }}
        >
          <IslandTabBar
            tabs={tabs}
            activeTab={resolvedTab}
            isExpanded={isExpanded}
            tabRefs={tabRefs}
            onSelect={setActiveTab}
            onKeyDown={onTabKeyDown}
            onWheel={(e) => {
              const primary = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
              if (primary !== 0) { e.preventDefault(); handleWheel(primary); }
            }}
            onCollapse={collapse}
          />
          <IslandTabPanel
            activeTab={resolvedTab}
            mounted={contentAlive}
            planets={planets}
            loading={loading}
            error={error}
            googleStatus={googleStatus}
            googleData={googleData}
            onRetry={retry}
            onRefreshGoogle={refreshGoogle}
            onOpenAccounts={openAccounts}
            onFocusInput={focusInput}
            onActivate={activatePlanet}
            onCollapse={collapse}
            expanded={isExpanded}
            onEscapeGuard={setEscapeGuard}
            worldClocks={worldClocks}
            weekNumbers={weekNumbers}
          />
        </section>
      ) : null}
    </div>
  );
}
