// @vitest-environment jsdom
import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import axe from 'axe-core';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../ipc/client', () => ({
  ipc: {
    planets: { list: vi.fn(), hidden: vi.fn().mockResolvedValue({ ok: true, value: [] }), unhide: vi.fn() },
    settings: { get: vi.fn(), set: vi.fn(), disableAutostart: vi.fn(), resetLayout: vi.fn() },
    providers: {
      status: vi.fn(),
      settings: vi.fn(),
      setEnabled: vi.fn(),
      pickFolder: vi.fn(),
      pickFile: vi.fn(),
      removePath: vi.fn(),
    },
    connections: {
      googleClientInfo: vi.fn(),
      feedsList: vi.fn(),
    },
    google: {
      status: vi.fn(),
      data: vi.fn(),
      connectStart: vi.fn(),
      connectCancel: vi.fn(),
      disconnect: vi.fn(),
      refreshNow: vi.fn(),
      setCalendars: vi.fn(),
    },
    events: { onProviderStatus: vi.fn(), onGoogleStatusChanged: vi.fn() },
  },
}));

import { ipc } from '../ipc/client';
import type { ProviderStatusEntry, SettingsSnapshot } from '../ipc/generated';
import type { ShellStatus_Serialize as ShellStatus } from '../ipc/generated';
import { DEFAULT_SETTINGS, useSettingsStore } from '../state/settings.store';
import { useShellStore } from '../state/shell.store';
import { useToastStore } from '../state/toast.store';
import { useUiStore } from '../state/ui.store';
import { applyAppearance, resolveMotion, resolveTheme } from '../ui/styles/appearance';
import { Gallery } from './gallery';
import { Onboarding } from './onboarding';
import { SafeMode } from './safe-mode';
import { SettingsView, describeStatus } from './settings';

const providersStatus = vi.mocked(ipc.providers.status);
const onProviderStatus = vi.mocked(ipc.events.onProviderStatus);
const settingsSet = vi.mocked(ipc.settings.set);

function snapshot(values: Partial<SettingsSnapshot['values']>): SettingsSnapshot {
  return { schemaVersion: 1, values: { ...DEFAULT_SETTINGS, ...values }, rejectedKeys: [] };
}

const SHELL: ShellStatus = {
  windowMode: 'desktop-bottom',
  state: 'overlay',
  visibility: 'visible',
  safeMode: null,
  autostart: 'off',
  hotkeyConflicts: [],
    startupNotice: null,
};

beforeEach(() => {
  vi.resetAllMocks();
  useSettingsStore.setState({ values: DEFAULT_SETTINGS, status: 'idle', error: null });
  useShellStore.setState({ status: SHELL });
  useToastStore.getState().clear();
  useUiStore.setState({ view: 'settings', onboardingComplete: true });
  onProviderStatus.mockResolvedValue(() => undefined);
  vi.mocked(ipc.connections.googleClientInfo).mockResolvedValue({
    ok: true,
    value: { clientId: 'saved-client', hasSecret: true, source: 'saved' },
  });
  vi.mocked(ipc.connections.feedsList).mockResolvedValue({ ok: true, value: { feeds: [], error: null } });
  vi.mocked(ipc.events.onGoogleStatusChanged).mockResolvedValue(() => undefined);
  vi.mocked(ipc.google.status).mockResolvedValue({
    ok: true,
    value: {
      state: 'disconnected',
      error: null,
      accountLabel: null,
      calendars: [],
      selectedCalendarIds: [],
      showDeclined: false,
      lastUpdatedMs: null,
      stale: false,
      tasksWriteGranted: false,
      taskEditing: false,
    },
  });
  vi.mocked(ipc.providers.settings).mockResolvedValue({ ok: true, value: [] });
  vi.mocked(ipc.planets.hidden).mockResolvedValue({ ok: true, value: [] });
});

