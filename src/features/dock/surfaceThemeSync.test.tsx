// @vitest-environment jsdom
// Verifies that auxiliary surfaces (island and dock) stay in sync with the persisted theme and OS
// `prefers-color-scheme` changes without a restart, including right after onboarding (FIX-1, Step 2).
import { act, cleanup, render, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Settings, SettingsSnapshot } from '../../ipc/generated';
import { DEFAULT_SETTINGS } from '../../state/settings.store';

type SettingsHandler = (res: { ok: true; value: SettingsSnapshot }) => void;

const listeners: SettingsHandler[] = [];
let currentSettings: Settings = { ...DEFAULT_SETTINGS, theme: 'system', motion: 'system' };

vi.mock('../../ipc/client', () => ({
  ipc: {
    settings: {
      get: vi.fn(async () => ({ ok: true as const, value: { schemaVersion: 1, values: currentSettings, rejectedKeys: [] } })),
    },
    dock: {
      snapshot: vi.fn(async () => ({ ok: true as const, value: { items: [], separatorIndex: null, battery: null } })),
      setInteraction: vi.fn(async () => ({ ok: true as const, value: undefined })),
      focusInput: vi.fn(async () => ({ ok: true as const, value: undefined })),
      blurInput: vi.fn(async () => ({ ok: true as const, value: undefined })),
    },
    planets: {
      list: vi.fn(async () => ({ ok: true as const, value: { planets: [], generatedAt: 0 } })),
    },
    google: {
      status: vi.fn(async () => ({ ok: true as const, value: { state: 'notConfigured', email: null, calendars: [], lastSyncAt: null, error: null, taskEditingEnabled: false, taskScopeGranted: false } })),
      data: vi.fn(async () => ({ ok: true as const, value: { events: [], tasks: [], fetchedAt: null, stale: false } })),
    },
    todos: {
      list: vi.fn(async () => ({ ok: true as const, value: [] })),
    },
    activeApp: {
      get: vi.fn(async () => ({ ok: true as const, value: null })),
      icon: vi.fn(async () => ({ ok: true as const, value: new Uint8Array() })),
    },
    icons: {
      get: vi.fn(async () => ({ ok: true as const, value: new Uint8Array() })),
    },
    events: {
      onSettingsChanged: vi.fn(async (cb: SettingsHandler) => {
        listeners.push(cb);
        return () => {
          const idx = listeners.indexOf(cb);
          if (idx >= 0) listeners.splice(idx, 1);
        };
      }),
      onDockState: vi.fn(async () => () => undefined),
      onDockSnapshot: vi.fn(async () => () => undefined),
      onIslandState: vi.fn(async () => () => undefined),
      onPlanetsUpdated: vi.fn(async () => () => undefined),
      onGoogleStatusChanged: vi.fn(async () => () => undefined),
      onGoogleDataChanged: vi.fn(async () => () => undefined),
      onTodosChanged: vi.fn(async () => () => undefined),
      onActiveAppChanged: vi.fn(async () => () => undefined),
    },
  },
}));

import { DockApp } from './DockApp';
import { IslandApp } from '../island/IslandApp';

function installMatchMedia(initialDark: boolean): { readonly setDark: (next: boolean) => void } {
  let dark = initialDark;
  const darkListeners = new Set<() => void>();
  vi.stubGlobal('matchMedia', (query: string) => ({
    get matches() {
      if (query === '(prefers-color-scheme: dark)') return dark;
      if (query === '(prefers-color-scheme: light)') return !dark;
      return false;
    },
    media: query,
    addEventListener: (_: string, cb: () => void) => {
      if (query === '(prefers-color-scheme: dark)') darkListeners.add(cb);
    },
    removeEventListener: (_: string, cb: () => void) => {
      darkListeners.delete(cb);
    },
  }));
  return {
    setDark: (next: boolean) => {
      dark = next;
      for (const cb of darkListeners) cb();
    },
  };
}

function emitSettings(patch: Partial<Settings>): void {
  currentSettings = { ...currentSettings, ...patch };
  for (const cb of [...listeners]) {
    cb({ ok: true, value: { schemaVersion: 1, values: currentSettings, rejectedKeys: [] } });
  }
}

describe('auxiliary window theme sync after onboarding', () => {
  beforeEach(() => {
    listeners.length = 0;
    currentSettings = { ...DEFAULT_SETTINGS, theme: 'system', motion: 'system' };
    delete document.documentElement.dataset['theme'];
    delete document.documentElement.dataset['motion'];
  });

  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
  });

  it('DockApp follows system prefers-color-scheme changes and post-onboarding settings events', async () => {
    const media = installMatchMedia(false);
    render(<DockApp />);
    await waitFor(() => expect(document.documentElement.dataset['theme']).toBe('light'));

    // OS switches to dark (or WebView2 settles to OS dark mode) -> dock updates reactively.
    act(() => media.setDark(true));
    await waitFor(() => expect(document.documentElement.dataset['theme']).toBe('dark'));

    // Settings event emitted after onboarding switches to explicit light -> dock updates without restart.
    act(() => emitSettings({ onboardingCompleted: true, desktopMode: 'desktop', theme: 'light' }));
    await waitFor(() => expect(document.documentElement.dataset['theme']).toBe('light'));
  });

  it('IslandApp follows system prefers-color-scheme changes and post-onboarding settings events', async () => {
    const media = installMatchMedia(false);
    render(<IslandApp />);
    await waitFor(() => expect(document.documentElement.dataset['theme']).toBe('light'));

    act(() => media.setDark(true));
    await waitFor(() => expect(document.documentElement.dataset['theme']).toBe('dark'));

    act(() => emitSettings({ onboardingCompleted: true, desktopMode: 'desktop', theme: 'light' }));
    await waitFor(() => expect(document.documentElement.dataset['theme']).toBe('light'));
  });
});
