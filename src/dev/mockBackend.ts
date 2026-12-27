// The mocked Tauri backend: answers commands from fixtures, simulates favorites/auto-add/pins/settings and
// records every call. Used by the Playwright specs (installed before the page scripts run) and by `pnpm dev`
// in a plain browser (src/dev/devMock.ts). `installMockBackend` must stay self-contained: Playwright sends its
// source text to the page, so it may not refer to anything outside its own body.
export interface MockPlanet {
  readonly id: string;
  readonly providerId?: string;
  readonly orbit: string;
  readonly title: string;
  readonly subtitle?: string | null;
  readonly weight?: number;
  readonly urgency?: 'none' | 'soon' | 'now';
  readonly badge?: string | number | null;
  readonly glyph?: string;
  readonly startsAt?: number | null;
  readonly endsAt?: number | null;
}

export interface MockCall {
  readonly cmd: string;
  readonly args: unknown;
}

export interface MockOptions {
  readonly planets: readonly MockPlanet[];
  readonly orbitApps?: {
    readonly favorites: readonly string[];
    readonly frequent: readonly string[];
    readonly newlyAdded?: readonly string[];
  };
  readonly onboardingCompleted?: boolean;
  readonly maxPlanets?: number;
  readonly autoAdd?: boolean;
  readonly islandEnabled?: boolean;
  readonly islandHotkey?: string;
  readonly islandTabs?: readonly ('workbench' | 'agenda' | 'search' | 'notes' | 'todo' | 'controls' | 'music' | 'widgets')[];
  readonly islandWorldClocks?: readonly string[];
  readonly islandActiveApp?: boolean;
  readonly islandWeekNumbers?: boolean;
  /** Synced lyrics switch (off by default) and the answer the lyrics command gives while it is on. */
  readonly lyricsEnabled?: boolean;
  readonly lyricsOffsetMs?: number;
  readonly lyrics?: unknown;
  /** The app the pill shows (when the setting is on). */
  readonly activeApp?: { readonly name: string; readonly iconKey: string | null } | null;
  /** What the Widgets tab reads. Absent: a plausible desktop with a battery. */
  readonly widgets?: {
    readonly available?: boolean;
    readonly battery?: { readonly percent: number | null; readonly charging: boolean; readonly onAc: boolean } | null;
  };
  /** The sessions the Music tab sees after it subscribes. Absent: no media session. */
  readonly media?: {
    readonly available?: boolean;
    readonly sessions: ReadonlyArray<{
      readonly id: string;
      readonly source: string;
      readonly title: string;
      readonly artist: string;
      readonly album?: string;
      readonly durationMs?: number | null;
      readonly positionMs?: number | null;
      readonly ratePermille?: number;
      readonly state: 'playing' | 'paused' | 'stopped' | 'other';
      readonly canPlayPause: boolean;
      readonly canNext: boolean;
      readonly canPrevious: boolean;
      readonly thumbnail: string | null;
    }>;
    readonly current: string | null;
  };
  /** What the Controls tab is offered. The mock never touches the machine; it only records the calls. */
  readonly controls?: {
    readonly power: 'available' | 'devBuild' | 'unsupported';
    readonly volume: { readonly level: number; readonly muted: boolean } | null;
    readonly launchers: boolean;
  };
  readonly notes?: ReadonlyArray<{ readonly id: string; readonly body: string; readonly createdAt: number; readonly updatedAt: number }>;
  readonly todos?: ReadonlyArray<{ readonly id: string; readonly text: string; readonly done: boolean; readonly createdAt: number; readonly source: 'local' | 'google'; readonly due?: string | null; readonly remindAt?: number | null; readonly notifiedAt?: number | null }>;
  /** Google Tasks lists and their rows, for the Tasks tab (UI-7b). */
  readonly googleTaskLists?: ReadonlyArray<{ readonly id: string; readonly title: string }>;
  readonly googleTaskRows?: ReadonlyArray<{ readonly id: string; readonly listId: string; readonly title: string; readonly notes?: string | null; readonly due?: string | null; readonly done?: boolean }>;
  /** Makes these Google Tasks commands fail with the given error (the first `times` calls, default all). */
  readonly googleTaskFail?: { readonly commands: readonly string[]; readonly code: string; readonly message: string; readonly times?: number };
  readonly dockEnabled?: boolean;
  readonly dockVisibility?: 'smart' | 'always' | 'autohide';
  readonly dockMagnification?: boolean;
  readonly dockShowRunning?: boolean;
  readonly dockShowBattery?: boolean;
  readonly updateChecks?: boolean;
  readonly dockHotkeys?: 'off' | 'ctrl-alt' | 'ctrl-alt-shift' | 'alt-shift';
  readonly dockPins?: readonly string[];
  readonly dockSnapshot?: {
    readonly items: ReadonlyArray<{
      readonly key: string;
      readonly planetId: string | null;
      readonly label: string;
      readonly iconKey: string | null;
      readonly pinned: boolean;
      readonly running: boolean;
      readonly active: boolean;
      readonly windows: ReadonlyArray<{
        readonly id: string;
        readonly title: string;
        readonly active: boolean;
        readonly minimized: boolean;
      }>;
    }>;
    readonly separatorIndex: number | null;
    readonly battery: { readonly percent: number; readonly charging: boolean } | null;
  };
  readonly theme?: 'system' | 'dark' | 'light';
  readonly motion?: 'system' | 'full' | 'reduced';
  readonly appImages?: 'auto' | 'icons' | 'planets';
  /** Capture helper: delays the `planets_list` answer by this many ms (loading state). */
  readonly planetsDelayMs?: number;
  /** Capture helper: makes `planets_list` fail with this message (error state). */
  readonly planetsError?: string;
  /** Overrides of the `shell_status` answer. */
  readonly shell?: Readonly<Record<string, unknown>>;
  /** Optional Google account status fixture (M9). */
  readonly googleStatus?: {
    readonly state: 'notConfigured' | 'disconnected' | 'connecting' | 'connected' | 'reauthNeeded' | 'error';
    readonly error?: string | null;
    readonly accountLabel?: string | null;
    readonly calendars?: ReadonlyArray<{ readonly id: string; readonly name: string; readonly color: string | null; readonly primary: boolean }>;
    readonly selectedCalendarIds?: readonly string[];
    readonly showDeclined?: boolean;
    readonly lastUpdatedMs?: number | null;
    readonly stale?: boolean;
    /** UI-7b: the user's "Allow editing tasks" switch and whether Google granted the Tasks write scope. */
    readonly taskEditing?: boolean;
    readonly tasksWriteGranted?: boolean;
    /** When false, turning editing on does not get the Tasks write scope (the user unticked it at Google). */
    readonly tasksWriteGrantable?: boolean;
  };
  /** Connections (UI-7a): saved Google client and calendar feeds. */
  readonly googleClient?: { readonly clientId: string | null; readonly hasSecret: boolean; readonly source: 'none' | 'saved' | 'developer' };
  readonly feeds?: ReadonlyArray<{
    readonly id: string;
    readonly name: string;
    readonly enabled?: boolean;
    readonly maskedUrl?: string;
    readonly lastUpdatedMs?: number | null;
    readonly lastError?: string | null;
    readonly eventCount?: number;
  }>;
  /** Optional Google Calendar events and Tasks data fixture (M9). */
  readonly googleData?: {
    readonly events: ReadonlyArray<{
      readonly id: string;
      readonly planetId: string;
      readonly calendarId: string;
      readonly calendarName: string;
      readonly title: string;
      readonly location: string | null;
      readonly allDay: boolean;
      readonly startDate: string | null;
      readonly endDate?: string | null;
      readonly startsAt: number | null;
      readonly endsAt: number | null;
      readonly declined: boolean;
      readonly joinable: boolean;
      readonly timeZoneUnknown?: boolean;
    }>;
    readonly tasks: ReadonlyArray<{
      readonly id: string;
      readonly planetId: string;
      readonly listId: string;
      readonly listTitle: string;
      readonly title: string;
      readonly due: string | null;
      readonly notes: string | null;
      readonly done: boolean;
      readonly openable: boolean;
    }>;
    readonly lastUpdatedMs?: number | null;
    readonly stale?: boolean;
  };
}

