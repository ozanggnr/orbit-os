import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import fixture from '../../tests/fixtures/ipc/planets-snapshot.json';
import { ipc } from './client';

const SETTINGS = {
  schemaVersion: 1,
  values: {
    theme: 'dark',
    motion: 'system',
    hotkey: 'Ctrl+Alt+Space',
    autostart: false,
    windowMode: 'auto',
    desktopMode: 'unset',
    hideTaskbar: false,
    maxPlanets: 24,
    autoAdd: true,
    islandEnabled: true,
    islandHotkey: 'Ctrl+Alt+Shift+I',
    islandTabs: ['workbench', 'agenda', 'search', 'notes', 'todo', 'controls', 'music', 'widgets'],
    islandWorldClocks: [],
    islandActiveApp: false,
    islandWeekNumbers: false,
    lyricsEnabled: false,
    lyricsOffsetMs: 0,
    dockEnabled: true,
    dockVisibility: 'smart',
    appImages: 'auto',
    dockMagnification: true,
    dockShowRunning: true,
    dockShowBattery: true,
    updateChecks: true,
    dockHotkeys: 'off',
    dockPins: [],
    onboardingCompleted: false,
  },
  rejectedKeys: [],
};

const SHELL = {
  windowMode: 'desktop-bottom',
  state: 'resting',
  visibility: 'visible',
  safeMode: null,
  autostart: 'off',
  hotkeyConflicts: [],
    startupNotice: null,
};

// Tauri's mocks attach to `window`, and these tests run in Node.
beforeEach(() => vi.stubGlobal('window', globalThis));
afterEach(() => {
  clearMocks();
  vi.unstubAllGlobals();
});

describe('commands', () => {
  it('sends each call under its Rust name and arguments', async () => {
    const calls: unknown[] = [];
    mockIPC((command, args) => {
      calls.push([command, args]);
      switch (command) {
        case 'planets_list':
          return fixture;
        case 'planet_activate':
          return { message: null, usageRecorded: true };
        case 'providers_status':
          return [{ providerId: 'apps', name: 'Apps', status: { state: 'degraded', reason: 'unavailable' } }];
        case 'shell_status':
          return SHELL;
        case 'shell_ready':
        case 'shell_open_overlay':
        case 'shell_dismiss_overlay':
        case 'planet_favorite':
        case 'planet_unfavorite':
        case 'orbit_set_favorites':
        case 'orbit_reset_auto_apps':
        case 'planet_mark_seen':
          return null;
        default:
          return SETTINGS;
      }
    });

    const results = [
      await ipc.planets.list(),
      await ipc.planets.activate('apps:code'),
      await ipc.settings.get(),
      await ipc.settings.set({ key: 'theme', value: 'dark' }),
      await ipc.settings.set({ key: 'islandEnabled', value: false }),
      await ipc.providers.status(),
      await ipc.shell.ready(),
      await ipc.shell.status(),
      await ipc.shell.openOverlay(),
      await ipc.shell.dismissOverlay(),
      await ipc.settings.disableAutostart(),
      await ipc.settings.resetLayout(),
      await ipc.planets.favorite('apps:code'),
      await ipc.planets.unfavorite('apps:code'),
      await ipc.planets.setFavorites(['apps:code']),
      await ipc.planets.resetAutoApps(),
      await ipc.planets.markSeen('apps:code'),
    ];

    expect(results.every((result) => result.ok)).toBe(true);
    expect(calls).toEqual([
      ['planets_list', {}],
      ['planet_activate', { planetId: 'apps:code', actionId: null }],
      ['settings_get', {}],
      ['settings_set', { change: { key: 'theme', value: 'dark' } }],
      ['settings_set', { change: { key: 'islandEnabled', value: false } }],
      ['providers_status', {}],
      ['shell_ready', {}],
      ['shell_status', {}],
      ['shell_open_overlay', {}],
      ['shell_dismiss_overlay', {}],
      ['autostart_disable', {}],
      ['layout_reset', {}],
      ['planet_favorite', { planetId: 'apps:code' }],
      ['planet_unfavorite', { planetId: 'apps:code' }],
      ['orbit_set_favorites', { planetIds: ['apps:code'] }],
      ['orbit_reset_auto_apps', {}],
      ['planet_mark_seen', { planetId: 'apps:code' }],
    ]);
  });

  it('returns a typed error from Rust', async () => {
    const error = { code: 'notFound', message: 'That item no longer exists.' };
    mockIPC(() => Promise.reject(error));
    expect(await ipc.planets.activate('apps:gone')).toEqual({ ok: false, error });
  });

  it('turns a rejection by Tauri itself into a transport error without its text', async () => {
    mockIPC(() => Promise.reject('settings_get not allowed. Permissions: ...'));
    expect(await ipc.settings.get()).toEqual({
      ok: false,
      error: { code: 'transport', message: 'Orbit OS could not complete the request.' },
    });
  });

  it('does not pass on the text of unexpected errors', async () => {
    mockIPC(() => Promise.reject(new TypeError('internal detail')));
    const result = await ipc.settings.get();
    expect(result).toMatchObject({ ok: false, error: { code: 'transport' } });
    expect(JSON.stringify(result)).not.toContain('internal detail');
  });

  it('turns an answer with the wrong shape into a transport error', async () => {
    mockIPC(() => ({ ...SETTINGS, values: { ...SETTINGS.values, theme: 'pink' } }));
    const result = await ipc.settings.get();
    expect(result).toMatchObject({ ok: false, error: { code: 'transport' } });
    expect(JSON.stringify(result)).not.toContain('pink');
  });
});

