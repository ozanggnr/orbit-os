// Runtime checks for everything that arrives over IPC. Each decoder is typed by the generated wire
// types, so a changed Rust field breaks the build here before it can be missed at runtime.
// `X_Serialize` is the shape that Rust sends, where an empty field is always null, never absent.
import { PIN_SLOT_COUNT } from './generated';
import type {
  ActivationResult_Serialize as ActivationResult,
  ActiveApp_Serialize as ActiveApp,
  AutostartStatus,
  ControlsStatus_Serialize as ControlsStatus,
  DegradedReason,
  DockAppGroup,
  DockBatteryInfo,
  DockHotkeyModifier,
  DockSnapshot,
  DockStatePayload,
  DockVisibility,
  DockVisualState,
  DockWindowEntry,
  GoogleAccountState,
  ClientSource,
  FeedErrorKind,
  FeedInfo_Serialize as FeedInfo,
  FeedResult_Serialize as FeedResult,
  GoogleCalendarInfo,
  GoogleClientInfo_Serialize as GoogleClientInfo,
  RemoveAllResult,
  GoogleDataSnapshot,
  GoogleErrorKind,
  GoogleEventItem,
  GoogleStatusSnapshot,
  GoogleTaskItem,
  GoogleTaskList,
  GoogleTaskRow_Serialize as GoogleTaskRow,
  HiddenPlanet,
  IconRef,
  IpcError,
  IpcErrorCode,
  IslandPresence,
  IslandStatePayload,
  IslandTabId,
  IslandVisualState,
  Motion,
  AppImageMode,
  LyricLine,
  LyricsResult,
  MediaSession_Serialize as MediaSession,
  MediaSnapshot_Serialize as MediaSnapshot,
  MediaStatus,
  Note,
  OrbitAppsInfo,
  PlaybackState,
  PowerOutcome,
  PowerSupport,
  VolumeState,
  PathKind,
  PlanetAction,
  PlanetPin_Serialize as PlanetPin,
  PlanetSpec_Serialize as PlanetSpec,
  PlanetsChanged,
  PlanetsSnapshot_Serialize as PlanetsSnapshot,
  ProviderSettings,
  ProviderStatus,
  ProviderStatusEntry,
  AuxWindowDisabled,
  SafeModeReason,
  StartupNotice,
  Settings,
  SettingsSnapshot,
  ShellOpenSettings,
  ShellState,
  ShellStatus_Serialize as ShellStatus,
  Theme,
  TodoItem,
  UpdateSnapshot_Serialize as UpdateSnapshot,
  WidgetBattery_Serialize as WidgetBattery,
  WidgetStats_Serialize as WidgetStats,
  UpdateStatus_Serialize as UpdateStatus,
  TodoSource,
  Urgency,
  Visibility,
  WindowMode,
  WindowModeChoice,
  DesktopChoice,
  ExitOutcome,
} from './generated';

/** Returns the value with its type proven, or throws a DecodeError that names the path. */
export type Decoder<T> = (value: unknown, path?: string) => T;

/** The message holds the path and the expected type, never the received value. */
export class DecodeError extends Error {
  constructor(path: string, expected: string) {
    super(`Invalid IPC data at ${path}: expected ${expected}`);
    this.name = 'DecodeError';
  }
}

const ROOT_PATH = '$';

function primitive<T>(expected: string, isValid: (value: unknown) => value is T): Decoder<T> {
  return (value, path = ROOT_PATH) => {
    if (!isValid(value)) throw new DecodeError(path, expected);
    return value;
  };
}

