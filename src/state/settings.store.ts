// Settings cache. Rust owns the values; this store reads and writes them through the ipc client only.
import { create } from 'zustand';
import { ipc } from '../ipc/client';
import type { IpcFailure, IpcResult } from '../ipc/client';
import type {
  DockHotkeyModifier,
  DockVisibility,
  IslandTabId,
  Motion,
  AppImageMode,
  Settings,
  SettingChange,
  SettingsSnapshot,
  Theme,
  WindowModeChoice,
  DesktopChoice,
} from '../ipc/generated';

export const DEFAULT_ISLAND_TABS: readonly IslandTabId[] = [
  'workbench',
  'agenda',
  'search',
  'notes',
  'todo',
  'controls',
  'music',
  'widgets',
];

/** Used until the first read succeeds, and when it fails (browser without Tauri). Mirrors the Rust defaults. */
export const DEFAULT_SETTINGS: Settings = {
  theme: 'system',
  motion: 'system',
  appImages: 'auto',
  hotkey: 'Ctrl+Alt+Shift+Space',
  autostart: false,
  windowMode: 'auto',
  desktopMode: 'unset',
  hideTaskbar: false,
  maxPlanets: 24,
  autoAdd: true,
  islandEnabled: true,
  islandHotkey: 'Ctrl+Alt+Shift+I',
  islandTabs: [...DEFAULT_ISLAND_TABS],
  islandWorldClocks: [],
  islandActiveApp: false,
  islandWeekNumbers: false,
  lyricsEnabled: false,
  lyricsOffsetMs: 0,
  dockEnabled: true,
  dockVisibility: 'smart',
  dockMagnification: true,
  dockShowRunning: true,
  dockShowBattery: true,
  updateChecks: true,
  dockHotkeys: 'off',
  dockPins: [],
  onboardingCompleted: false,
};

export type SettingsStatus = 'idle' | 'loading' | 'ready' | 'error';

export interface SettingsState {
  readonly values: Settings;
  readonly status: SettingsStatus;
  readonly error: IpcFailure | null;
  readonly load: () => Promise<void>;
  readonly setTheme: (theme: Theme) => Promise<void>;
  readonly setMotion: (motion: Motion) => Promise<void>;
  readonly setAppImages: (appImages: AppImageMode) => Promise<void>;
  readonly setMaxPlanets: (maxPlanets: number) => Promise<void>;
  readonly setAutoAdd: (autoAdd: boolean) => Promise<void>;
  readonly setIslandEnabled: (islandEnabled: boolean) => Promise<void>;
  readonly setIslandHotkey: (islandHotkey: string) => Promise<void>;
  readonly setIslandTabs: (islandTabs: IslandTabId[]) => Promise<void>;
  readonly setIslandWorldClocks: (islandWorldClocks: string[]) => Promise<void>;
  readonly setIslandActiveApp: (islandActiveApp: boolean) => Promise<void>;
  readonly setIslandWeekNumbers: (islandWeekNumbers: boolean) => Promise<void>;
  readonly setLyricsEnabled: (lyricsEnabled: boolean) => Promise<void>;
  readonly setLyricsOffsetMs: (lyricsOffsetMs: number) => Promise<void>;
  readonly setDockEnabled: (dockEnabled: boolean) => Promise<void>;
  readonly setDockVisibility: (dockVisibility: DockVisibility) => Promise<void>;
  readonly setDockMagnification: (dockMagnification: boolean) => Promise<void>;
  readonly setDockShowRunning: (dockShowRunning: boolean) => Promise<void>;
  readonly setDockShowBattery: (dockShowBattery: boolean) => Promise<void>;
  readonly setUpdateChecks: (updateChecks: boolean) => Promise<void>;
  readonly setDockHotkeys: (dockHotkeys: DockHotkeyModifier) => Promise<void>;
  readonly setDockPins: (dockPins: string[]) => Promise<void>;
  readonly setHotkey: (hotkey: string) => Promise<void>;
  readonly setAutostart: (autostart: boolean) => Promise<void>;
  readonly setWindowMode: (windowMode: WindowModeChoice) => Promise<void>;
  readonly setDesktopMode: (desktopMode: DesktopChoice) => Promise<void>;
  readonly setHideTaskbar: (hideTaskbar: boolean) => Promise<void>;
  readonly completeOnboarding: () => Promise<void>;
  /** Safe-mode actions. The result tells whether it worked. */
  readonly disableAutostart: () => Promise<boolean>;
  readonly resetLayout: () => Promise<boolean>;
  /** Follows changes made in the tray menu. Returns the unsubscribe function. */
  readonly watch: () => Promise<() => void>;
}

const NO_OP = (): void => undefined;

