// @vitest-environment jsdom
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../../ipc/client', () => ({
  ipc: {
    connections: {
      googleClientInfo: vi.fn(),
      feedsList: vi.fn(),
    },
    google: {
      status: vi.fn(),
      connectStart: vi.fn(),
      disconnect: vi.fn(),
      refreshNow: vi.fn(),
      setCalendars: vi.fn(),
      setTaskEditing: vi.fn(),
      connectCancel: vi.fn(),
    },
    events: { onGoogleStatusChanged: vi.fn() },
  },
}));

import { ipc } from '../../ipc/client';
import type { GoogleStatusSnapshot } from '../../ipc/generated';
import { ACCOUNTS_COPY, GOOGLE_ERROR_COPY } from '../google/copy';
import { AccountsSection } from './AccountsSection';

function snapshot(overrides: Partial<GoogleStatusSnapshot>): GoogleStatusSnapshot {
  return {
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
    ...overrides,
  };
}

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(ipc.connections.googleClientInfo).mockResolvedValue({
    ok: true,
    value: { clientId: 'saved-client', hasSecret: true, source: 'saved' },
  });
  vi.mocked(ipc.connections.feedsList).mockResolvedValue({ ok: true, value: { feeds: [], error: null } });
  vi.mocked(ipc.events.onGoogleStatusChanged).mockResolvedValue(() => undefined);
});

describe('AccountsSection cleanup failure', () => {
  it('offers Retry disconnect, not a new sign-in, when the credential delete failed', async () => {
    vi.mocked(ipc.google.status).mockResolvedValue({
      ok: true,
      value: snapshot({ state: 'error', error: 'keychainCleanupFailed' }),
    });
    vi.mocked(ipc.google.disconnect).mockResolvedValue({ ok: true, value: snapshot({}) });
    render(<AccountsSection />);

    expect(await screen.findByText(GOOGLE_ERROR_COPY.keychainCleanupFailed)).toBeTruthy();
    expect(screen.queryByText(ACCOUNTS_COPY.retryButton)).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: ACCOUNTS_COPY.retryDisconnectButton }));
    await waitFor(() => expect(ipc.google.disconnect).toHaveBeenCalledTimes(1));
    expect(ipc.google.connectStart).not.toHaveBeenCalled();
  });

  it('keeps the normal retry button for other errors', async () => {
    vi.mocked(ipc.google.status).mockResolvedValue({
      ok: true,
      value: snapshot({ state: 'error', error: 'network' }),
    });
    render(<AccountsSection />);
    expect(await screen.findByRole('button', { name: ACCOUNTS_COPY.retryButton })).toBeTruthy();
    expect(screen.queryByText(ACCOUNTS_COPY.retryDisconnectButton)).toBeNull();
  });
});

describe('AccountsSection Allow editing tasks', () => {
  const connected = (overrides: Partial<GoogleStatusSnapshot>): GoogleStatusSnapshot =>
    snapshot({ state: 'connected', accountLabel: 'me', ...overrides });

  it('is off by default and asks the Rust core to turn it on', async () => {
    vi.mocked(ipc.google.status).mockResolvedValue({ ok: true, value: connected({}) });
    vi.mocked(ipc.google.setTaskEditing).mockResolvedValue({
      ok: true,
      value: connected({ taskEditing: true, tasksWriteGranted: true }),
    });
    render(<AccountsSection />);
    const toggle = await screen.findByRole('switch', { name: ACCOUNTS_COPY.editTasksLabel });
    expect(toggle).toHaveAttribute('aria-checked', 'false');
    await userEvent.click(toggle);
    await waitFor(() => expect(ipc.google.setTaskEditing).toHaveBeenCalledWith(true));
  });

  it('says so when the switch is on but Google did not grant the scope', async () => {
    vi.mocked(ipc.google.status).mockResolvedValue({
      ok: true,
      value: connected({ taskEditing: true, tasksWriteGranted: false }),
    });
    render(<AccountsSection />);
    expect(await screen.findByTestId('task-editing-not-granted')).toHaveTextContent(
      ACCOUNTS_COPY.editTasksNotGranted,
    );
  });

  it('offers a read-only reconnect after editing is turned off, and does disconnect then connect', async () => {
    vi.mocked(ipc.google.status).mockResolvedValue({
      ok: true,
      value: connected({ taskEditing: false, tasksWriteGranted: true }),
    });
    vi.mocked(ipc.google.disconnect).mockResolvedValue({ ok: true, value: snapshot({}) });
    vi.mocked(ipc.google.connectStart).mockResolvedValue({ ok: true, value: snapshot({ state: 'connecting' }) });
    render(<AccountsSection />);
    await userEvent.click(await screen.findByRole('button', { name: ACCOUNTS_COPY.readOnlyReconnectButton }));
    await waitFor(() => expect(ipc.google.connectStart).toHaveBeenCalledTimes(1));
    expect(ipc.google.disconnect).toHaveBeenCalledTimes(1);
  });

  it('does not offer the reconnect when nothing broader than read-only was granted', async () => {
    vi.mocked(ipc.google.status).mockResolvedValue({ ok: true, value: connected({}) });
    render(<AccountsSection />);
    await screen.findByRole('switch', { name: ACCOUNTS_COPY.editTasksLabel });
    expect(screen.queryByTestId('task-editing-reconnect')).toBeNull();
  });
});
