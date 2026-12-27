import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { SettingsSnapshot } from '../ipc/generated';

vi.mock('../ipc/client', () => ({
  ipc: {
    settings: { get: vi.fn(), set: vi.fn(), disableAutostart: vi.fn(), resetLayout: vi.fn() },
    events: { onSettingsChanged: vi.fn() },
  },
}));

import { ipc } from '../ipc/client';
import { DEFAULT_SETTINGS, useSettingsStore } from './settings.store';
import { MAX_TOASTS, useToastStore } from './toast.store';
import { useUiStore } from './ui.store';

const getMock = vi.mocked(ipc.settings.get);
const setMock = vi.mocked(ipc.settings.set);

function snapshot(values: Partial<SettingsSnapshot['values']>): SettingsSnapshot {
  return { schemaVersion: 1, values: { ...DEFAULT_SETTINGS, ...values }, rejectedKeys: [] };
}

beforeEach(() => {
  vi.resetAllMocks();
  useSettingsStore.setState({ values: DEFAULT_SETTINGS, status: 'idle', error: null });
  useUiStore.setState({ view: 'orbit', onboardingComplete: false });
  useToastStore.getState().clear();
});

describe('ui store', () => {
  it('navigates between views without a router', () => {
    useUiStore.getState().navigate('settings');
    expect(useUiStore.getState().view).toBe('settings');
    useUiStore.getState().navigate('palette');
    expect(useUiStore.getState().view).toBe('palette');
  });

  it('remembers that onboarding was answered', () => {
    useUiStore.getState().completeOnboarding();
    expect(useUiStore.getState().onboardingComplete).toBe(true);
  });
});

describe('settings store', () => {
  it('loads values through the ipc client', async () => {
    getMock.mockResolvedValue({ ok: true, value: snapshot({ theme: 'dark' }) });
    await useSettingsStore.getState().load();
    expect(useSettingsStore.getState()).toMatchObject({ status: 'ready', values: { theme: 'dark' } });
  });

  it('keeps defaults and reports the error when the read fails', async () => {
    getMock.mockResolvedValue({ ok: false, error: { code: 'transport', message: 'down' } });
    await useSettingsStore.getState().load();
    expect(useSettingsStore.getState()).toMatchObject({ status: 'error', values: DEFAULT_SETTINGS });
    expect(useSettingsStore.getState().error?.code).toBe('transport');
  });

  it('writes theme, motion and island settings with the typed change and keeps the stored result', async () => {
    setMock.mockImplementation(async (change) => ({
      ok: true,
      value: snapshot({ [change.key]: change.value }),
    }));
    await useSettingsStore.getState().setTheme('light');
    await useSettingsStore.getState().setMotion('reduced');
    await useSettingsStore.getState().setIslandEnabled(false);
    await useSettingsStore.getState().setIslandHotkey('Ctrl+Alt+N');
    await useSettingsStore.getState().setIslandTabs(['search', 'notes']);
    expect(setMock.mock.calls.map(([change]) => change)).toEqual([
      { key: 'theme', value: 'light' },
      { key: 'motion', value: 'reduced' },
      { key: 'islandEnabled', value: false },
      { key: 'islandHotkey', value: 'Ctrl+Alt+N' },
      { key: 'islandTabs', value: ['search', 'notes'] },
    ]);
    expect(useSettingsStore.getState().status).toBe('ready');
  });

  it('shows the new value at once and rolls back when Rust refuses it', async () => {
    let release: () => void = () => undefined;
    setMock.mockReturnValue(
      new Promise((resolve) => {
        release = () => resolve({ ok: false, error: { code: 'invalidInput', message: 'no' } });
      }),
    );
    const pending = useSettingsStore.getState().setTheme('dark');
    expect(useSettingsStore.getState().values.theme).toBe('dark');
    release();
    await pending;
    expect(useSettingsStore.getState().values.theme).toBe('system');
    expect(useSettingsStore.getState().error?.code).toBe('invalidInput');
  });
});

describe('settings store: onboardingCompleted', () => {
  it('defaults to false', () => {
    expect(DEFAULT_SETTINGS.onboardingCompleted).toBe(false);
    expect(useSettingsStore.getState().values.onboardingCompleted).toBe(false);
  });

  it('is read from the stored settings', async () => {
    getMock.mockResolvedValue({ ok: true, value: snapshot({ onboardingCompleted: true }) });
    await useSettingsStore.getState().load();
    expect(useSettingsStore.getState().values.onboardingCompleted).toBe(true);
  });

  it('is written through the ipc client with the typed change', async () => {
    setMock.mockImplementation(async (change) => ({ ok: true, value: snapshot({ [change.key]: change.value }) }));
    await useSettingsStore.getState().completeOnboarding();
    expect(setMock).toHaveBeenCalledWith({ key: 'onboardingCompleted', value: true });
    expect(useSettingsStore.getState().values.onboardingCompleted).toBe(true);
  });

  it('rolls back when Rust refuses it', async () => {
    setMock.mockResolvedValue({ ok: false, error: { code: 'storage', message: 'no' } });
    await useSettingsStore.getState().completeOnboarding();
    expect(useSettingsStore.getState().values.onboardingCompleted).toBe(false);
    expect(useSettingsStore.getState().error?.code).toBe('storage');
  });
});