const text = primitive('a string', (value): value is string => typeof value === 'string');
const flag = primitive('a boolean', (value): value is boolean => typeof value === 'boolean');
const count = primitive(
  'a non-negative integer',
  (value): value is number => Number.isInteger(value) && (value as number) >= 0,
);
const unitInterval = primitive(
  'a number from 0 to 1',
  (value): value is number => typeof value === 'number' && value >= 0 && value <= 1,
);
const timestamp = primitive(
  'a non-negative finite number',
  (value): value is number => typeof value === 'number' && Number.isFinite(value) && value >= 0,
);
const pinSlot = primitive(
  'a slot number',
  (value): value is number => Number.isInteger(value) && (value as number) >= 0 && (value as number) < PIN_SLOT_COUNT,
);
const lyricsOffset = primitive(
  'a multiple of 250 from -2000 to 2000',
  (value): value is number =>
    Number.isInteger(value) && Math.abs(value as number) <= 2000 && (value as number) % 250 === 0,
);
const maxPlanetsCount = primitive(
  'an integer from 8 to 40',
  (value): value is number => Number.isInteger(value) && (value as number) >= 8 && (value as number) <= 40,
);
const badge = primitive(
  'a string or a number',
  (value): value is string | number => typeof value === 'string' || typeof value === 'number',
);

/** The record lists every member of T, so a new Rust enum variant breaks the build. */
function oneOf<T extends string>(members: Readonly<Record<T, true>>): Decoder<T> {
  return primitive(
    `one of ${Object.keys(members).join(', ')}`,
    (value): value is T => typeof value === 'string' && Object.hasOwn(members, value),
  );
}

function nullable<T>(decode: Decoder<T>): Decoder<T | null> {
  return (value, path = ROOT_PATH) => (value === null ? null : decode(value, path));
}

