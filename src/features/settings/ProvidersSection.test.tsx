// @vitest-environment jsdom
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../../ipc/client', () => ({
  ipc: {
    providers: {
      status: vi.fn(),
      settings: vi.fn(),
      setEnabled: vi.fn(),
      pickFolder: vi.fn(),
      pickFile: vi.fn(),
      removePath: vi.fn(),
    },
    events: { onProviderStatus: vi.fn() },
  },
}));

import { ipc } from '../../ipc/client';
import type { ProviderSettings } from '../../ipc/generated';
import { ProvidersSection } from './ProvidersSection';

const APPS: ProviderSettings = { id: 'apps', name: 'Apps', enabled: true, pathKind: 'none', paths: [] };
const GIT: ProviderSettings = { id: 'git', name: 'Git repos', enabled: true, pathKind: 'folders', paths: ['C:\\code'] };
const SKILLS: ProviderSettings = { id: 'skills', name: 'Skills', enabled: true, pathKind: 'jsonFile', paths: [] };

const setEnabled = vi.mocked(ipc.providers.setEnabled);
const pickFolder = vi.mocked(ipc.providers.pickFolder);
const pickFile = vi.mocked(ipc.providers.pickFile);
const removePath = vi.mocked(ipc.providers.removePath);

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(ipc.providers.status).mockResolvedValue({
    ok: true,
    value: [{ providerId: 'git', name: 'Git repos', status: { state: 'degraded', reason: 'timeout' } }],
  });
  vi.mocked(ipc.providers.settings).mockResolvedValue({ ok: true, value: [APPS, GIT, SKILLS] });
  vi.mocked(ipc.events.onProviderStatus).mockResolvedValue(() => undefined);
});

describe('ProvidersSection', () => {
  it('shows each provider with its switch, status, and native picker buttons (no free-text inputs)', async () => {
    render(<ProvidersSection />);
    expect(await screen.findByRole('switch', { name: 'Apps' })).toBeChecked();
    expect(screen.getByRole('switch', { name: 'Git repos' })).toBeChecked();
    expect(screen.getByText('Degraded: timeout')).toBeInTheDocument();
    expect(screen.getByText('C:\\code')).toBeInTheDocument();
    expect(screen.queryByRole('textbox')).toBeNull();
  });

  it('turns a provider off through Rust', async () => {
    setEnabled.mockResolvedValue({ ok: true, value: [{ ...APPS, enabled: false }, GIT, SKILLS] });
    const user = userEvent.setup();
    render(<ProvidersSection />);
    await user.click(await screen.findByRole('switch', { name: 'Apps' }));
    expect(setEnabled).toHaveBeenCalledExactlyOnceWith('apps', false);
    await waitFor(() => expect(screen.getByRole('switch', { name: 'Apps' })).not.toBeChecked());
  });

  it('opens the native folder picker and removes folders by index', async () => {
    pickFolder.mockResolvedValue({ ok: true, value: [APPS, { ...GIT, paths: ['C:\\code', 'D:\\work'] }, SKILLS] });
    removePath.mockResolvedValue({ ok: true, value: [APPS, { ...GIT, paths: ['D:\\work'] }, SKILLS] });
    const user = userEvent.setup();
    render(<ProvidersSection />);
    await user.click(await screen.findByRole('button', { name: 'Add folder for Git repos' }));
    expect(pickFolder).toHaveBeenCalledExactlyOnceWith('git');
    expect(await screen.findByText('D:\\work')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Remove C:\\code' }));
    expect(removePath).toHaveBeenCalledExactlyOnceWith('git', 0);
    await waitFor(() => expect(screen.queryByText('C:\\code')).toBeNull());
  });

  it('opens the native file picker for jsonFile providers', async () => {
    pickFile.mockResolvedValue({ ok: true, value: [APPS, GIT, { ...SKILLS, paths: ['C:\\custom\\cache.json'] }] });
    const user = userEvent.setup();
    render(<ProvidersSection />);
    await user.click(await screen.findByRole('button', { name: 'Choose file for Skills' }));
    expect(pickFile).toHaveBeenCalledExactlyOnceWith('skills');
    expect(await screen.findByText('C:\\custom\\cache.json')).toBeInTheDocument();
  });

  it('shows why Rust refused a picked folder', async () => {
    pickFolder.mockResolvedValue({ ok: false, error: { code: 'invalidInput', message: 'System directories are not allowed.' } });
    const user = userEvent.setup();
    render(<ProvidersSection />);
    await user.click(await screen.findByRole('button', { name: 'Add folder for Git repos' }));
    expect(await screen.findByText('System directories are not allowed.')).toBeInTheDocument();
  });
});

describe('ProvidersSection failures', () => {
  it('says why a provider without paths could not be switched', async () => {
    setEnabled.mockResolvedValue({ ok: false, error: { code: 'storage', message: 'That could not be saved.' } });
    const user = userEvent.setup();
    render(<ProvidersSection />);
    await user.click(await screen.findByRole('switch', { name: 'Apps' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('That could not be saved.');
  });

  it('says when the settings cannot be read', async () => {
    vi.mocked(ipc.providers.settings).mockResolvedValue({ ok: false, error: { code: 'transport', message: 'x' } });
    render(<ProvidersSection />);
    expect(await screen.findByRole('alert')).toHaveTextContent('Provider settings are unavailable');
  });
});