describe('appearance', () => {
  it('resolves system settings from the OS preference and keeps explicit choices', () => {
    expect(resolveTheme('system', true)).toBe('dark');
    expect(resolveTheme('system', false)).toBe('light');
    expect(resolveTheme('light', true)).toBe('light');
    expect(resolveMotion('system', true)).toBe('reduced');
    expect(resolveMotion('system', false)).toBe('full');
    expect(resolveMotion('full', true)).toBe('full');
  });

  it('applies data-theme and data-motion on the root', () => {
    const root = document.createElement('div');
    applyAppearance(root, 'light', 'reduced');
    expect(root.dataset['theme']).toBe('light');
    expect(root.dataset['motion']).toBe('reduced');
  });
});

describe('gallery accessibility (axe)', () => {
  // jsdom has no layout or computed colors, so color-contrast is covered by the token tests and the
  // browser axe run in tests/e2e/gallery.spec.ts instead.
  const options = { rules: { 'color-contrast': { enabled: false } } };

  for (const theme of ['dark', 'light'] as const) {
    it(`has no axe violations in the ${theme} column`, async () => {
      render(<Gallery />);
      const column = screen.getByRole('region', { name: `${theme} theme` });
      const result = await axe.run(column, options);
      expect(result.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(' ')).join(' | ')}`)).toEqual([]);
    });
  }

  it('renders every primitive state in both themes', () => {
    render(<Gallery />);
    for (const theme of ['dark', 'light']) {
      const column = within(screen.getByRole('region', { name: `${theme} theme` }));
      expect(column.getAllByRole('button').length).toBeGreaterThan(20);
      expect(column.getAllByRole('switch')).toHaveLength(4);
      expect(column.getAllByRole('radiogroup')).toHaveLength(2);
    }
  });
});

describe('Onboarding', () => {
  const sampleApps = [
    { id: 'apps:code', providerId: 'apps', title: 'VS Code', subtitle: 'Editor', icon: { kind: 'glyph' as const, id: 'monitor' }, badge: null, primaryAction: 'open' },
    { id: 'apps:term', providerId: 'apps', title: 'Terminal', subtitle: 'Shell', icon: { kind: 'glyph' as const, id: 'keyboard' }, badge: null, primaryAction: 'open' },
  ];

  it('asks about the desktop first, then lets the user pick favorite apps or skip', async () => {
    const user = userEvent.setup();
    const onContinue = vi.fn();
    render(<Onboarding canAutostart apps={sampleApps} onContinue={onContinue} />);
    expect(screen.getByRole('heading', { name: 'Use Orbit as your desktop?' })).toBeInTheDocument();
    expect(screen.getByRole('switch', { name: 'Start Orbit OS when I sign in' })).toBeChecked();
    expect(screen.getByRole('switch', { name: 'Hide the Windows taskbar' })).toBeChecked();
    await user.click(screen.getByRole('button', { name: 'Use Orbit as my desktop' }));
    expect(screen.getByRole('heading', { name: 'Choose your apps' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'VS Code' }));
    await user.click(screen.getByRole('button', { name: 'Continue (1)' }));
    expect(screen.getByRole('heading', { name: 'Add a calendar' })).toBeInTheDocument();
    expect(screen.queryByText(/google/i)).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Skip' }));
    expect(onContinue).toHaveBeenCalledExactlyOnceWith(
      { desktopMode: 'desktop', hideTaskbar: true, wantsAutostart: true },
      ['apps:code'],
    );
  });

  it('keeps Windows as it is: a normal window, no autostart, no taskbar change', async () => {
    const user = userEvent.setup();
    const onContinue = vi.fn();
    render(<Onboarding canAutostart apps={sampleApps} onContinue={onContinue} />);
    await user.click(screen.getByRole('button', { name: 'Keep Windows as it is' }));
    await user.click(screen.getByRole('button', { name: 'Skip' }));
    await user.click(screen.getByRole('button', { name: 'Skip' }));
    expect(onContinue).toHaveBeenCalledExactlyOnceWith(
      { desktopMode: 'window', hideTaskbar: false, wantsAutostart: false },
      [],
    );
  });

  it('honours the two switches before the answer', async () => {
    const user = userEvent.setup();
    const onContinue = vi.fn();
    render(<Onboarding canAutostart apps={sampleApps} onContinue={onContinue} />);
    await user.click(screen.getByRole('switch', { name: 'Start Orbit OS when I sign in' }));
    await user.click(screen.getByRole('switch', { name: 'Hide the Windows taskbar' }));
    await user.click(screen.getByRole('button', { name: 'Use Orbit as my desktop' }));
    await user.click(screen.getByRole('button', { name: 'Skip' }));
    await user.click(screen.getByRole('button', { name: 'Skip' }));
    expect(onContinue).toHaveBeenCalledExactlyOnceWith(
      { desktopMode: 'desktop', hideTaskbar: false, wantsAutostart: false },
      [],
    );
  });

  it('allows skipping app selection and disables autostart in dev builds', async () => {
    const user = userEvent.setup();
    const onContinue = vi.fn();
    render(<Onboarding canAutostart={false} apps={sampleApps} onContinue={onContinue} />);
    const control = screen.getByRole('switch', { name: 'Start Orbit OS when I sign in' });
    expect(control).toBeDisabled();
    expect(control).toHaveAccessibleDescription(/not available/i);
    await user.click(screen.getByRole('button', { name: 'Use Orbit as my desktop' }));
    await user.click(screen.getByRole('button', { name: 'Skip' }));
    await user.click(screen.getByRole('button', { name: 'Skip' }));
    expect(onContinue).toHaveBeenCalledExactlyOnceWith(
      { desktopMode: 'desktop', hideTaskbar: true, wantsAutostart: false },
      [],
    );
  });
});

describe('SafeModeBanner', () => {
  it('is absent outside of safe mode', () => {
    render(<SafeMode />);
    expect(screen.queryByRole('region', { name: 'Safe mode' })).toBeNull();
  });

  it('names the reason and runs both actions', async () => {
    const user = userEvent.setup();
    useShellStore.setState({ status: { ...SHELL, safeMode: 'crashLoop' } });
    vi.mocked(ipc.settings.disableAutostart).mockResolvedValue({ ok: true, value: snapshot({}) });
    vi.mocked(ipc.settings.resetLayout).mockResolvedValue({ ok: false, error: { code: 'storage', message: 'no' } });
    render(<SafeMode />);
    expect(screen.getByRole('region', { name: 'Safe mode' })).toHaveTextContent(/did not finish its last starts/);
    await user.click(screen.getByRole('button', { name: 'Disable autostart' }));
    await user.click(screen.getByRole('button', { name: 'Reset layout' }));
    await waitFor(() =>
      expect(useToastStore.getState().toasts.map((toast) => toast.tone)).toEqual(['success', 'danger']),
    );
  });
});

describe('SettingsView', () => {
  const entries: ProviderStatusEntry[] = [
    { providerId: 'apps', name: 'Apps', status: { state: 'ready' } },
    { providerId: 'skills', name: 'Skills', status: { state: 'degraded', reason: 'unavailable' } },
  ];

  it('lists provider status from providers_status', async () => {
    providersStatus.mockResolvedValue({ ok: true, value: entries });
    render(<SettingsView />);
    expect(await screen.findByText('Ready')).toBeInTheDocument();
    expect(screen.getByText('Degraded: unavailable')).toBeInTheDocument();
    expect(providersStatus).toHaveBeenCalled();
  });

  it('says so when provider status cannot be read', async () => {
    providersStatus.mockResolvedValue({ ok: false, error: { code: 'transport', message: 'x' } });
    render(<SettingsView />);
    expect(await screen.findByText(/unavailable right now/i)).toBeInTheDocument();
  });

  it('writes theme and motion through the ipc client', async () => {
    const user = userEvent.setup();
    providersStatus.mockResolvedValue({ ok: true, value: [] });
    let stored = DEFAULT_SETTINGS;
    settingsSet.mockImplementation(async (change) => {
      stored = { ...stored, [change.key]: change.value };
      return { ok: true, value: snapshot(stored) };
    });
    render(<SettingsView />);
    await user.click(screen.getByRole('radio', { name: 'Light' }));
    await user.click(screen.getByRole('radio', { name: 'Reduced' }));
    expect(settingsSet.mock.calls.map(([change]) => change)).toEqual([
      { key: 'theme', value: 'light' },
      { key: 'motion', value: 'reduced' },
    ]);
    await waitFor(() => expect(screen.getByRole('radio', { name: 'Light' })).toBeChecked());
  });

  it('records a new hotkey, and keeps the old one after Escape', async () => {
    const user = userEvent.setup();
    providersStatus.mockResolvedValue({ ok: true, value: [] });
    settingsSet.mockResolvedValue({ ok: true, value: snapshot({ hotkey: 'Ctrl+Shift+K' }) });
    render(<SettingsView />);
    await user.click(screen.getByRole('button', { name: 'Hotkey Change' }));
    await user.keyboard('{Escape}{Control>}{Shift>}j{/Shift}{/Control}');
    expect(settingsSet).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'Hotkey Change' }));
    await user.keyboard('{Control>}{Shift>}k{/Shift}{/Control}');
    expect(settingsSet).toHaveBeenCalledExactlyOnceWith({ key: 'hotkey', value: 'Ctrl+Shift+K' });
  });

  it('shows hotkey conflicts and a failed autostart change', async () => {
    providersStatus.mockResolvedValue({ ok: true, value: [] });
    useShellStore.setState({ status: { ...SHELL, autostart: 'failed', hotkeyConflicts: ['Ctrl+Alt+Shift+Space'] } });
    render(<SettingsView />);
    const alerts = await screen.findAllByRole('alert');
    expect(alerts.map((alert) => alert.textContent)).toEqual([
      'Windows did not accept the autostart change.',
      'Already in use: Ctrl+Alt+Shift+Space. Choose Change to pick another.',
    ]);
  });

  it('changes autostart and the window mode, but not autostart in a build without it', async () => {
    const user = userEvent.setup();
    providersStatus.mockResolvedValue({ ok: true, value: [] });
    let current = snapshot({}).values;
    settingsSet.mockImplementation(async (change: { key: string; value: unknown }) => {
      current = { ...current, [change.key]: change.value };
      return { ok: true, value: { schemaVersion: 1, values: current, rejectedKeys: [] } };
    });
    render(<SettingsView />);
    await user.click(screen.getByRole('switch', { name: /sign in/ }));
    await user.click(screen.getByRole('switch', { name: 'Desktop mode' }));
    await user.click(screen.getByRole('switch', { name: 'Hide the Windows taskbar while Orbit runs' }));
    expect(settingsSet.mock.calls.map(([change]) => change)).toEqual([
      { key: 'autostart', value: true },
      { key: 'desktopMode', value: 'desktop' },
      { key: 'hideTaskbar', value: true },
    ]);
    act(() => useShellStore.setState({ status: { ...SHELL, autostart: 'unavailable' } }));
    expect(screen.getByRole('switch', { name: /sign in/ })).toBeDisabled();
  });

  it('shows a save error and navigates back to the orbit', async () => {
    const user = userEvent.setup();
    providersStatus.mockResolvedValue({ ok: true, value: [] });
    settingsSet.mockResolvedValue({ ok: false, error: { code: 'invalidInput', message: 'no' } });
    render(<SettingsView />);
    await user.click(screen.getByRole('radio', { name: 'Dark' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/could not be saved/i);
    await act(async () => {
      await user.click(screen.getByRole('button', { name: /back to orbit/i }));
    });
    expect(useUiStore.getState().view).toBe('orbit');
  });

  it('describes every provider state with text', () => {
    expect(describeStatus({ state: 'needsAuth' }).text).toBe('Needs sign-in');
    expect(describeStatus({ state: 'disabled' }).text).toBe('Disabled');
  });
});
