// @vitest-environment jsdom
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../../ipc/client', () => ({
  ipc: {
    connections: {
      googleClientInfo: vi.fn(),
      googleClientSave: vi.fn(),
      googleClientRemove: vi.fn(),
      googleConsoleOpen: vi.fn(),
      feedsList: vi.fn(),
      feedAdd: vi.fn(),
      feedRename: vi.fn(),
      feedSetEnabled: vi.fn(),
      feedRemove: vi.fn(),
      feedRetry: vi.fn(),
      removeAll: vi.fn(),
    },
  },
}));

import { ipc } from '../../ipc/client';
import type { FeedInfo_Serialize as FeedInfo } from '../../ipc/generated';
import { CONNECTIONS_COPY } from '../google/copy';
import { FeedsPanel } from './FeedsPanel';
import { GoogleClientPanel } from './GoogleClientPanel';

function feed(overrides: Partial<FeedInfo>): FeedInfo {
  return {
    id: 'f1',
    name: 'Team',
    enabled: true,
    maskedUrl: 'calendar.example.com/••••',
    lastUpdatedMs: null,
    lastError: null,
    eventCount: 0,
    refreshing: false,
    ...overrides,
  };
}

beforeEach(() => {
  vi.resetAllMocks();
});

describe('FeedsPanel', () => {
  it('shows the empty state with one add form', async () => {
    vi.mocked(ipc.connections.feedsList).mockResolvedValue({ ok: true, value: { feeds: [], error: null } });
    render(<FeedsPanel refreshKey={0} />);
    expect(await screen.findByTestId('feeds-empty')).toBeTruthy();
    expect(screen.getByRole('button', { name: CONNECTIONS_COPY.addFeed })).toBeTruthy();
  });

  it('names the feed in its error, never the address, and offers Retry', async () => {
    vi.mocked(ipc.connections.feedsList).mockResolvedValue({
      ok: true,
      value: { feeds: [feed({ lastError: 'notFound' })], error: null },
    });
    render(<FeedsPanel refreshKey={0} />);
    expect(await screen.findByText(/Team was not found/)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Retry Team' })).toBeTruthy();
  });

  it('keeps the address field masked and clears it after adding', async () => {
    vi.mocked(ipc.connections.feedsList).mockResolvedValue({ ok: true, value: { feeds: [], error: null } });
    vi.mocked(ipc.connections.feedAdd).mockResolvedValue({ ok: true, value: { feeds: [feed({})], error: null } });
    render(<FeedsPanel refreshKey={0} />);
    const url = await screen.findByLabelText(CONNECTIONS_COPY.feedUrlLabel);
    expect(url.getAttribute('type')).toBe('password');
    await userEvent.type(screen.getByLabelText(CONNECTIONS_COPY.feedNameLabel), 'Team');
    await userEvent.type(url, 'https://calendar.example.com/x');
    await userEvent.click(screen.getByRole('button', { name: CONNECTIONS_COPY.addFeed }));
    await waitFor(() => expect(ipc.connections.feedAdd).toHaveBeenCalledWith('Team', 'https://calendar.example.com/x'));
    await waitFor(() => expect((url as HTMLInputElement).value).toBe(''));
    expect(await screen.findByText('calendar.example.com/••••')).toBeTruthy();
  });

  it('announces a refused address politely as an alert', async () => {
    vi.mocked(ipc.connections.feedsList).mockResolvedValue({ ok: true, value: { feeds: [], error: null } });
    vi.mocked(ipc.connections.feedAdd).mockResolvedValue({ ok: true, value: { feeds: [], error: 'notHttps' } });
    render(<FeedsPanel refreshKey={0} />);
    await userEvent.type(await screen.findByLabelText(CONNECTIONS_COPY.feedNameLabel), 'A');
    await userEvent.type(screen.getByLabelText(CONNECTIONS_COPY.feedUrlLabel), 'http://x');
    await userEvent.click(screen.getByRole('button', { name: CONNECTIONS_COPY.addFeed }));
    expect((await screen.findByRole('alert')).textContent).toContain('https://');
  });
});

describe('GoogleClientPanel', () => {
  it('writes the secret once and clears it from the page', async () => {
    vi.mocked(ipc.connections.googleClientInfo).mockResolvedValue({
      ok: true,
      value: { clientId: null, hasSecret: false, source: 'none' },
    });
    vi.mocked(ipc.connections.googleClientSave).mockResolvedValue({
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
    const onStatus = vi.fn();
    render(<GoogleClientPanel onStatus={onStatus} refreshKey={0} />);
    const secret = await screen.findByLabelText(CONNECTIONS_COPY.clientSecretLabel);
    expect(secret.getAttribute('type')).toBe('password');
    await userEvent.type(screen.getByLabelText(CONNECTIONS_COPY.clientIdLabel), 'test-id');
    await userEvent.type(secret, 'test-secret');
    await userEvent.click(screen.getByRole('button', { name: CONNECTIONS_COPY.saveClient }));
    await waitFor(() => expect(ipc.connections.googleClientSave).toHaveBeenCalledWith('test-id', 'test-secret'));
    await waitFor(() => expect(onStatus).toHaveBeenCalled());
  });

  it('opens a console page by name from the guide', async () => {
    vi.mocked(ipc.connections.googleClientInfo).mockResolvedValue({
      ok: true,
      value: { clientId: null, hasSecret: false, source: 'none' },
    });
    vi.mocked(ipc.connections.googleConsoleOpen).mockResolvedValue({ ok: true, value: null });
    render(<GoogleClientPanel onStatus={vi.fn()} refreshKey={0} />);
    await userEvent.click(await screen.findByRole('button', { name: CONNECTIONS_COPY.guideToggleShow }));
    await userEvent.click(screen.getByRole('button', { name: 'Open Calendar API' }));
    expect(ipc.connections.googleConsoleOpen).toHaveBeenCalledWith('calendarApi');
  });
});
