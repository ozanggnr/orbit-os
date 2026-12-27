// Pure TypeScript interaction state machine, tab navigation helpers, and content filters for the
// UI-3 top island (ADR-0025). Zero React, DOM, Pixi, or Tauri imports; injected clock for tests.

export type IslandPresence = 'hidden' | 'thin' | 'normal';
export type IslandVisualState = 'hidden' | 'thin' | 'idle' | 'collapsed' | 'expanded';
export type IslandTabKey = 'workbench' | 'agenda' | 'search' | 'notes' | 'todo';

export const HOVER_DWELL_IN_MS = 250;
export const HOVER_DWELL_OUT_MS = 350;
export const WHEEL_NOTCH_PX = 80;
export const MAX_NOTE_CHARS = 20_000;
export const MAX_TODO_CHARS = 200;
/** UI-4 Step 0: tab content and planet data are dropped this long after the island collapses. */
export const CONTENT_GRACE_MS = 4_000;

/** Pure: whether expanded-panel content stays mounted (`collapsedAtMs` null while expanded). */
export function keepIslandContent(expanded: boolean, collapsedAtMs: number | null, nowMs: number): boolean {
  if (expanded) return true;
  if (collapsedAtMs === null) return false;
  return nowMs - collapsedAtMs < CONTENT_GRACE_MS;
}

export interface IslandMachineState {
  readonly presence: IslandPresence;
  readonly expanded: boolean;
  readonly hovering: boolean;
  readonly inputFocused: boolean;
  readonly reenterRequired: boolean;
  readonly enterSinceMs: number | null;
  readonly leaveSinceMs: number | null;
  readonly monitorId: string;
}

export type IslandMachineEvent =
  | { readonly type: 'pointer-enter'; readonly nowMs: number }
  | { readonly type: 'pointer-leave'; readonly nowMs: number }
  | { readonly type: 'tick'; readonly nowMs: number }
  | { readonly type: 'click-pill' }
  | { readonly type: 'toggle-hotkey' }
  | { readonly type: 'focus-input' }
  | { readonly type: 'escape'; readonly pointerInside: boolean }
  | { readonly type: 'presence'; readonly presence: IslandPresence }
  | { readonly type: 'monitor-switch'; readonly monitorId: string };

export function createIslandMachineState(monitorId = 'primary'): IslandMachineState {
  return {
    presence: 'normal',
    expanded: false,
    hovering: false,
    inputFocused: false,
    reenterRequired: false,
    enterSinceMs: null,
    leaveSinceMs: null,
    monitorId,
  };
}

export function deriveVisualState(state: IslandMachineState): IslandVisualState {
  if (state.presence === 'hidden') return 'hidden';
  if (state.expanded) return 'expanded';
  if (state.presence === 'thin') return 'thin';
  return state.hovering ? 'collapsed' : 'idle';
}

export function transitionMode(reducedMotion: boolean): 'instant' | 'spring' {
  return reducedMotion ? 'instant' : 'spring';
}

function resetHidden(state: IslandMachineState): IslandMachineState {
  return {
    ...state,
    presence: 'hidden',
    expanded: false,
    hovering: false,
    inputFocused: false,
    reenterRequired: false,
    enterSinceMs: null,
    leaveSinceMs: null,
  };
}

function stepTick(state: IslandMachineState, nowMs: number): IslandMachineState {
  if (state.presence === 'hidden') return state;
  if (state.hovering && !state.expanded && state.enterSinceMs !== null) {
    if (nowMs - state.enterSinceMs >= HOVER_DWELL_IN_MS) {
      return { ...state, expanded: true, enterSinceMs: null, leaveSinceMs: null };
    }
    return state;
  }
  if (!state.hovering && state.expanded && !state.inputFocused && state.leaveSinceMs !== null) {
    if (nowMs - state.leaveSinceMs >= HOVER_DWELL_OUT_MS) {
      return { ...state, expanded: false, leaveSinceMs: null };
    }
  }
  return state;
}