function list<T>(decode: Decoder<T>): Decoder<T[]> {
  return (value, path = ROOT_PATH) => {
    if (!Array.isArray(value)) throw new DecodeError(path, 'a list');
    return value.map((item: unknown, index) => decode(item, `${path}[${index}]`));
  };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** Requires every field of T in the table, and rejects unknown fields at runtime. */
function object<T extends object>(fields: { readonly [K in keyof T]-?: Decoder<T[K]> }): Decoder<T> {
  return (value, path = ROOT_PATH) => {
    if (!isRecord(value)) throw new DecodeError(path, 'an object');
    const unknownField = Object.keys(value).find((key) => !Object.hasOwn(fields, key));
    if (unknownField !== undefined) throw new DecodeError(`${path}.${unknownField}`, 'no such field');
    const entries = (Object.keys(fields) as (keyof T & string)[]).map(
      (key) => [key, fields[key](value[key], `${path}.${key}`)] as const,
    );
    return Object.fromEntries(entries) as T;
  };
}

const iconRef: Decoder<IconRef> = object<{ kind: IconRef['kind']; id: string }>({
  kind: oneOf<IconRef['kind']>({ app: true, glyph: true, image: true }),
  id: text,
});

export const decodePlanetSpec = object<PlanetSpec>({
  id: text,
  providerId: text,
  orbit: text,
  title: text,
  subtitle: nullable(text),
  icon: iconRef,
  weight: unitInterval,
  urgency: oneOf<Urgency>({ none: true, soon: true, now: true }),
  badge: nullable(badge),
  primaryAction: text,
  startsAt: nullable(timestamp),
  endsAt: nullable(timestamp),
});

export const decodePlanetPin = object<PlanetPin>({
  planetId: text,
  orbit: text,
  slot: nullable(pinSlot),
  hidden: flag,
});

export const decodeOrbitAppsInfo = object<OrbitAppsInfo>({
  favorites: list(text),
  frequent: list(text),
  newlyAdded: list(text),
});

export const decodePlanetsSnapshot = object<PlanetsSnapshot>({
  planets: list(decodePlanetSpec),
  pins: list(decodePlanetPin),
  orbitApps: decodeOrbitAppsInfo,
});

export const decodeActivationResult = object<ActivationResult>({
  message: nullable(text),
  usageRecorded: flag,
});

export const decodeSettingsSnapshot = object<SettingsSnapshot>({
  schemaVersion: count,
  values: object<Settings>({
    theme: oneOf<Theme>({ system: true, light: true, dark: true }),
    motion: oneOf<Motion>({ system: true, full: true, reduced: true }),
    appImages: oneOf<AppImageMode>({ auto: true, icons: true, planets: true }),
    hotkey: text,
    autostart: flag,
    windowMode: oneOf<WindowModeChoice>({
      auto: true,
      'desktop-bottom': true,
      'desktop-workerw': true,
      floating: true,
    }),
    desktopMode: oneOf<DesktopChoice>({ unset: true, desktop: true, window: true }),
    hideTaskbar: flag,
    maxPlanets: maxPlanetsCount,
    autoAdd: flag,
    islandEnabled: flag,
    islandHotkey: text,
    islandTabs: list(
      oneOf<IslandTabId>({
        workbench: true,
        agenda: true,
        search: true,
        notes: true,
        todo: true,
        controls: true,
        music: true,
        widgets: true,
      }),
    ),
    islandWorldClocks: list(text),
    islandActiveApp: flag,
    islandWeekNumbers: flag,
    lyricsEnabled: flag,
    lyricsOffsetMs: lyricsOffset,
    dockEnabled: flag,
    dockVisibility: oneOf<DockVisibility>({ smart: true, always: true, autohide: true }),
    dockMagnification: flag,
    dockShowRunning: flag,
    dockShowBattery: flag,
    updateChecks: flag,
    dockHotkeys: oneOf<DockHotkeyModifier>({
      off: true,
      'ctrl-alt': true,
      'ctrl-alt-shift': true,
      'alt-shift': true,
    }),
    dockPins: list(text),
    onboardingCompleted: flag,
  }),
  rejectedKeys: list(text),
});

const state = oneOf<ProviderStatus['state']>({ ready: true, needsAuth: true, degraded: true, disabled: true });
const degradedReason = oneOf<DegradedReason>({
  permissionDenied: true,
  unavailable: true,
  invalidData: true,
  crashed: true,
  cacheFailed: true,
  timeout: true,
  stale: true,
});

const providerStatus: Decoder<ProviderStatus> = (value, path = ROOT_PATH) => {
  if (!isRecord(value)) throw new DecodeError(path, 'an object');
  const decoded = state(value.state, `${path}.state`);
  return decoded === 'degraded'
    ? { state: decoded, reason: degradedReason(value.reason, `${path}.reason`) }
    : { state: decoded };
};

export const decodeProviderStatusEntry = object<ProviderStatusEntry>({
  providerId: text,
  name: text,
  status: providerStatus,
});

export const decodeProviderStatuses = list(decodeProviderStatusEntry);

export const decodePlanetsChanged = object<PlanetsChanged>({ providerIds: list(text) });

export const decodeShellStatus = object<ShellStatus>({
  windowMode: oneOf<WindowMode>({ 'desktop-bottom': true, 'desktop-workerw': true, floating: true }),
  state: oneOf<ShellState>({ resting: true, overlay: true, hidden: true }),
  visibility: oneOf<Visibility>({
    visible: true,
    hidden: true,
    minimized: true,
    locked: true,
    fullscreenApp: true,
    covered: true,
  }),
  safeMode: nullable(
    oneOf<SafeModeReason>({
      flag: true,
      shiftKey: true,
      hotkey: true,
      tray: true,
      crashLoop: true,
      databaseFailed: true,
      databaseTooNew: true,
    }),
  ),
  autostart: oneOf<AutostartStatus>({ unavailable: true, off: true, on: true, failed: true }),
  hotkeyConflicts: list(text),
  startupNotice: nullable(oneOf<StartupNotice>({ databaseRecovered: true })),
});

export const decodeIpcError = object<IpcError>({
  code: oneOf<IpcErrorCode>({
    invalidInput: true,
    notFound: true,
    permissionDenied: true,
    needsAuth: true,
    providerFailed: true,
    storage: true,
    timeout: true,
    needsScope: true,
    rateLimited: true,
  }),
  message: text,
});

export const decodePlanetActions = list(object<PlanetAction>({ id: text, title: text }));

const byte = primitive(
  'a byte',
  (value): value is number => Number.isInteger(value) && (value as number) >= 0 && (value as number) <= 255,
);
const bytes = list(byte);

export const decodeIconBytes: Decoder<Uint8Array<ArrayBuffer>> = (value, path = ROOT_PATH) =>
  new Uint8Array(bytes(value, path));

export const decodeProviderSettings = list(
  object<ProviderSettings>({
    id: text,
    name: text,
    enabled: flag,
    pathKind: oneOf<PathKind>({ none: true, folders: true, jsonFile: true }),
    paths: list(text),
  }),
);

export const decodeHiddenPlanets = list(
  object<HiddenPlanet>({
    planetId: text,
    orbit: text,
    title: text,
  }),
);

export const decodeIslandState = object<IslandStatePayload>({
  presence: oneOf<IslandPresence>({ hidden: true, thin: true, normal: true }),
  state: oneOf<IslandVisualState>({
    hidden: true,
    thin: true,
    idle: true,
    collapsed: true,
    expanded: true,
  }),
  expanded: flag,
  inputFocused: flag,
});

export const decodeNote = object<Note>({
  id: text,
  body: text,
  createdAt: timestamp,
  updatedAt: timestamp,
});

export const decodeNotes = list(decodeNote);
export const decodeOptionalNote = nullable(decodeNote);

export const decodeTodoItem = object<TodoItem>({
  id: text,
  text: text,
  done: flag,
  createdAt: timestamp,
  source: oneOf<TodoSource>({ local: true, google: true }),
  due: nullable(text),
  remindAt: nullable(timestamp),
  notifiedAt: nullable(timestamp),
});

export const decodeTodos = list(decodeTodoItem);
const decodeVolume = object<VolumeState>({ level: count, muted: flag });

export const decodeControlsStatus = object<ControlsStatus>({
  power: oneOf<PowerSupport>({ available: true, devBuild: true, unsupported: true }),
  volume: nullable(decodeVolume),
  launchers: flag,
});

const POWER_KINDS = ['ran', 'rateLimited', 'expired', 'invalid', 'unavailable', 'failed'] as const;

/** `PowerOutcome` is a tagged union; the token of `needsConfirm` is opaque and never shown. */
export const decodePowerOutcome: Decoder<PowerOutcome> = (value, path = ROOT_PATH) => {
  if (!isRecord(value)) throw new DecodeError(path, 'an object');
  const kind = value['kind'];
  if (kind === 'needsConfirm') return { kind, token: text(value['token'], `${path}.token`) };
  const plain = POWER_KINDS.find((candidate) => candidate === kind);
  if (plain === undefined) throw new DecodeError(`${path}.kind`, 'a known outcome');
  return { kind: plain };
};

const EXIT_KINDS = ['exiting', 'rateLimited', 'expired', 'invalid'] as const;

/** `ExitOutcome` (ADR-0039) is a tagged union; the token of `needsConfirm` is opaque and never shown. */
export const decodeExitOutcome: Decoder<ExitOutcome> = (value, path = ROOT_PATH) => {
  if (!isRecord(value)) throw new DecodeError(path, 'an object');
  const kind = value['kind'];
  if (kind === 'needsConfirm') return { kind, token: text(value['token'], `${path}.token`) };
  const plain = EXIT_KINDS.find((candidate) => candidate === kind);
  if (plain === undefined) throw new DecodeError(`${path}.kind`, 'a known outcome');
  return { kind: plain };
};

const decodeMediaSession = object<MediaSession>({
  id: text,
  source: text,
  title: text,
  artist: text,
  album: text,
  durationMs: nullable(count),
  positionMs: nullable(count),
  ratePermille: count,
  state: oneOf<PlaybackState>({ playing: true, paused: true, stopped: true, other: true }),
  canPlayPause: flag,
  canNext: flag,
  canPrevious: flag,
  thumbnail: nullable(text),
});

const decodeLyricLine = object<LyricLine>({ timeMs: count, text });

const LYRICS_PLAIN_KINDS = ['instrumental', 'notFound', 'offline', 'disabled', 'superseded'] as const;

/** `LyricsResult` (ADR-0040) is a tagged union. The lyrics text is kept in memory by the caller and never logged. */
export const decodeLyricsResult: Decoder<LyricsResult> = (value, path = ROOT_PATH) => {
  if (!isRecord(value)) throw new DecodeError(path, 'an object');
  const kind = value['kind'];
  if (kind === 'synced') return { kind, lines: list(decodeLyricLine)(value['lines'], `${path}.lines`) };
  if (kind === 'plain') return { kind, text: text(value['text'], `${path}.text`) };
  const plain = LYRICS_PLAIN_KINDS.find((candidate) => candidate === kind);
  if (plain === undefined) throw new DecodeError(`${path}.kind`, 'a known lyrics result');
  return { kind: plain };
};

export const decodeMediaSnapshot = object<MediaSnapshot>({
  sessions: list(decodeMediaSession),
  current: nullable(text),
});

export const decodeActiveApp = nullable(object<ActiveApp>({ name: text, iconKey: nullable(text) }));

export const decodeMediaStatus = object<MediaStatus>({ available: flag });

const percentOrNull = nullable(count);

export const decodeWidgetStats = object<WidgetStats>({
  available: flag,
  cpuPercent: percentOrNull,
  memoryPercent: count,
  memoryUsedMib: count,
  memoryTotalMib: count,
  diskFreeGib: count,
  diskTotalGib: count,
  uptimeSecs: count,
  battery: nullable(object<WidgetBattery>({ percent: percentOrNull, charging: flag, onAc: flag })),
});

export const decodeCount = count;
export const decodeFlag = flag;

export const decodeDockState = object<DockStatePayload>({
  state: oneOf<DockVisualState>({ hidden: true, thin: true, visible: true }),
  inputFocused: flag,
  workAreaWidthDip: count,
});

const decodeDockBattery = object<DockBatteryInfo>({
  percent: count,
  charging: flag,
});

const decodeDockWindow = object<DockWindowEntry>({
  id: text,
  title: text,
  active: flag,
  minimized: flag,
});

const decodeDockAppGroup = object<DockAppGroup>({
  key: text,
  planetId: nullable(text),
  label: text,
  iconKey: nullable(text),
  pinned: flag,
  running: flag,
  active: flag,
  windows: list(decodeDockWindow),
});

export const decodeDockSnapshot = object<DockSnapshot>({
  items: list(decodeDockAppGroup),
  separatorIndex: nullable(count),
  battery: nullable(decodeDockBattery),
});

const googleAccountState = oneOf<GoogleAccountState>({
  notConfigured: true,
  disconnected: true,
  connecting: true,
  connected: true,
  reauthNeeded: true,
  error: true,
});

const googleErrorKind = oneOf<GoogleErrorKind>({
  accessDenied: true,
  timeout: true,
  portInUse: true,
  network: true,
  server: true,
  rateLimited: true,
  invalidGrant: true,
  browserFailed: true,
  cancelled: true,
  keychainUnavailable: true,
  keychainCleanupFailed: true,
  invalidResponse: true,
  invalidClient: true,
  apiNotEnabledCalendar: true,
  apiNotEnabledTasks: true,
});

const decodeGoogleCalendarInfo = object<GoogleCalendarInfo>({
  id: text,
  name: text,
  color: nullable(text),
  primary: flag,
});

const decodeGoogleEventItem = object<GoogleEventItem>({
  id: text,
  planetId: text,
  calendarId: text,
  calendarName: text,
  title: text,
  location: nullable(text),
  allDay: flag,
  startDate: nullable(text),
  endDate: nullable(text),
  startsAt: nullable(timestamp),
  endsAt: nullable(timestamp),
  declined: flag,
  joinable: flag,
  timeZoneUnknown: flag,
});

const decodeGoogleTaskList = object<GoogleTaskList>({ id: text, title: text });
export const decodeGoogleTaskLists = list(decodeGoogleTaskList);

export const decodeGoogleTaskRow = object<GoogleTaskRow>({
  id: text,
  listId: text,
  title: text,
  notes: nullable(text),
  due: nullable(text),
  done: flag,
});
export const decodeGoogleTaskRows = list(decodeGoogleTaskRow);

const decodeGoogleTaskItem = object<GoogleTaskItem>({
  id: text,
  planetId: text,
  listId: text,
  listTitle: text,
  title: text,
  due: nullable(text),
  notes: nullable(text),
  done: flag,
  openable: flag,
});

const updateVersion = object<{ kind: string; version: string }>({ kind: text, version: text });
const updateKindOnly = object<{ kind: string }>({ kind: text });
const updateBlocked = object<{ kind: string; version: string; previousUrl: string | null }>({
  kind: text,
  version: text,
  previousUrl: nullable(text),
});

/** A tagged union: the kind decides which fields are required. */
const updateStatus: Decoder<UpdateStatus> = (value, path = ROOT_PATH) => {
  if (!isRecord(value)) throw new DecodeError(path, 'an object');
  switch (value['kind']) {
    case 'idle':
    case 'checking':
    case 'upToDate':
    case 'offline':
    case 'failed':
      return updateKindOnly(value, path) as UpdateStatus;
    case 'downloading':
    case 'ready':
    case 'manualOnly':
      return updateVersion(value, path) as UpdateStatus;
    case 'blocked':
      return updateBlocked(value, path) as UpdateStatus;
    default:
      throw new DecodeError(`${path}.kind`, 'a known update status');
  }
};

export const decodeUpdateSnapshot = object<UpdateSnapshot>({
  status: updateStatus,
  currentVersion: text,
  lastCheckedMs: nullable(timestamp),
});

export const decodeGoogleStatusSnapshot = object<GoogleStatusSnapshot>({
  state: googleAccountState,
  error: nullable(googleErrorKind),
  accountLabel: nullable(text),
  calendars: list(decodeGoogleCalendarInfo),
  selectedCalendarIds: list(text),
  showDeclined: flag,
  lastUpdatedMs: nullable(timestamp),
  stale: flag,
  tasksWriteGranted: flag,
  taskEditing: flag,
});

export const decodeGoogleDataSnapshot = object<GoogleDataSnapshot>({
  events: list(decodeGoogleEventItem),
  tasks: list(decodeGoogleTaskItem),
  lastUpdatedMs: nullable(timestamp),
  stale: flag,
});

export const decodeGoogleClientInfo = object<GoogleClientInfo>({
  clientId: nullable(text),
  hasSecret: flag,
  source: oneOf<ClientSource>({ none: true, saved: true, developer: true }),
});

const feedErrorKind = oneOf<FeedErrorKind>({
  invalidUrl: true,
  notHttps: true,
  credentialsInUrl: true,
  notPublic: true,
  unsupportedPort: true,
  network: true,
  timeout: true,
  tooLarge: true,
  tooManyRedirects: true,
  notFound: true,
  denied: true,
  badResponse: true,
  notCalendar: true,
  credentialMissing: true,
  noSecureStorage: true,
  storage: true,
  limitReached: true,
  rateLimited: true,
  invalidName: true,
});

const decodeFeedInfo = object<FeedInfo>({
  id: text,
  name: text,
  enabled: flag,
  maskedUrl: text,
  lastUpdatedMs: nullable(timestamp),
  lastError: nullable(feedErrorKind),
  eventCount: count,
  refreshing: flag,
});

export const decodeFeedResult = object<FeedResult>({
  feeds: list(decodeFeedInfo),
  error: nullable(feedErrorKind),
});

export const decodeRemoveAllResult = object<RemoveAllResult>({
  failed: count,
});

export const decodeShellOpenSettings = object<ShellOpenSettings>({
  section: text,
});

export const decodeAuxWindowDisabled = object<AuxWindowDisabled>({
  window: oneOf<'island' | 'dock'>({ island: true, dock: true }),
});