describe('settings store: overlapping writes', () => {
  it('rolls back only the failed key and keeps a confirmed write', async () => {
    const releases: Array<(ok: boolean) => void> = [];
    setMock.mockImplementation(
      (change) =>
        new Promise((resolve) => {
          releases.push((ok) =>
            resolve(
              ok
                ? { ok: true, value: snapshot({ theme: 'dark', [change.key]: change.value }) }
                : { ok: false, error: { code: 'invalidInput', message: 'no' } },
            ),
          );
        }),
    );
    const themeWrite = useSettingsStore.getState().setTheme('dark');
    const motionWrite = useSettingsStore.getState().setMotion('reduced');
    releases[1]?.(true); // motion confirmed first
    await motionWrite;
    expect(useSettingsStore.getState().values).toMatchObject({ theme: 'dark', motion: 'reduced' });
    releases[0]?.(false); // theme refused later
    await themeWrite;
    expect(useSettingsStore.getState().values).toMatchObject({ theme: 'system', motion: 'reduced' });
  });
});

describe('settings store: desktop', () => {
  it('writes hotkey, autostart and window mode with the typed change', async () => {
    setMock.mockImplementation(async (change) => ({ ok: true, value: snapshot({ [change.key]: change.value }) }));
    await useSettingsStore.getState().setHotkey('Ctrl+Alt+K');
    await useSettingsStore.getState().setAutostart(true);
    await useSettingsStore.getState().setWindowMode('floating');
    expect(setMock.mock.calls.map(([change]) => change)).toEqual([
      { key: 'hotkey', value: 'Ctrl+Alt+K' },
      { key: 'autostart', value: true },
      { key: 'windowMode', value: 'floating' },
    ]);
  });

  it('shows the stored result of the safe-mode actions, and reports a failure', async () => {
    useSettingsStore.setState({ values: { ...DEFAULT_SETTINGS, autostart: true } });
    vi.mocked(ipc.settings.disableAutostart).mockResolvedValue({ ok: true, value: snapshot({}) });
    expect(await useSettingsStore.getState().disableAutostart()).toBe(true);
    expect(useSettingsStore.getState().values.autostart).toBe(false);
    vi.mocked(ipc.settings.resetLayout).mockResolvedValue({ ok: false, error: { code: 'storage', message: 'no' } });
    expect(await useSettingsStore.getState().resetLayout()).toBe(false);
    expect(useSettingsStore.getState().error?.code).toBe('storage');
  });

  it('follows changes made in the tray, and reads again after an unreadable one', async () => {
    const onChanged = vi.mocked(ipc.events.onSettingsChanged);
    const stop = vi.fn();
    onChanged.mockResolvedValue(stop);
    expect(await useSettingsStore.getState().watch()).toBe(stop);
    const handler = onChanged.mock.calls[0]?.[0];
    handler?.({ ok: true, value: snapshot({ windowMode: 'floating' }) });
    expect(useSettingsStore.getState().values.windowMode).toBe('floating');
    getMock.mockResolvedValue({ ok: true, value: snapshot({ windowMode: 'auto' }) });
    handler?.({ ok: false, error: { code: 'transport', message: 'bad' } });
    await vi.waitFor(() => expect(useSettingsStore.getState().values.windowMode).toBe('auto'));
  });

  it('works without a Tauri runtime', async () => {
    vi.mocked(ipc.events.onSettingsChanged).mockRejectedValue(new Error('no runtime'));
    const stop = await useSettingsStore.getState().watch();
    expect(stop()).toBeUndefined();
  });
});

describe('toast store', () => {
  it('queues toasts with a tone and dismisses by id', () => {
    const first = useToastStore.getState().push({ title: 'Saved' });
    const second = useToastStore.getState().push({ title: 'Oops', tone: 'danger', description: 'Try again' });
    expect(useToastStore.getState().toasts.map((t) => t.tone)).toEqual(['neutral', 'danger']);
    useToastStore.getState().dismiss(first);
    expect(useToastStore.getState().toasts.map((t) => t.id)).toEqual([second]);
  });

  it('keeps only the newest toasts', () => {
    for (let index = 0; index < MAX_TOASTS + 2; index += 1) useToastStore.getState().push({ title: `t${index}` });
    const titles = useToastStore.getState().toasts.map((t) => t.title);
    expect(titles).toHaveLength(MAX_TOASTS);
    expect(titles.at(-1)).toBe(`t${MAX_TOASTS + 1}`);
  });
});
