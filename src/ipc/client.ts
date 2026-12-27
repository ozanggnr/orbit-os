// The only module that talks to Rust. Commands never throw: they return an IpcResult.
import type { UnlistenFn } from '@tauri-apps/api/event';
import {
  DecodeError,
  decodeActivationResult,
  decodeControlsStatus,
  decodeCount,
  decodeDockSnapshot,
  decodeDockState,
  decodeFeedResult,
  decodeFlag,
  decodeGoogleClientInfo,
  decodeRemoveAllResult,
  decodeGoogleDataSnapshot,
  decodeGoogleStatusSnapshot,
  decodeGoogleTaskLists,
  decodeGoogleTaskRow,
  decodeGoogleTaskRows,
  decodeHiddenPlanets,
  decodeIconBytes,
  decodeIpcError,
  decodeIslandState,
  decodeLyricsResult,
  decodeMediaSnapshot,
  decodeActiveApp,
  decodeMediaStatus,
  decodeNote,
  decodeNotes,
  decodeOptionalNote,
  decodePlanetActions,
  decodePlanetsChanged,
  decodeExitOutcome,
  decodePowerOutcome,
  decodeProviderSettings,
  decodeProviderStatuses,
  decodeProviderStatusEntry,
  decodeSettingsSnapshot,
  decodeShellOpenSettings,
  decodeAuxWindowDisabled,
  decodeShellStatus,
  decodeTodoItem,
  decodeTodos,
  decodeUpdateSnapshot,
  decodeWidgetStats,
} from './decode';
import type { Decoder } from './decode';
import { commands, events } from './generated';
import type {
  ActivationResult_Serialize as ActivationResult,
  ActiveApp_Serialize as ActiveApp,
  ControlsStatus_Serialize as ControlsStatus,
  LaunchTarget,
  PowerAction,
  ExitOutcome,
  PowerOutcome,
  DiagReport,
  DockSnapshot,
  DockStatePayload,
  ConsolePage,
  FeedResult_Serialize as FeedResult,
  GoogleClientInfo_Serialize as GoogleClientInfo,
  GoogleDataSnapshot,
  GoogleStatusSnapshot,
  GoogleTaskList,
  GoogleTaskRow_Serialize as GoogleTaskRow,
  RemoveAllResult,
  HiddenPlanet,
  IpcErrorCode,
  IslandStatePayload,
  MediaCommand,
  LyricsResult,
  MediaSnapshot_Serialize as MediaSnapshot,
  MediaStatus,
  Note,
  PlanetAction,
  PlanetsChanged,
  ProviderSettings,
  ProviderStatusEntry,
  SettingChange,
  SettingsSnapshot,
  AuxWindowDisabled,
  ShellOpenSettings,
  ShellStatus_Serialize as ShellStatus,
  TodoItem,
  UpdateSnapshot_Serialize as UpdateSnapshot,
  WidgetStats_Serialize as WidgetStats,
} from './generated';
import { mapPlanetsSnapshot } from './mapping';
import type { MappedPlanets } from './mapping';

/** `transport`: the call did not reach a command, or the answer had an unexpected shape. */
export interface IpcFailure {
  readonly code: IpcErrorCode | 'transport';
  readonly message: string;
}

export type IpcResult<T> =
  | { readonly ok: true; readonly value: T }
  | { readonly ok: false; readonly error: IpcFailure };

/** For commands whose only answer is that they worked. */
const decodeNothing: Decoder<null> = () => null;

type RawResult = { readonly status: 'ok'; readonly data: unknown } | { readonly status: 'error'; readonly error: unknown };

const TRANSPORT_MESSAGE = 'Orbit OS could not complete the request.';

/** Only a DecodeError message is safe to pass on: it names a path, never a value. */
function toTransportFailure(error: unknown): IpcFailure {
  return { code: 'transport', message: error instanceof DecodeError ? error.message : TRANSPORT_MESSAGE };
}

