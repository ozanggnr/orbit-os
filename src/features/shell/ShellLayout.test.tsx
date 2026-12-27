// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_SETTINGS, useSettingsStore } from '../../state/settings.store';
import { useShellStore } from '../../state/shell.store';
import { CommandBar } from './CommandBar';
import { TopStatusStrip } from './TopStatusStrip';

vi.mock('../../ipc/client', () => ({
  ipc: {
    providers: { status: vi.fn().mockResolvedValue({ ok: true, value: [] }) },
    events: { onProviderStatus: vi.fn().mockResolvedValue(() => undefined) },
  },
}));

afterEach(() => {
  cleanup();
  useSettingsStore.setState({ values: DEFAULT_SETTINGS });
  useShellStore.setState({ status: null });
});

describe('Shell chrome fallback and CommandBar', () => {
  it('renders TopStatusStrip as fallback with clock and Settings action', () => {
    const onSettings = vi.fn();
    render(<TopStatusStrip onOpenSettings={onSettings} />);
    expect(screen.getByRole('banner', { name: 'Status' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Settings' })).toBeTruthy();
  });

  it('renders CommandBar with palette trigger and optional Settings button when island is active', () => {
    const onPalette = vi.fn();
    const onSettings = vi.fn();
    render(<CommandBar hotkey="Ctrl+Alt+Shift+Space" onOpenPalette={onPalette} onOpenSettings={onSettings} />);
    expect(screen.getByRole('button', { name: /Open command palette/ })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Settings' })).toBeTruthy();
  });
});