/** Subtitle names the orbit, so a test can tell which ring a focused planet is on. */
export const FIXTURE_PLANETS: readonly MockPlanet[] = [
  { id: 'apps:build', providerId: 'apps', orbit: 'favorites', title: 'Build', subtitle: 'favorites', urgency: 'now', badge: 1, glyph: 'rocket' },
  { id: 'apps:review', providerId: 'apps', orbit: 'favorites', title: 'Review', subtitle: 'favorites', glyph: 'info' },
  { id: 'apps:orbit', providerId: 'apps', orbit: 'favorites', title: 'Orbit OS', subtitle: 'favorites', weight: 0.9, glyph: 'orbit' },
  { id: 'apps:notes', providerId: 'apps', orbit: 'favorites', title: 'Notes', subtitle: 'favorites', weight: 0.4, glyph: 'palette' },
  { id: 'apps:site', providerId: 'apps', orbit: 'frequent', title: 'Website', subtitle: 'frequent', glyph: 'monitor' },
  { id: 'apps:term', providerId: 'apps', orbit: 'frequent', title: 'Terminal', subtitle: 'frequent', glyph: 'keyboard' },
  { id: 'apps:edit', providerId: 'apps', orbit: 'frequent', title: 'Editor', subtitle: 'frequent', glyph: 'settings' },
  { id: 'apps:plug', providerId: 'apps', orbit: 'frequent', title: 'Plugins', subtitle: 'frequent', badge: 'new', glyph: 'plug' },
];