describe('onboardingCompleted over ipc', () => {
  it('sends the typed change and reads the stored value back', async () => {
    const calls: unknown[] = [];
    mockIPC((cmd, args) => {
      calls.push([cmd, args]);
      return { ...SETTINGS, values: { ...SETTINGS.values, onboardingCompleted: true } };
    });
    const result = await ipc.settings.set({ key: 'onboardingCompleted', value: true });
    expect(calls).toEqual([['settings_set', { change: { key: 'onboardingCompleted', value: true } }]]);
    expect(result).toMatchObject({ ok: true, value: { values: { onboardingCompleted: true } } });
  });

  it.each(['yes', 1, null])('rejects the invalid answer %j as a transport error', async (bad) => {
    mockIPC(() => ({ ...SETTINGS, values: { ...SETTINGS.values, onboardingCompleted: bad } }));
    expect(await ipc.settings.get()).toMatchObject({ ok: false, error: { code: 'transport' } });
  });
});

describe('events', () => {
  it('delivers decoded payloads until unlistened', async () => {
    const { emit } = await import('@tauri-apps/api/event');
    mockIPC(() => undefined, { shouldMockEvents: true });
    const onChange = vi.fn();
    const onStatus = vi.fn();
    const stop = await ipc.events.onPlanetsChanged(onChange);
    await ipc.events.onProviderStatus(onStatus);

    const entry = { providerId: 'apps', name: 'Apps', status: { state: 'needsAuth' } };
    await emit('planets:changed', { providerIds: ['apps'] });
    await emit('provider:status', entry);
    stop();
    await emit('planets:changed', { providerIds: ['apps'] });

    expect(onChange).toHaveBeenCalledExactlyOnceWith({ ok: true, value: { providerIds: ['apps'] } });
    expect(onStatus).toHaveBeenCalledExactlyOnceWith({ ok: true, value: entry });
  });

  it('delivers the shell state and settings changed in the tray', async () => {
    const { emit } = await import('@tauri-apps/api/event');
    mockIPC(() => undefined, { shouldMockEvents: true });
    const onShell = vi.fn();
    const onSettings = vi.fn();
    await ipc.events.onShellState(onShell);
    await ipc.events.onSettingsChanged(onSettings);
    await emit('shell:state', { ...SHELL, safeMode: 'crashLoop' });
    await emit('shell:state', { ...SHELL, state: 'flying' });
    await emit('settings:changed', SETTINGS);
    expect(onShell).toHaveBeenNthCalledWith(1, { ok: true, value: { ...SHELL, safeMode: 'crashLoop' } });
    expect(onShell).toHaveBeenNthCalledWith(2, expect.objectContaining({ ok: false }));
    expect(onSettings).toHaveBeenCalledExactlyOnceWith({ ok: true, value: SETTINGS });
  });

  it.each([{ providerIds: 1 }, { providerIds: [], extra: 1 }, null])(
    'reports the unreadable payload %j instead of dropping it',
    async (payload) => {
      const { emit } = await import('@tauri-apps/api/event');
      mockIPC(() => undefined, { shouldMockEvents: true });
      const onChange = vi.fn();
      await ipc.events.onPlanetsChanged(onChange);
      await emit('planets:changed', payload);
      expect(onChange).toHaveBeenCalledExactlyOnceWith({
        ok: false,
        error: { code: 'transport', message: expect.stringContaining('Invalid IPC data') },
      });
    },
  );
});