export const useSettingsStore = create<SettingsState>()((set, get) => {
  /** Optimistic write: show the value now, roll back to the last known values if Rust refuses it. */
  let pendingWrites = 0;
  /** Counts everything that brought newer values, so that a slow read cannot overwrite them. */
  let latestChange = 0;

  /**
   * Optimistic write. Writes may overlap (arrow keys on a segmented control), so a failure rolls back only
   * its own key, and a server snapshot is applied only when no other write is still in flight.
   */
  async function write(change: SettingChange, apply: Partial<Settings>): Promise<void> {
    const key = change.key;
    const previousValue = get().values[key];
    pendingWrites += 1;
    set({ values: { ...get().values, ...apply }, error: null });
    const result = await ipc.settings.set(change);
    pendingWrites -= 1;
    if (!result.ok) {
      set((state) => ({ values: { ...state.values, [key]: previousValue }, error: result.error }));
    } else if (pendingWrites === 0) {
      set({ values: result.value.values, status: 'ready' });
    } else {
      set({ status: 'ready' });
    }
  }

  /** Not optimistic: these change more than one thing, and the page must show what really happened. */
  async function act(action: () => Promise<IpcResult<SettingsSnapshot>>): Promise<boolean> {
    const result = await action();
    if (result.ok) set({ values: result.value.values, status: 'ready', error: null });
    else set({ error: result.error });
    return result.ok;
  }

  return {
    values: DEFAULT_SETTINGS,
    status: 'idle',
    error: null,
    load: async () => {
      const startedAt = latestChange;
      // A reload keeps the current screen: only the first read has nothing to show.
      if (get().status !== 'ready') set({ status: 'loading' });
      const result = await ipc.settings.get();
      if (result.ok) {
        set(pendingWrites === 0 && latestChange === startedAt ? { values: result.value.values, status: 'ready', error: null } : { status: 'ready' });
      } else {
        set({ status: 'error', error: result.error });
      }
    },
    setTheme: (theme) => write({ key: 'theme', value: theme }, { theme }),
    setMotion: (motion) => write({ key: 'motion', value: motion }, { motion }),
    setAppImages: (appImages) => write({ key: 'appImages', value: appImages }, { appImages }),
    setMaxPlanets: (maxPlanets) => write({ key: 'maxPlanets', value: maxPlanets }, { maxPlanets }),
    setAutoAdd: (autoAdd) => write({ key: 'autoAdd', value: autoAdd }, { autoAdd }),
    setIslandEnabled: (islandEnabled) => write({ key: 'islandEnabled', value: islandEnabled }, { islandEnabled }),
    setIslandHotkey: (islandHotkey) => write({ key: 'islandHotkey', value: islandHotkey }, { islandHotkey }),
    setIslandTabs: (islandTabs) => write({ key: 'islandTabs', value: islandTabs }, { islandTabs }),
    setIslandWorldClocks: (islandWorldClocks) =>
      write({ key: 'islandWorldClocks', value: islandWorldClocks }, { islandWorldClocks }),
    setIslandActiveApp: (islandActiveApp) =>
      write({ key: 'islandActiveApp', value: islandActiveApp }, { islandActiveApp }),
    setIslandWeekNumbers: (islandWeekNumbers) =>
      write({ key: 'islandWeekNumbers', value: islandWeekNumbers }, { islandWeekNumbers }),
    setLyricsEnabled: (lyricsEnabled) => write({ key: 'lyricsEnabled', value: lyricsEnabled }, { lyricsEnabled }),
    setLyricsOffsetMs: (lyricsOffsetMs) =>
      write({ key: 'lyricsOffsetMs', value: lyricsOffsetMs }, { lyricsOffsetMs }),
    setDockEnabled: (dockEnabled) => write({ key: 'dockEnabled', value: dockEnabled }, { dockEnabled }),
    setDockVisibility: (dockVisibility) => write({ key: 'dockVisibility', value: dockVisibility }, { dockVisibility }),
    setDockMagnification: (dockMagnification) =>
      write({ key: 'dockMagnification', value: dockMagnification }, { dockMagnification }),
    setDockShowRunning: (dockShowRunning) =>
      write({ key: 'dockShowRunning', value: dockShowRunning }, { dockShowRunning }),
    setDockShowBattery: (dockShowBattery) =>
      write({ key: 'dockShowBattery', value: dockShowBattery }, { dockShowBattery }),
    setUpdateChecks: (updateChecks) => write({ key: 'updateChecks', value: updateChecks }, { updateChecks }),
    setDockHotkeys: (dockHotkeys) => write({ key: 'dockHotkeys', value: dockHotkeys }, { dockHotkeys }),
    setDockPins: (dockPins) => write({ key: 'dockPins', value: dockPins }, { dockPins }),
    setHotkey: (hotkey) => write({ key: 'hotkey', value: hotkey }, { hotkey }),
    setAutostart: (autostart) => write({ key: 'autostart', value: autostart }, { autostart }),
    setWindowMode: (windowMode) => write({ key: 'windowMode', value: windowMode }, { windowMode }),
    setDesktopMode: (desktopMode) => write({ key: 'desktopMode', value: desktopMode }, { desktopMode }),
    setHideTaskbar: (hideTaskbar) => write({ key: 'hideTaskbar', value: hideTaskbar }, { hideTaskbar }),
    disableAutostart: () => act(ipc.settings.disableAutostart),
    resetLayout: () => act(ipc.settings.resetLayout),
    watch: async () => {
      try {
        return await ipc.events.onSettingsChanged((change) => {
          if (!change.ok) void get().load();
          // With a write in flight, its answer brings this change along.
          else if (pendingWrites === 0) {
            latestChange += 1;
            set({ values: change.value.values, status: 'ready', error: null });
          }
        });
      } catch {
        return NO_OP; // no Tauri runtime (plain browser)
      }
    },
    completeOnboarding: () =>
      write({ key: 'onboardingCompleted', value: true }, { onboardingCompleted: true }),
  };
});