/** Tauri itself rejects with plain strings (unknown command, denied permission, bad argument). */
function toFailure(error: unknown): IpcFailure {
  try {
    return decodeIpcError(error);
  } catch {
    return toTransportFailure(null);
  }
}

async function call<T>(command: () => Promise<RawResult>, decode: Decoder<T>): Promise<IpcResult<T>> {
  try {
    const result = await command();
    return result.status === 'ok'
      ? { ok: true, value: decode(result.data) }
      : { ok: false, error: toFailure(result.error) };
  } catch (error: unknown) {
    return { ok: false, error: toTransportFailure(error) };
  }
}

function decodeEvent<T>(payload: unknown, decode: Decoder<T>): IpcResult<T> {
  try {
    return { ok: true, value: decode(payload) };
  } catch (error: unknown) {
    return { ok: false, error: toTransportFailure(error) };
  }
}

export const ipc = {
  planets: {
    list: (): Promise<IpcResult<MappedPlanets>> => call(() => commands.planetsList(), mapPlanetsSnapshot),
    /** Without `actionId`, runs the primary action. */
    activate: (planetId: string, actionId: string | null = null): Promise<IpcResult<ActivationResult>> =>
      call(() => commands.planetActivate(planetId, actionId), decodeActivationResult),
    actions: (planetId: string): Promise<IpcResult<PlanetAction[]>> =>
      call(() => commands.planetActions(planetId), decodePlanetActions),
    pin: (planetId: string, orbit: string, slot: number): Promise<IpcResult<null>> =>
      call(() => commands.planetPin(planetId, orbit, slot), decodeNothing),
    unpin: (planetId: string): Promise<IpcResult<null>> =>
      call(() => commands.planetUnpin(planetId), decodeNothing),
    hide: (planetId: string, orbit: string): Promise<IpcResult<null>> =>
      call(() => commands.planetHide(planetId, orbit), decodeNothing),
    unhide: (planetId: string): Promise<IpcResult<null>> =>
      call(() => commands.planetUnhide(planetId), decodeNothing),
    hidden: (): Promise<IpcResult<HiddenPlanet[]>> =>
      call(() => commands.planetsHidden(), decodeHiddenPlanets),
    favorite: (planetId: string): Promise<IpcResult<null>> =>
      call(() => commands.planetFavorite(planetId), decodeNothing),
    unfavorite: (planetId: string): Promise<IpcResult<null>> =>
      call(() => commands.planetUnfavorite(planetId), decodeNothing),
    setFavorites: (planetIds: string[]): Promise<IpcResult<null>> =>
      call(() => commands.orbitSetFavorites(planetIds), decodeNothing),
    resetAutoApps: (): Promise<IpcResult<null>> =>
      call(() => commands.orbitResetAutoApps(), decodeNothing),
    markSeen: (planetId: string): Promise<IpcResult<null>> =>
      call(() => commands.planetMarkSeen(planetId), decodeNothing),
  },
  icons: {
    /** The PNG of an app icon. */
    get: (key: string): Promise<IpcResult<Uint8Array<ArrayBuffer>>> => call(() => commands.iconGet(key), decodeIconBytes),
  },
  settings: {
    get: (): Promise<IpcResult<SettingsSnapshot>> => call(() => commands.settingsGet(), decodeSettingsSnapshot),
    set: (change: SettingChange): Promise<IpcResult<SettingsSnapshot>> =>
      call(() => commands.settingsSet(change), decodeSettingsSnapshot),
    /** Removes the autostart entry first, then stores the choice. */
    disableAutostart: (): Promise<IpcResult<SettingsSnapshot>> =>
      call(() => commands.autostartDisable(), decodeSettingsSnapshot),
    /** Removes all pins and the layout settings. */
    resetLayout: (): Promise<IpcResult<SettingsSnapshot>> => call(() => commands.layoutReset(), decodeSettingsSnapshot),
  },
  shell: {
    /** The first frame is drawn: Rust shows the window now. */
    ready: (): Promise<IpcResult<null>> => call(() => commands.shellReady(), decodeNothing),
    status: (): Promise<IpcResult<ShellStatus>> => call(() => commands.shellStatus(), decodeShellStatus),
    openOverlay: (): Promise<IpcResult<null>> => call(() => commands.shellOpenOverlay(), decodeNothing),
    dismissOverlay: (): Promise<IpcResult<null>> => call(() => commands.shellDismissOverlay(), decodeNothing),
    openSettingsAccounts: (): Promise<IpcResult<null>> =>
      call(() => commands.shellOpenSettingsAccounts(), decodeNothing),
  },
  update: {
    status: (): Promise<IpcResult<UpdateSnapshot>> => call(() => commands.updateStatus(), decodeUpdateSnapshot),
    /** Starts a check; the answer arrives as an update status event. */
    check: (): Promise<IpcResult<null>> => call(() => commands.updateCheck(), decodeNothing),
    /** Installs the downloaded, verified build and restarts. */
    install: (): Promise<IpcResult<null>> => call(() => commands.updateInstall(), decodeNothing),
    openPreviousRelease: (): Promise<IpcResult<null>> =>
      call(() => commands.updateOpenPreviousRelease(), decodeNothing),
  },
  diag: {
    /** Asks whether ORBIT_DIAG is on (report null), or sends one second of frame numbers. */
    report: (report: DiagReport | null): Promise<IpcResult<boolean>> =>
      call(() => commands.diagReport(report), decodeFlag),
  },
  google: {
    status: (): Promise<IpcResult<GoogleStatusSnapshot>> =>
      call(() => commands.googleStatus(), decodeGoogleStatusSnapshot),
    data: (): Promise<IpcResult<GoogleDataSnapshot>> =>
      call(() => commands.googleData(), decodeGoogleDataSnapshot),
    connectStart: (): Promise<IpcResult<GoogleStatusSnapshot>> =>
      call(() => commands.googleConnectStart(), decodeGoogleStatusSnapshot),
    connectCancel: (): Promise<IpcResult<GoogleStatusSnapshot>> =>
      call(() => commands.googleConnectCancel(), decodeGoogleStatusSnapshot),
    disconnect: (): Promise<IpcResult<GoogleStatusSnapshot>> =>
      call(() => commands.googleDisconnect(), decodeGoogleStatusSnapshot),
    refreshNow: (): Promise<IpcResult<GoogleStatusSnapshot>> =>
      call(() => commands.googleRefreshNow(), decodeGoogleStatusSnapshot),
    setCalendars: (calendarIds: string[], showDeclined: boolean): Promise<IpcResult<GoogleStatusSnapshot>> =>
      call(() => commands.googleSetCalendars(calendarIds, showDeclined), decodeGoogleStatusSnapshot),
    /** Main window only. On: asks Google for the Tasks write scope. Off: stops writes at once. */
    setTaskEditing: (enabled: boolean): Promise<IpcResult<GoogleStatusSnapshot>> =>
      call(() => commands.googleSetTaskEditing(enabled), decodeGoogleStatusSnapshot),
  },
  /** Google Tasks for the Tasks tab (island window only, UI-7b). Writes need "Allow editing tasks". */
  googleTasks: {
    lists: (): Promise<IpcResult<GoogleTaskList[]>> =>
      call(() => commands.googleTaskLists(), decodeGoogleTaskLists),
    list: (listId: string, showCompleted: boolean): Promise<IpcResult<GoogleTaskRow[]>> =>
      call(() => commands.googleTasksList(listId, showCompleted), decodeGoogleTaskRows),
    create: (
      listId: string,
      title: string,
      due: string | null,
      notes: string | null,
    ): Promise<IpcResult<GoogleTaskRow>> =>
      call(() => commands.googleTaskCreate(listId, title, due, notes), decodeGoogleTaskRow),
    update: (listId: string, taskId: string, title: string, due: string | null): Promise<IpcResult<GoogleTaskRow>> =>
      call(() => commands.googleTaskUpdate(listId, taskId, title, due), decodeGoogleTaskRow),
    setDone: (listId: string, taskId: string, done: boolean): Promise<IpcResult<GoogleTaskRow>> =>
      call(() => commands.googleTaskSetDone(listId, taskId, done), decodeGoogleTaskRow),
    delete: (listId: string, taskId: string): Promise<IpcResult<null>> =>
      call(() => commands.googleTaskDelete(listId, taskId), decodeNothing),
  },
  /** Settings > Connections (UI-7a). Main window only; no secret ever comes back. */
  connections: {
    googleClientInfo: (): Promise<IpcResult<GoogleClientInfo>> =>
      call(() => commands.googleClientInfo(), decodeGoogleClientInfo),
    /** The client secret goes in and never comes out. */
    googleClientSave: (clientId: string, clientSecret: string): Promise<IpcResult<GoogleStatusSnapshot>> =>
      call(() => commands.googleClientSave(clientId, clientSecret), decodeGoogleStatusSnapshot),
    googleClientRemove: (): Promise<IpcResult<GoogleStatusSnapshot>> =>
      call(() => commands.googleClientRemove(), decodeGoogleStatusSnapshot),
    /** Opens one page of the Google Cloud Console in the browser. The page is named, never an address. */
    googleConsoleOpen: (page: ConsolePage): Promise<IpcResult<null>> =>
      call(() => commands.googleConsoleOpen(page), decodeNothing),
    feedsList: (): Promise<IpcResult<FeedResult>> => call(() => commands.feedsList(), decodeFeedResult),
    feedAdd: (name: string, url: string): Promise<IpcResult<FeedResult>> =>
      call(() => commands.feedAdd(name, url), decodeFeedResult),
    feedRename: (id: string, name: string): Promise<IpcResult<FeedResult>> =>
      call(() => commands.feedRename(id, name), decodeFeedResult),
    feedSetEnabled: (id: string, enabled: boolean): Promise<IpcResult<FeedResult>> =>
      call(() => commands.feedSetEnabled(id, enabled), decodeFeedResult),
    feedRemove: (id: string): Promise<IpcResult<FeedResult>> =>
      call(() => commands.feedRemove(id), decodeFeedResult),
    feedRetry: (id: string): Promise<IpcResult<FeedResult>> =>
      call(() => commands.feedRetry(id), decodeFeedResult),
    removeAll: (): Promise<IpcResult<RemoveAllResult>> =>
      call(() => commands.connectionsRemoveAll(), decodeRemoveAllResult),
  },
  island: {
    expand: (): Promise<IpcResult<null>> => call(() => commands.islandExpand(), decodeNothing),
    collapse: (): Promise<IpcResult<null>> => call(() => commands.islandCollapse(), decodeNothing),
    focusInput: (): Promise<IpcResult<null>> => call(() => commands.islandFocusInput(), decodeNothing),
  },
  /** Quick Controls of the island (ADR-0035). Island window only. */
  controls: {
    status: (): Promise<IpcResult<ControlsStatus>> => call(() => commands.controlsStatus(), decodeControlsStatus),
    setVolume: (level: number): Promise<IpcResult<null>> => call(() => commands.volumeSet(level), decodeNothing),
    setMuted: (muted: boolean): Promise<IpcResult<null>> => call(() => commands.volumeSetMuted(muted), decodeNothing),
    powerRequest: (action: PowerAction): Promise<IpcResult<PowerOutcome>> =>
      call(() => commands.powerRequest(action), decodePowerOutcome),
    powerConfirm: (token: string): Promise<IpcResult<PowerOutcome>> =>
      call(() => commands.powerConfirm(token), decodePowerOutcome),
    powerCancel: (): Promise<IpcResult<null>> => call(() => commands.powerCancel(), decodeNothing),
    launch: (target: LaunchTarget): Promise<IpcResult<null>> => call(() => commands.systemLaunch(target), decodeNothing),
  },
  /** "Exit Orbit OS" (ADR-0039): two steps, a one-time token valid for five seconds. Main window and island only. */
  app: {
    exitRequest: (): Promise<IpcResult<ExitOutcome>> => call(() => commands.appExitRequest(), decodeExitOutcome),
    exitConfirm: (token: string): Promise<IpcResult<ExitOutcome>> =>
      call(() => commands.appExitConfirm(token), decodeExitOutcome),
  },
  /** The opt-in active app in the collapsed pill. Name and icon only, never a window title. Island window only. */
  activeApp: {
    get: (): Promise<IpcResult<ActiveApp | null>> => call(() => commands.activeAppGet(), decodeActiveApp),
    icon: (key: string): Promise<IpcResult<Uint8Array<ArrayBuffer>>> =>
      call(() => commands.activeAppIcon(key), decodeIconBytes),
  },
  /** Music tab: system media sessions (ADR-0035). Island window only. Track data is never logged. */
  media: {
    subscribe: (): Promise<IpcResult<MediaStatus>> => call(() => commands.mediaSubscribe(), decodeMediaStatus),
    unsubscribe: (): Promise<IpcResult<null>> => call(() => commands.mediaUnsubscribe(), decodeNothing),
    command: (sessionId: string, command: MediaCommand): Promise<IpcResult<null>> =>
      call(() => commands.mediaCommand(sessionId, command), decodeNothing),
  },
  /** Opt-in synced lyrics (ADR-0040). The track is read in Rust from the media session; only its opaque id is sent. */
  lyrics: {
    /** Island window only. Sends nothing over the network unless the lyrics setting is on. */
    getForCurrent: (sessionId: string): Promise<IpcResult<LyricsResult>> =>
      call(() => commands.lyricsGetForCurrent(sessionId), decodeLyricsResult),
    /** Main window only: forgets every lyric held in memory. */
    clearCache: (): Promise<IpcResult<null>> => call(() => commands.lyricsClearCache(), decodeNothing),
    /** Island only: opens the LRCLIB home page in the default browser. */
    openSource: (): Promise<IpcResult<null>> => call(() => commands.lyricsOpenSource(), decodeNothing),
    /** Island only: opens Settings at the lyrics card. */
    openSettings: (): Promise<IpcResult<null>> => call(() => commands.shellOpenSettingsLyrics(), decodeNothing),
  },
  /** Widgets tab: system numbers, read only while the tab is visible. Island window only. */
  widgets: {
    sample: (): Promise<IpcResult<WidgetStats>> => call(() => commands.widgetsSample(), decodeWidgetStats),
    reset: (): Promise<IpcResult<null>> => call(() => commands.widgetsReset(), decodeNothing),
  },
  dock: {
    snapshot: (): Promise<IpcResult<DockSnapshot>> => call(() => commands.dockSnapshot(), decodeDockSnapshot),
    focusWindow: (windowId: string): Promise<IpcResult<null>> =>
      call(() => commands.dockFocusWindow(windowId), decodeNothing),
    closeWindow: (windowId: string): Promise<IpcResult<null>> =>
      call(() => commands.dockCloseWindow(windowId), decodeNothing),
    closeApp: (groupKey: string): Promise<IpcResult<number>> =>
      call(() => commands.dockCloseApp(groupKey), decodeCount),
    launch: (groupKey: string): Promise<IpcResult<null>> =>
      call(() => commands.dockLaunch(groupKey), decodeNothing),
    pin: (groupKey: string): Promise<IpcResult<DockSnapshot>> =>
      call(() => commands.dockPin(groupKey), decodeDockSnapshot),
    unpin: (groupKey: string): Promise<IpcResult<DockSnapshot>> =>
      call(() => commands.dockUnpin(groupKey), decodeDockSnapshot),
    reorder: (keys: string[]): Promise<IpcResult<DockSnapshot>> =>
      call(() => commands.dockReorder(keys), decodeDockSnapshot),
    setInteraction: (cardOpen: boolean, dragging: boolean, contentWidthDip: number): Promise<IpcResult<null>> =>
      call(() => commands.dockSetInteraction(cardOpen, dragging, contentWidthDip), decodeNothing),
    focusInput: (): Promise<IpcResult<null>> => call(() => commands.dockFocusInput(), decodeNothing),
    blurInput: (): Promise<IpcResult<null>> => call(() => commands.dockBlurInput(), decodeNothing),
  },
  notes: {
    list: (): Promise<IpcResult<Note[]>> => call(() => commands.notesList(), decodeNotes),
    create: (body: string): Promise<IpcResult<Note>> => call(() => commands.notesCreate(body), decodeNote),
    update: (id: string, body: string): Promise<IpcResult<Note | null>> =>
      call(() => commands.notesUpdate(id, body), decodeOptionalNote),
    delete: (id: string): Promise<IpcResult<null>> => call(() => commands.notesDelete(id), decodeNothing),
  },
  todos: {
    list: (): Promise<IpcResult<TodoItem[]>> => call(() => commands.todosList(), decodeTodos),
    create: (text: string, due: string | null = null, remindAt: number | null = null): Promise<IpcResult<TodoItem>> =>
      call(() => commands.todosCreate(text, due, remindAt), decodeTodoItem),
    /** Sets, moves or clears (null) the reminder of a task on this PC. The time is UTC milliseconds. */
    setReminder: (id: string, remindAt: number | null): Promise<IpcResult<TodoItem>> =>
      call(() => commands.todosSetReminder(id, remindAt), decodeTodoItem),
    /** Moves the reminder ten minutes ahead of now. */
    snooze: (id: string): Promise<IpcResult<TodoItem>> => call(() => commands.todosSnooze(id), decodeTodoItem),
    update: (id: string, text: string, due: string | null): Promise<IpcResult<TodoItem>> =>
      call(() => commands.todosUpdate(id, text, due), decodeTodoItem),
    toggle: (id: string, done: boolean): Promise<IpcResult<TodoItem>> =>
      call(() => commands.todosToggle(id, done), decodeTodoItem),
    delete: (id: string): Promise<IpcResult<null>> => call(() => commands.todosDelete(id), decodeNothing),
    clearCompleted: (): Promise<IpcResult<number>> => call(() => commands.todosClearCompleted(), decodeCount),
  },
  providers: {
    status: (): Promise<IpcResult<ProviderStatusEntry[]>> =>
      call(() => commands.providersStatus(), decodeProviderStatuses),
    settings: (): Promise<IpcResult<ProviderSettings[]>> =>
      call(() => commands.providersList(), decodeProviderSettings),
    setEnabled: (providerId: string, enabled: boolean): Promise<IpcResult<ProviderSettings[]>> =>
      call(() => commands.providerSetEnabled(providerId, enabled), decodeProviderSettings),
    pickFolder: (providerId: string): Promise<IpcResult<ProviderSettings[]>> =>
      call(() => commands.providerPickFolder(providerId), decodeProviderSettings),
    pickFile: (providerId: string): Promise<IpcResult<ProviderSettings[]>> =>
      call(() => commands.providerPickFile(providerId), decodeProviderSettings),
    removePath: (providerId: string, index: number): Promise<IpcResult<ProviderSettings[]>> =>
      call(() => commands.providerRemovePath(providerId, index), decodeProviderSettings),
  },
  /**
   * Rust does not repeat events. At startup, await these subscriptions first and call `planets.list`
   * and `providers.status` after that; otherwise a change in between is lost.
   * A failed result means that an event arrived but could not be read: list again in that case too.
   */
  events: {
    /** The planet list is out of date: call `planets.list` again. */
    onPlanetsChanged: (handler: (change: IpcResult<PlanetsChanged>) => void): Promise<UnlistenFn> =>
      events.planetsChanged.listen((event) => handler(decodeEvent(event.payload, decodePlanetsChanged))),
    onProviderStatus: (handler: (entry: IpcResult<ProviderStatusEntry>) => void): Promise<UnlistenFn> =>
      events.providerStatus.listen((event) => handler(decodeEvent(event.payload, decodeProviderStatusEntry))),
    onShellState: (handler: (status: IpcResult<ShellStatus>) => void): Promise<UnlistenFn> =>
      events.shellState.listen((event) => handler(decodeEvent(event.payload, decodeShellStatus))),
    /** A setting was changed outside of this page (tray menu). */
    onSettingsChanged: (handler: (snapshot: IpcResult<SettingsSnapshot>) => void): Promise<UnlistenFn> =>
      events.settingsChanged.listen((event) => handler(decodeEvent(event.payload, decodeSettingsSnapshot))),
    /** UI-3 island visibility, hover, and input-focus state. */
    onIslandState: (handler: (state: IpcResult<IslandStatePayload>) => void): Promise<UnlistenFn> =>
      events.islandState.listen((event) => handler(decodeEvent(event.payload, decodeIslandState))),
    onActiveAppChanged: (handler: (app: IpcResult<ActiveApp | null>) => void): Promise<UnlistenFn> =>
      events.activeappChanged.listen((event) => handler(decodeEvent(event.payload, decodeActiveApp))),
    onMediaChanged: (handler: (snapshot: IpcResult<MediaSnapshot>) => void): Promise<UnlistenFn> =>
      events.mediaChanged.listen((event) => handler(decodeEvent(event.payload, decodeMediaSnapshot))),
    onNotesChanged: (handler: () => void): Promise<UnlistenFn> => events.notesChanged.listen(() => handler()),
    onTodosChanged: (handler: () => void): Promise<UnlistenFn> => events.todosChanged.listen(() => handler()),
    onDockState: (handler: (state: IpcResult<DockStatePayload>) => void): Promise<UnlistenFn> =>
      events.dockState.listen((event) => handler(decodeEvent(event.payload, decodeDockState))),
    onDockSnapshot: (handler: (snap: IpcResult<DockSnapshot>) => void): Promise<UnlistenFn> =>
      events.dockSnapshot.listen((event) => handler(decodeEvent(event.payload, decodeDockSnapshot))),
    onUpdateStatus: (handler: (status: IpcResult<UpdateSnapshot>) => void): Promise<UnlistenFn> =>
      events.updateStatus.listen((event) => handler(decodeEvent(event.payload, decodeUpdateSnapshot))),
    onGoogleStatusChanged: (handler: (status: IpcResult<GoogleStatusSnapshot>) => void): Promise<UnlistenFn> =>
      events.googleStatusChanged.listen((event) => handler(decodeEvent(event.payload, decodeGoogleStatusSnapshot))),
    onGoogleDataChanged: (handler: (data: IpcResult<GoogleDataSnapshot>) => void): Promise<UnlistenFn> =>
      events.googleDataChanged.listen((event) => handler(decodeEvent(event.payload, decodeGoogleDataSnapshot))),
    onWindowDisabled: (handler: (event: IpcResult<AuxWindowDisabled>) => void): Promise<UnlistenFn> =>
      events.shellWindowDisabled.listen((event) => handler(decodeEvent(event.payload, decodeAuxWindowDisabled))),
    onShellOpenSettings: (handler: (req: IpcResult<ShellOpenSettings>) => void): Promise<UnlistenFn> =>
      events.shellOpenSettings.listen((event) => handler(decodeEvent(event.payload, decodeShellOpenSettings))),
  },
} as const;
