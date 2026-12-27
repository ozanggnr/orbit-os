// @vitest-environment jsdom
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../../ipc/client', () => ({
  ipc: {
    todos: { list: vi.fn() },
    events: { onTodosChanged: vi.fn() },
  },
}));

import { ipc } from '../../ipc/client';
import type { GoogleDataSnapshot, GoogleEventItem, GoogleStatusSnapshot } from '../../ipc/generated';
import { CalendarTab } from './CalendarTab';

const event = (id: string, title: string, startDate: string, extra: Partial<GoogleEventItem> = {}): GoogleEventItem => ({
  id,
  planetId: `calendar:${id}`,
  calendarId: 'primary',
  calendarName: 'Work',
  title,
  location: null,
  allDay: true,
  startDate,
  endDate: null,
  startsAt: null,
  endsAt: null,
  declined: false,
  joinable: false,
  timeZoneUnknown: false,
  ...extra,
});

function data(events: GoogleEventItem[]): GoogleDataSnapshot {
  return { events, tasks: [], lastUpdatedMs: null, stale: false };
}

const STATUS: GoogleStatusSnapshot = {
  state: 'connected',
  error: null,
  accountLabel: null,
  calendars: [],
  selectedCalendarIds: [],
  showDeclined: false,
  lastUpdatedMs: null,
  stale: false,
  tasksWriteGranted: false,
  taskEditing: false,
};

function renderTab(googleData: GoogleDataSnapshot | null, status: GoogleStatusSnapshot | null = STATUS): ReturnType<typeof render> {
  return render(
    <CalendarTab
      planets={[]}
      loading={false}
      error={null}
      googleStatus={status}
      googleData={googleData}
      weekNumbers={false}
      onRetry={vi.fn()}
      onRefreshGoogle={vi.fn()}
      onOpenAccounts={vi.fn()}
      onActivate={vi.fn()}
    />,
  );
}

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true, now: new Date(2026, 11, 24, 12, 0, 0) });
  vi.resetAllMocks();
  // A fixed locale keeps the day names and the first day of the week the same on every machine.
  vi.spyOn(window.navigator, 'language', 'get').mockReturnValue('en-GB');
  vi.mocked(ipc.events.onTodosChanged).mockResolvedValue(() => undefined);
  vi.mocked(ipc.todos.list).mockResolvedValue({
    ok: true,
    value: [{ id: 't1', text: 'Pay rent', done: false, createdAt: 1, source: 'local', due: '2026-12-24' }],
  });
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe('Calendar tab', () => {
  it('shows the month, marks today, and names each day with what is on it', async () => {
    renderTab(data([event('e1', 'Team lunch', '2026-12-24'), event('e2', 'Retro', '2026-12-24')]));
    expect(screen.getByText('December 2026')).toBeInTheDocument();
    const today = await screen.findByRole('button', { name: /^Thursday, 24 December 2026, 2 events, 1 task due$/ });
    expect(today).toHaveAttribute('aria-current', 'date');
    expect(screen.getByRole('grid')).toBeInTheDocument();
  });

  it('shows the selected day with events first and the due task below', async () => {
    renderTab(data([event('e1', 'Team lunch', '2026-12-24')]));
    await screen.findByTestId('calendar-task');
    const day = screen.getByTestId('calendar-day');
    expect(within(day).getByText('Team lunch')).toBeInTheDocument();
    expect(within(day).getByText('Pay rent')).toBeInTheDocument();
  });

  it('has one tab stop and moves it with the arrow keys, by month with PageDown, and selects with Enter', async () => {
    renderTab(data([event('e1', 'Boxing day', '2026-12-26')]));
    const today = await screen.findByRole('button', { name: /^Thursday, 24 December 2026/ });
    expect(today).toHaveAttribute('tabindex', '0');
    expect(screen.getAllByRole('button').filter((b) => b.getAttribute('tabindex') === '0' && b.closest('[role="grid"]'))).toHaveLength(1);

    today.focus();
    await userEvent.keyboard('{ArrowRight}{ArrowRight}');
    const sat = screen.getByRole('button', { name: /^Saturday, 26 December 2026/ });
    expect(sat).toHaveFocus();
    expect(sat).toHaveAttribute('tabindex', '0');
    await userEvent.keyboard('{Enter}');
    expect(await screen.findByText('Boxing day')).toBeInTheDocument();

    await userEvent.keyboard('{PageDown}');
    expect(screen.getByText('January 2027')).toBeInTheDocument();
    expect(screen.getByRole('status')).toHaveTextContent('Showing January 2027');
    await userEvent.keyboard('{Home}');
    expect(screen.getByRole('button', { name: /^Monday, 21 December 2026|^Monday, 28 December 2026/ })).toBeDefined();
  });

  it('moves between months with the buttons and comes back with Today', async () => {
    renderTab(data([]));
    await userEvent.click(screen.getByRole('button', { name: 'Next month' }));
    expect(screen.getByText('January 2027')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Previous month' }));
    await userEvent.click(screen.getByRole('button', { name: 'Previous month' }));
    expect(screen.getByText('November 2026')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Today' }));
    expect(screen.getByText('December 2026')).toBeInTheDocument();
  });

  it('works with no calendar: the grid is there and the panel says how to add one', async () => {
    vi.mocked(ipc.todos.list).mockResolvedValue({ ok: true, value: [] });
    renderTab(null, { ...STATUS, state: 'notConfigured' });
    expect(screen.getByRole('grid')).toBeInTheDocument();
    expect(await screen.findByTestId('agenda-empty-notConfigured')).toHaveTextContent('Add a calendar');
  });

  it('says nothing is planned on an empty day when other days have events', async () => {
    vi.mocked(ipc.todos.list).mockResolvedValue({ ok: true, value: [] });
    renderTab(data([event('e1', 'Far away', '2026-12-30')]));
    expect(await screen.findByTestId('calendar-day-empty')).toHaveTextContent('Nothing planned');
  });

  it('shows week numbers only when asked', async () => {
    const { rerender } = renderTab(data([]));
    expect(screen.queryAllByRole('rowheader')).toHaveLength(0);
    rerender(
      <CalendarTab
        planets={[]}
        loading={false}
        error={null}
        googleStatus={STATUS}
        googleData={data([])}
        weekNumbers
        onRetry={vi.fn()}
        onRefreshGoogle={vi.fn()}
        onOpenAccounts={vi.fn()}
        onActivate={vi.fn()}
      />,
    );
    expect(screen.getAllByRole('rowheader')).toHaveLength(6);
  });
});