export function installMockBackend(config: MockOptions): void {
    const calls: Array<{ cmd: string; args: unknown }> = [];
    const settings = {
      theme: config.theme ?? 'dark',
      motion: config.motion ?? 'system',
      appImages: config.appImages ?? 'auto',
      hotkey: 'Ctrl+Alt+Shift+Space',
      autostart: false,
      windowMode: 'auto',
      desktopMode: 'window',
      hideTaskbar: false,
      maxPlanets: config.maxPlanets ?? 24,
      autoAdd: config.autoAdd ?? true,
      islandEnabled: config.islandEnabled ?? true,
      islandHotkey: config.islandHotkey ?? 'Ctrl+Alt+Shift+I',
      islandTabs: config.islandTabs ? [...config.islandTabs] : ['workbench', 'agenda', 'search', 'notes', 'todo', 'controls', 'music', 'widgets'],
      islandWorldClocks: config.islandWorldClocks ? [...config.islandWorldClocks] : [],
      islandActiveApp: config.islandActiveApp ?? false,
      islandWeekNumbers: config.islandWeekNumbers ?? false,
      lyricsEnabled: config.lyricsEnabled ?? false,
      lyricsOffsetMs: config.lyricsOffsetMs ?? 0,
      dockEnabled: config.dockEnabled ?? true,
      dockVisibility: config.dockVisibility ?? 'smart',
      dockMagnification: config.dockMagnification ?? true,
      dockShowRunning: config.dockShowRunning ?? true,
      dockShowBattery: config.dockShowBattery ?? true,
      updateChecks: config.updateChecks ?? true,
      dockHotkeys: config.dockHotkeys ?? 'off',
      dockPins: config.dockPins ? [...config.dockPins] : [],
      onboardingCompleted: config.onboardingCompleted ?? true,
    };
    let controlsVolume: { level: number; muted: boolean } | null =
      config.controls === undefined ? { level: 40, muted: false } : config.controls.volume;
    let confirmToken: string | null = null;
    let exitToken: string | null = null;
    const dockState = {
      items: (config.dockSnapshot?.items ?? []).map((it) => ({
        ...it,
        windows: it.windows.map((w) => ({ ...w })),
      })),
      separatorIndex: config.dockSnapshot?.separatorIndex ?? null,
      battery: config.dockSnapshot?.battery ? { ...config.dockSnapshot.battery } : null,
    };
    const buildMockDockSnapshot = () => {
      const pinned = dockState.items.filter((i) => i.pinned);
      const unpinned = dockState.items.filter((i) => !i.pinned && i.running);
      const items = [...pinned, ...unpinned];
      const separatorIndex = pinned.length > 0 && unpinned.length > 0 ? pinned.length : null;
      return { items, separatorIndex, battery: dockState.battery };
    };
    const notesList = (config.notes ?? []).map((n) => ({ ...n }));
    const todosList = (config.todos ?? []).map((t) => ({ ...t, due: t.due ?? null, remindAt: t.remindAt ?? null, notifiedAt: t.notifiedAt ?? null }));
    const taskLists = (config.googleTaskLists ?? []).map((l) => ({ ...l }));
    const taskRows = (config.googleTaskRows ?? []).map((r) => ({
      id: r.id,
      listId: r.listId,
      title: r.title,
      notes: r.notes ?? null,
      due: r.due ?? null,
      done: r.done ?? false,
    }));
    let taskFailuresLeft = config.googleTaskFail?.times ?? Number.POSITIVE_INFINITY;
    const failTaskCommand = (cmd: string): void => {
      const fail = config.googleTaskFail;
      if (!fail || !fail.commands.includes(cmd) || taskFailuresLeft <= 0) return;
      taskFailuresLeft -= 1;
      throw { code: fail.code, message: fail.message };
    };
    const googleStatus = {
      state: config.googleStatus?.state ?? 'disconnected',
      error: config.googleStatus?.error ?? null,
      accountLabel: config.googleStatus?.accountLabel ?? (config.googleStatus?.state === 'connected' ? 'Connected' : null),
      calendars: (config.googleStatus?.calendars ?? []).map((c) => ({ ...c })),
      selectedCalendarIds: [...(config.googleStatus?.selectedCalendarIds ?? [])],
      showDeclined: config.googleStatus?.showDeclined ?? false,
      lastUpdatedMs: config.googleStatus?.lastUpdatedMs ?? null,
      stale: config.googleStatus?.stale ?? false,
      tasksWriteGranted: config.googleStatus?.tasksWriteGranted ?? false,
      taskEditing: config.googleStatus?.taskEditing ?? false,
    };
    const googleClient = {
      clientId: config.googleClient?.clientId ?? null,
      hasSecret: config.googleClient?.hasSecret ?? false,
      source: config.googleClient?.source ?? (googleStatus.state === 'notConfigured' ? 'none' : 'saved'),
    };
    const feedOf = (f: { id: string; name: string; enabled?: boolean; maskedUrl?: string; lastUpdatedMs?: number | null; lastError?: string | null; eventCount?: number }) => ({
      id: f.id,
      name: f.name,
      enabled: f.enabled ?? true,
      maskedUrl: f.maskedUrl ?? 'calendar.example.com/••••',
      lastUpdatedMs: f.lastUpdatedMs ?? null,
      lastError: f.lastError ?? null,
      eventCount: f.eventCount ?? 0,
      refreshing: false,
    });
    const feeds = (config.feeds ?? []).map(feedOf);
    const feedResult = (error: string | null) => ({ feeds: feeds.map((f) => ({ ...f })), error });
    const googleData = {
      events: (config.googleData?.events ?? []).map((e) => ({ ...e, endDate: e.endDate ?? null, timeZoneUnknown: e.timeZoneUnknown ?? false })),
      tasks: (config.googleData?.tasks ?? []).map((t) => ({ ...t })),
      lastUpdatedMs: config.googleData?.lastUpdatedMs ?? googleStatus.lastUpdatedMs,
      stale: config.googleData?.stale ?? googleStatus.stale,
    };
    let itemSeq = 1;
    const planets = config.planets.map((planet) => ({
      id: planet.id,
      providerId: planet.providerId ?? (planet.id.startsWith('apps:') ? 'apps' : 'fixture'),
      orbit: planet.orbit,
      title: planet.title,
      subtitle: planet.subtitle ?? null,
      icon: { kind: 'glyph', id: planet.glyph ?? 'orbit' },
      weight: planet.weight ?? 0.5,
      urgency: planet.urgency ?? 'none',
      badge: planet.badge ?? null,
      primaryAction: 'open',
      startsAt: planet.startsAt ?? null,
      endsAt: planet.endsAt ?? null,
    }));
    const pins = new Map<string, { planetId: string; orbit: string; slot: number | null; hidden: boolean }>();
    const favorites = new Set<string>(
      config.orbitApps
        ? config.orbitApps.favorites
        : planets.filter((p) => p.providerId === 'apps' && p.orbit !== 'frequent').map((p) => p.id),
    );
    const frequent = new Set<string>(
      config.orbitApps
        ? config.orbitApps.frequent
        : planets.filter((p) => p.providerId === 'apps' && p.orbit === 'frequent').map((p) => p.id),
    );
    const newlyAdded = new Set<string>(config.orbitApps?.newlyAdded ?? []);
    const launchCounts = new Map<string, number>();

    const callbacks = new Map<number, (payload: unknown) => void>();
    const listeners = new Map<string, Set<number>>();
    let nextCallback = 1;
    const snapshot = (): unknown => ({ schemaVersion: 1, values: { ...settings }, rejectedKeys: [] });

    const emitEvent = (eventName: string, payload: unknown): void => {
      const ids = listeners.get(eventName);
      if (!ids) return;
      for (const id of ids) callbacks.get(id)?.({ event: eventName, payload });
    };

    const computeOrbitApps = () => {
      const hidden = new Set([...pins.values()].filter((p) => p.hidden).map((p) => p.planetId));
      const appIds = new Set(planets.filter((p) => p.providerId === 'apps' && !hidden.has(p.id)).map((p) => p.id));
      const favList = [...favorites].filter((id) => appIds.has(id));
      const remaining = Math.max(0, settings.maxPlanets - favList.length);
      const freqList =
        settings.autoAdd && remaining > 0
          ? [...frequent].filter((id) => appIds.has(id) && !favorites.has(id)).slice(0, remaining)
          : [];
      const newList = freqList.filter((id) => newlyAdded.has(id));
      return { favorites: favList, frequent: freqList, newlyAdded: newList };
    };

    const handlers: Record<string, (args: Record<string, unknown>) => unknown> = {
      settings_get: () => snapshot(),
      settings_set: (args) => {
        const change = args['change'] as { key: string; value: unknown };
        (settings as Record<string, unknown>)[change.key] = change.value;
        if (change.key === 'maxPlanets' || change.key === 'autoAdd') {
          emitEvent('planets:changed', { providerIds: ['apps'] });
        }
        return snapshot();
      },
      planets_list: async () => {
        if (config.planetsDelayMs) await new Promise((resolve) => setTimeout(resolve, config.planetsDelayMs));
        if (config.planetsError) throw { code: 'internal', message: config.planetsError };
        const orbitApps = computeOrbitApps();
        const favSet = new Set(orbitApps.favorites);
        const freqSet = new Set(orbitApps.frequent);
        const mapped = planets.map((p) => ({
          ...p,
          orbit: favSet.has(p.id) ? 'favorites' : freqSet.has(p.id) ? 'frequent' : p.orbit,
        }));
        return { planets: mapped, pins: [...pins.values()], orbitApps };
      },
      planet_activate: (args) => {
        const planetId = args['planetId'] as string;
        const found = planets.find((p) => p.id === planetId);
        if (found?.providerId === 'apps') {
          const next = (launchCounts.get(planetId) ?? 0) + 1;
          launchCounts.set(planetId, next);
          if (settings.autoAdd && next >= 3 && !favorites.has(planetId) && !frequent.has(planetId)) {
            frequent.add(planetId);
            newlyAdded.add(planetId);
          }
          emitEvent('planets:changed', { providerIds: ['apps'] });
        }
        return { message: null, usageRecorded: true };
      },
      planet_favorite: (args) => {
        const planetId = args['planetId'] as string;
        favorites.add(planetId);
        frequent.delete(planetId);
        newlyAdded.delete(planetId);
        emitEvent('planets:changed', { providerIds: ['apps'] });
        return null;
      },
      planet_unfavorite: (args) => {
        const planetId = args['planetId'] as string;
        favorites.delete(planetId);
        emitEvent('planets:changed', { providerIds: ['apps'] });
        return null;
      },
      orbit_set_favorites: (args) => {
        const ids = args['planetIds'] as string[];
        favorites.clear();
        for (const id of ids) favorites.add(id);
        emitEvent('planets:changed', { providerIds: ['apps'] });
        return null;
      },
      orbit_reset_auto_apps: () => {
        frequent.clear();
        newlyAdded.clear();
        launchCounts.clear();
        emitEvent('planets:changed', { providerIds: ['apps'] });
        return null;
      },
      planet_mark_seen: (args) => {
        const planetId = args['planetId'] as string;
        newlyAdded.delete(planetId);
        return null;
      },
      planet_pin: (args) => {
        const planetId = args['planetId'] as string;
        const orbit = args['orbit'] as string;
        const slot = args['slot'] as number;
        const existing = pins.get(planetId);
        pins.set(planetId, { planetId, orbit, slot, hidden: existing?.hidden ?? false });
        return null;
      },
      planet_unpin: (args) => {
        const planetId = args['planetId'] as string;
        const existing = pins.get(planetId);
        if (existing?.hidden) pins.set(planetId, { ...existing, slot: null });
        else pins.delete(planetId);
        return null;
      },
      planet_hide: (args) => {
        const planetId = args['planetId'] as string;
        const orbit = args['orbit'] as string;
        const existing = pins.get(planetId);
        pins.set(planetId, { planetId, orbit, slot: existing?.slot ?? null, hidden: true });
        return null;
      },
      planet_unhide: (args) => {
        const planetId = args['planetId'] as string;
        const existing = pins.get(planetId);
        if (existing?.slot !== null && existing?.slot !== undefined) {
          pins.set(planetId, { ...existing, hidden: false });
        } else {
          pins.delete(planetId);
        }
        return null;
      },
      planets_hidden: () =>
        [...pins.values()]
          .filter((pin) => pin.hidden)
          .map((pin) => ({
            planetId: pin.planetId,
            orbit: pin.orbit,
            title: planets.find((p) => p.id === pin.planetId)?.title ?? pin.planetId,
          })),
      providers_status: () => [],
      providers_list: () => [],
      provider_set_enabled: () => [],
      provider_pick_folder: () => [],
      provider_pick_file: () => [],
      provider_remove_path: () => [],
      planet_actions: () => [{ id: 'open', title: 'Open' }],
      icon_get: () => [],
      shell_ready: () => null,
      shell_status: () => ({
        windowMode: 'floating',
        state: 'resting',
        visibility: 'visible',
        safeMode: null,
        autostart: 'off',
        hotkeyConflicts: [],
    startupNotice: null,
        ...config.shell,
      }),
      shell_open_overlay: () => null,
      shell_dismiss_overlay: () => null,
      update_status: () => ({ status: { kind: 'idle' }, currentVersion: '0.1.0', lastCheckedMs: null }),
      update_check: () => null,
      update_install: () => null,
      update_open_previous_release: () => null,
      autostart_disable: () => {
        settings.autostart = false;
        return snapshot();
      },
      layout_reset: () => {
        pins.clear();
        settings.windowMode = 'auto';
        settings.islandTabs = ['workbench', 'agenda', 'search', 'notes', 'todo', 'controls', 'music', 'widgets'];
        return snapshot();
      },
      island_expand: () => null,
      island_collapse: () => null,
      island_focus_input: () => null,
      controls_status: () => ({
        power: config.controls?.power ?? 'available',
        volume: controlsVolume,
        launchers: config.controls?.launchers ?? true,
      }),
      volume_set: (args) => {
        if (controlsVolume) controlsVolume = { ...controlsVolume, level: Number(args['level']) };
        return null;
      },
      volume_set_muted: (args) => {
        if (controlsVolume) controlsVolume = { ...controlsVolume, muted: args['muted'] === true };
        return null;
      },
      power_request: (args) => {
        const action = String(args['action']);
        if (action === 'lock' || action === 'sleep') return { kind: 'ran' };
        confirmToken = `mock-token-${itemSeq++}`;
        return { kind: 'needsConfirm', token: confirmToken };
      },
      power_confirm: (args) => {
        const ok = args['token'] === confirmToken;
        confirmToken = null;
        return ok ? { kind: 'ran' } : { kind: 'invalid' };
      },
      app_exit_request: () => {
        exitToken = `mock-exit-${itemSeq++}`;
        return { kind: 'needsConfirm', token: exitToken };
      },
      app_exit_confirm: (args) => {
        const ok = args['token'] === exitToken;
        exitToken = null;
        return ok ? { kind: 'exiting' } : { kind: 'invalid' };
      },
      power_cancel: () => {
        confirmToken = null;
        return null;
      },
      system_launch: () => null,
      active_app_get: () => config.activeApp ?? null,
      active_app_icon: () => [],
      widgets_sample: () => ({
        available: config.widgets?.available ?? true,
        cpuPercent: 12,
        memoryPercent: 64,
        memoryUsedMib: 10240,
        memoryTotalMib: 16384,
        diskFreeGib: 125,
        diskTotalGib: 475,
        uptimeSecs: 93_784,
        battery: config.widgets?.battery === undefined ? { percent: 81, charging: false, onAc: false } : config.widgets.battery,
      }),
      widgets_reset: () => null,
      media_subscribe: () => {
        const available = config.media?.available ?? true;
        if (available) {
          setTimeout(() => emitEvent('media:changed', { sessions: (config.media?.sessions ?? []).map((session) => ({ album: '', durationMs: null, positionMs: null, ratePermille: 1000, ...session })), current: config.media?.current ?? null }), 0);
        }
        return { available };
      },
      media_unsubscribe: () => null,
      media_command: () => null,
      lyrics_get_for_current: () => (settings.lyricsEnabled ? (config.lyrics ?? { kind: 'notFound' }) : { kind: 'disabled' }),
      lyrics_clear_cache: () => null,
      lyrics_open_source: () => null,
      shell_open_settings_lyrics: () => {
        emitEvent('shell:open_settings', { section: 'settings-lyrics' });
        return null;
      },
      notes_list: () => [...notesList].sort((a, b) => b.updatedAt - a.updatedAt),
      notes_create: (args) => {
        const body = String(args['body'] ?? '');
        const now = Date.now();
        const note = { id: `note-${itemSeq++}`, body, createdAt: now, updatedAt: now };
        notesList.unshift(note);
        emitEvent('notes:changed', null);
        return note;
      },
      notes_update: (args) => {
        const id = String(args['id'] ?? '');
        const body = String(args['body'] ?? '');
        const idx = notesList.findIndex((n) => n.id === id);
        if (idx < 0) return null;
        if (body.trim().length === 0) {
          notesList.splice(idx, 1);
          emitEvent('notes:changed', null);
          return null;
        }
        const existing = notesList[idx]!;
        const updated = { ...existing, body, updatedAt: Date.now() };
        notesList[idx] = updated;
        emitEvent('notes:changed', null);
        return updated;
      },
      notes_delete: (args) => {
        const id = String(args['id'] ?? '');
        const idx = notesList.findIndex((n) => n.id === id);
        if (idx >= 0) notesList.splice(idx, 1);
        emitEvent('notes:changed', null);
        return null;
      },
      todos_list: () => [...todosList].sort((a, b) => Number(a.done) - Number(b.done) || b.createdAt - a.createdAt),
      todos_create: (args) => {
        const text = String(args['text'] ?? '').trim();
        const due = typeof args['due'] === 'string' ? (args['due'] as string) : null;
        const remindAt = typeof args['remindAt'] === 'number' ? (args['remindAt'] as number) : null;
        if (remindAt !== null && remindAt <= Date.now()) throw { code: 'invalidInput', message: 'The reminder time is in the past.' };
        const item = { id: `todo-${itemSeq++}`, text, done: false, createdAt: Date.now(), source: 'local' as const, due, remindAt, notifiedAt: null as number | null };
        todosList.unshift(item);
        emitEvent('todos:changed', null);
        return item;
      },
      todos_set_reminder: (args) => {
        const item = todosList.find((t) => t.id === String(args['id'] ?? ''));
        if (!item) throw { code: 'notFound', message: 'Not found' };
        item.remindAt = typeof args['remindAt'] === 'number' ? (args['remindAt'] as number) : null;
        item.notifiedAt = null;
        emitEvent('todos:changed', null);
        return { ...item };
      },
      todos_snooze: (args) => {
        const item = todosList.find((t) => t.id === String(args['id'] ?? ''));
        if (!item) throw { code: 'notFound', message: 'Not found' };
        item.remindAt = Date.now() + 10 * 60_000;
        item.notifiedAt = null;
        item.done = false;
        emitEvent('todos:changed', null);
        return { ...item };
      },
      todos_update: (args) => {
        const id = String(args['id'] ?? '');
        const item = todosList.find((t) => t.id === id);
        if (!item) throw { code: 'notFound', message: 'Not found' };
        item.text = String(args['text'] ?? item.text).trim();
        item.due = typeof args['due'] === 'string' ? (args['due'] as string) : null;
        emitEvent('todos:changed', null);
        return { ...item };
      },
      todos_toggle: (args) => {
        const id = String(args['id'] ?? '');
        const done = Boolean(args['done']);
        const item = todosList.find((t) => t.id === id);
        if (!item) throw { code: 'notFound', message: 'Not found' };
        item.done = done;
        emitEvent('todos:changed', null);
        return { ...item };
      },
      todos_delete: (args) => {
        const id = String(args['id'] ?? '');
        const idx = todosList.findIndex((t) => t.id === id);
        if (idx >= 0) todosList.splice(idx, 1);
        emitEvent('todos:changed', null);
        return null;
      },
      todos_clear_completed: () => {
        let removed = 0;
        for (let i = todosList.length - 1; i >= 0; i -= 1) {
          if (todosList[i]?.done) {
            todosList.splice(i, 1);
            removed += 1;
          }
        }
        emitEvent('todos:changed', null);
        return removed;
      },
      dock_snapshot: () => buildMockDockSnapshot(),
      dock_focus_window: () => null,
      dock_close_window: (args) => {
        const wid = String(args['windowId'] ?? '');
        for (const item of dockState.items) {
          const idx = item.windows.findIndex((w) => w.id === wid);
          if (idx >= 0) {
            item.windows.splice(idx, 1);
            item.running = item.windows.length > 0;
            item.active = item.windows.some((w) => w.active);
            break;
          }
        }
        const snap = buildMockDockSnapshot();
        emitEvent('dock:snapshot', snap);
        return null;
      },
      dock_close_app: (args) => {
        const key = String(args['groupKey'] ?? '');
        const item = dockState.items.find((i) => i.key === key);
        const count = item?.windows.length ?? 0;
        if (item) {
          item.windows = [];
          item.running = false;
          item.active = false;
        }
        emitEvent('dock:snapshot', buildMockDockSnapshot());
        return count;
      },
      dock_launch: () => null,
      dock_pin: (args) => {
        const key = String(args['groupKey'] ?? '');
        const item = dockState.items.find((i) => i.key === key);
        if (item) item.pinned = true;
        const snap = buildMockDockSnapshot();
        emitEvent('dock:snapshot', snap);
        return snap;
      },
      dock_unpin: (args) => {
        const key = String(args['groupKey'] ?? '');
        const item = dockState.items.find((i) => i.key === key);
        if (item) item.pinned = false;
        const snap = buildMockDockSnapshot();
        emitEvent('dock:snapshot', snap);
        return snap;
      },
      dock_reorder: (args) => {
        const keys = (args['keys'] as string[]) ?? [];
        const byKey = new Map(dockState.items.map((i) => [i.key, i]));
        const reordered = keys.map((k) => byKey.get(k)).filter((v): v is NonNullable<typeof v> => Boolean(v));
        const rest = dockState.items.filter((i) => !keys.includes(i.key));
        dockState.items = [...reordered, ...rest];
        const snap = buildMockDockSnapshot();
        emitEvent('dock:snapshot', snap);
        return snap;
      },
      dock_set_interaction: () => null,
      dock_focus_input: () => null,
      dock_blur_input: () => null,
      google_client_info: () => ({ ...googleClient }),
      google_client_save: (args: unknown) => {
        const a = args as { clientId: string; clientSecret: string };
        googleClient.clientId = a.clientId;
        googleClient.hasSecret = a.clientSecret.length > 0;
        googleClient.source = 'saved';
        if (googleStatus.state === 'notConfigured') googleStatus.state = 'disconnected';
        return { ...googleStatus };
      },
      google_client_remove: () => {
        googleClient.clientId = null;
        googleClient.hasSecret = false;
        googleClient.source = 'none';
        googleStatus.state = 'notConfigured';
        return { ...googleStatus };
      },
      google_console_open: () => null,
      feeds_list: () => feedResult(null),
      feed_add: (args: unknown) => {
        const a = args as { name: string; url: string };
        if (!a.url.startsWith('https://') && !a.url.startsWith('webcal://')) return feedResult('notHttps');
        if (feeds.length >= 5) return feedResult('limitReached');
        feeds.push(feedOf({ id: `feed-${feeds.length + 1}`, name: a.name }));
        return feedResult(null);
      },
      feed_rename: (args: unknown) => {
        const a = args as { id: string; name: string };
        const feed = feeds.find((f) => f.id === a.id);
        if (feed) feed.name = a.name;
        return feedResult(null);
      },
      feed_set_enabled: (args: unknown) => {
        const a = args as { id: string; enabled: boolean };
        const feed = feeds.find((f) => f.id === a.id);
        if (feed) feed.enabled = a.enabled;
        return feedResult(null);
      },
      feed_remove: (args: unknown) => {
        const a = args as { id: string };
        const index = feeds.findIndex((f) => f.id === a.id);
        if (index >= 0) feeds.splice(index, 1);
        return feedResult(null);
      },
      feed_retry: (args: unknown) => {
        const a = args as { id: string };
        const feed = feeds.find((f) => f.id === a.id);
        if (feed) feed.lastError = null;
        return feedResult(null);
      },
      connections_remove_all: () => {
        feeds.length = 0;
        googleClient.clientId = null;
        googleClient.hasSecret = false;
        googleClient.source = 'none';
        googleStatus.state = 'notConfigured';
        return { failed: 0 };
      },
      google_status: () => ({ ...googleStatus }),
      google_data: () => ({ ...googleData }),
      google_connect_start: () => {
        if (googleStatus.state === 'notConfigured') {
          throw { code: 'permissionDenied', message: 'Not configured' };
        }
        googleStatus.state = 'connecting';
        googleStatus.error = null;
        emitEvent('google_status_changed', { ...googleStatus });
        return { ...googleStatus };
      },
      google_connect_cancel: () => {
        googleStatus.state = 'disconnected';
        googleStatus.error = null;
        emitEvent('google_status_changed', { ...googleStatus });
        return { ...googleStatus };
      },
      google_disconnect: () => {
        googleStatus.state = 'disconnected';
        googleStatus.error = null;
        googleStatus.accountLabel = null;
        googleStatus.calendars = [];
        googleStatus.selectedCalendarIds = [];
        googleStatus.showDeclined = false;
        googleStatus.taskEditing = false;
        googleStatus.tasksWriteGranted = false;
        googleStatus.lastUpdatedMs = null;
        googleStatus.stale = false;
        googleData.events = [];
        googleData.tasks = [];
        googleData.lastUpdatedMs = null;
        googleData.stale = false;
        emitEvent('google_status_changed', { ...googleStatus });
        emitEvent('google_data_changed', { ...googleData });
        return { ...googleStatus };
      },
      google_refresh_now: () => {
        if (googleStatus.state === 'connected') {
          const now = Date.now();
          googleStatus.lastUpdatedMs = now;
          googleStatus.stale = false;
          googleData.lastUpdatedMs = now;
          googleData.stale = false;
          emitEvent('google_status_changed', { ...googleStatus });
          emitEvent('google_data_changed', { ...googleData });
        }
        return { ...googleStatus };
      },
      google_set_task_editing: (args) => {
        googleStatus.taskEditing = Boolean(args['enabled']);
        googleStatus.tasksWriteGranted = googleStatus.taskEditing && (config.googleStatus?.tasksWriteGrantable ?? true);
        emitEvent('google_status_changed', { ...googleStatus });
        return { ...googleStatus };
      },
      google_task_lists: () => {
        failTaskCommand('google_task_lists');
        return taskLists.map((l) => ({ ...l }));
      },
      google_tasks_list: (args) => {
        failTaskCommand('google_tasks_list');
        const listId = String(args['listId'] ?? '');
        const showCompleted = Boolean(args['showCompleted']);
        return taskRows.filter((r) => r.listId === listId && (showCompleted || !r.done)).map((r) => ({ ...r }));
      },
      google_task_create: (args) => {
        failTaskCommand('google_task_create');
        const row = {
          id: `gt-${itemSeq++}`,
          listId: String(args['listId'] ?? ''),
          title: String(args['title'] ?? '').trim(),
          notes: typeof args['notes'] === 'string' ? (args['notes'] as string) : null,
          due: typeof args['due'] === 'string' ? `${args['due'] as string}T00:00:00.000Z` : null,
          done: false,
        };
        taskRows.push(row);
        return { ...row };
      },
      google_task_update: (args) => {
        failTaskCommand('google_task_update');
        const row = taskRows.find((r) => r.id === String(args['taskId'] ?? ''));
        if (!row) throw { code: 'notFound', message: 'Not found' };
        row.title = String(args['title'] ?? row.title).trim();
        row.due = typeof args['due'] === 'string' ? `${args['due'] as string}T00:00:00.000Z` : null;
        return { ...row };
      },
      google_task_set_done: (args) => {
        failTaskCommand('google_task_set_done');
        const row = taskRows.find((r) => r.id === String(args['taskId'] ?? ''));
        if (!row) throw { code: 'notFound', message: 'Not found' };
        row.done = Boolean(args['done']);
        return { ...row };
      },
      google_task_delete: (args) => {
        failTaskCommand('google_task_delete');
        const idx = taskRows.findIndex((r) => r.id === String(args['taskId'] ?? ''));
        if (idx >= 0) taskRows.splice(idx, 1);
        return null;
      },
      google_set_calendars: (args) => {
        googleStatus.selectedCalendarIds = [...((args['calendarIds'] as string[]) ?? [])];
        googleStatus.showDeclined = Boolean(args['showDeclined']);
        emitEvent('google_status_changed', { ...googleStatus });
        return { ...googleStatus };
      },
      diag_report: () => false,
      shell_open_settings_accounts: () => {
        emitEvent('shell:open_settings', { section: 'settings-accounts' });
        return null;
      },
      'plugin:event|listen': (args) => {
        const eventName = args['event'] as string;
        const handlerId = args['handler'] as number;
        const set = listeners.get(eventName) ?? new Set<number>();
        set.add(handlerId);
        listeners.set(eventName, set);
        return handlerId;
      },
      'plugin:event|unlisten': () => null,
    };

    const target = window as unknown as Record<string, unknown>;
    target['__ORBIT_MOCK_CALLS__'] = calls;
    target['__TAURI_EVENT_PLUGIN_INTERNALS__'] = { unregisterListener: (): void => undefined };
    target['__TAURI_INTERNALS__'] = {
      invoke: async (cmd: string, args: Record<string, unknown> = {}): Promise<unknown> => {
        calls.push({ cmd, args });
        const handler = handlers[cmd];
        if (handler === undefined) throw `unknown command ${cmd}`;
        return handler(args);
      },
      transformCallback: (callback: (payload: unknown) => void): number => {
        const id = nextCallback++;
        callbacks.set(id, callback);
        return id;
      },
      unregisterCallback: (id: number): void => {
        callbacks.delete(id);
      },
      runCallback: (id: number, data: unknown): void => callbacks.get(id)?.(data),
      callbacks,
    };
}