export function stepIsland(state: IslandMachineState, event: IslandMachineEvent): IslandMachineState {
  switch (event.type) {
    case 'presence':
      return event.presence === 'hidden' ? resetHidden(state) : { ...state, presence: event.presence };
    case 'pointer-enter':
      if (state.presence === 'hidden' || state.reenterRequired) return state;
      return {
        ...state,
        hovering: true,
        leaveSinceMs: null,
        enterSinceMs: state.expanded ? null : (state.enterSinceMs ?? event.nowMs),
      };
    case 'pointer-leave':
      return {
        ...state,
        hovering: false,
        reenterRequired: false,
        enterSinceMs: null,
        leaveSinceMs: state.expanded && !state.inputFocused ? (state.leaveSinceMs ?? event.nowMs) : null,
      };
    case 'tick':
      return stepTick(state, event.nowMs);
    case 'click-pill':
      if (state.presence === 'hidden') return state;
      return {
        ...state,
        expanded: !state.expanded,
        inputFocused: false,
        reenterRequired: state.expanded && state.hovering,
        enterSinceMs: null,
        leaveSinceMs: null,
      };
    case 'toggle-hotkey':
      if (state.presence === 'hidden') return state;
      return state.expanded
        ? { ...state, expanded: false, inputFocused: false, enterSinceMs: null, leaveSinceMs: null }
        : { ...state, expanded: true, inputFocused: true, reenterRequired: false, enterSinceMs: null, leaveSinceMs: null };
    case 'focus-input':
      if (state.presence === 'hidden') return state;
      return { ...state, expanded: true, inputFocused: true, leaveSinceMs: null };
    case 'escape':
      return {
        ...state,
        expanded: false,
        inputFocused: false,
        hovering: false,
        reenterRequired: event.pointerInside,
        enterSinceMs: null,
        leaveSinceMs: null,
      };
    case 'monitor-switch':
      return { ...state, monitorId: event.monitorId, enterSinceMs: null, leaveSinceMs: null };
  }
}

/** Clamped tab index move (no wrap for wheel; optional wrap for arrow keys). */
export function moveTabIndex(current: number, delta: number, count: number, wrap: boolean): number {
  if (count <= 0) return 0;
  if (wrap) return ((current + delta) % count + count) % count;
  return Math.max(0, Math.min(count - 1, current + delta));
}

/** Accumulates wheel / touchpad swipe delta into discrete tab steps; reverses reset cleanly. */
export function accumulateWheelStep(
  accumulator: number,
  delta: number,
  threshold = WHEEL_NOTCH_PX,
): { readonly step: -1 | 0 | 1; readonly remainder: number } {
  if (delta === 0) return { step: 0, remainder: accumulator };
  const reset = (accumulator > 0 && delta < 0) || (accumulator < 0 && delta > 0) ? 0 : accumulator;
  const next = reset + delta;
  if (next >= threshold) return { step: 1, remainder: 0 };
  if (next <= -threshold) return { step: -1, remainder: 0 };
  return { step: 0, remainder: next };
}

/** Extracts the first non-empty line of a plain-text note as its list title. */
export function noteTitleFromBody(body: string): string {
  const line = body
    .split(/\r?\n/)
    .map((part) => part.trim())
    .find((part) => part.length > 0);
  if (!line) return 'Untitled note';
  return line.length > 48 ? `${line.slice(0, 47)}…` : line;
}

export interface IslandPlanetItem {
  readonly id: string;
  readonly providerId: string;
  readonly orbit: string;
  readonly title: string;
  readonly subtitle: string | null;
  readonly badge: string | number | null;
  readonly weight: number;
  readonly startsAt: number | null;
  readonly endsAt: number | null;
}

export interface WorkbenchGroups {
  readonly repos: readonly IslandPlanetItem[];
  readonly sessions: readonly IslandPlanetItem[];
  readonly folders: readonly IslandPlanetItem[];
  readonly skills: readonly IslandPlanetItem[];
}

export function groupWorkbenchPlanets(planets: readonly IslandPlanetItem[]): WorkbenchGroups {
  const repos: IslandPlanetItem[] = [];
  const sessions: IslandPlanetItem[] = [];
  const folders: IslandPlanetItem[] = [];
  const skills: IslandPlanetItem[] = [];
  for (const planet of planets) {
    if (planet.providerId === 'git') repos.push(planet);
    else if (planet.providerId === 'claude') sessions.push(planet);
    else if (planet.providerId === 'folders') folders.push(planet);
    else if (planet.providerId === 'skills') skills.push(planet);
  }
  const byWeight = (a: IslandPlanetItem, b: IslandPlanetItem): number =>
    b.weight - a.weight || a.title.localeCompare(b.title);
  repos.sort(byWeight);
  sessions.sort(byWeight);
  folders.sort(byWeight);
  skills.sort(byWeight);
  return { repos, sessions, folders, skills };
}

export function selectAgendaEvents(planets: readonly IslandPlanetItem[]): readonly IslandPlanetItem[] {
  return planets
    .filter((p) => p.orbit === 'day' || p.providerId === 'calendar' || p.startsAt !== null)
    .sort((a, b) => (a.startsAt ?? Number.MAX_SAFE_INTEGER) - (b.startsAt ?? Number.MAX_SAFE_INTEGER));
}
