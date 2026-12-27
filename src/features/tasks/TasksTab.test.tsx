// @vitest-environment jsdom
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../../ipc/client', () => ({
  ipc: {
    todos: {
      list: vi.fn(),
      create: vi.fn(),
      update: vi.fn(),
      toggle: vi.fn(),
      snooze: vi.fn(),
      delete: vi.fn(),
      clearCompleted: vi.fn(),
    },
    googleTasks: {
      lists: vi.fn(),
      list: vi.fn(),
      create: vi.fn(),
      update: vi.fn(),
      setDone: vi.fn(),
      delete: vi.fn(),
    },
    events: { onTodosChanged: vi.fn() },
  },
}));

import { ipc } from '../../ipc/client';
import type { GoogleStatusSnapshot, TodoItem } from '../../ipc/generated';
import { TASKS_COPY } from './copy';
import { TasksTab } from './TasksTab';
import { UNDO_WINDOW_MS } from './useTaskList';

const todo = (id: string, text: string, done = false, due: string | null = null, remindAt: number | null = null): TodoItem => ({
  id,
  text,
  done,
  createdAt: 1,
  source: 'local',
  due,
  remindAt,
  notifiedAt: null,
});

function status(overrides: Partial<GoogleStatusSnapshot> = {}): GoogleStatusSnapshot {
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

function renderTab(googleStatus: GoogleStatusSnapshot | null = status()): ReturnType<typeof render> {
  return render(
    <TasksTab
      googleStatus={googleStatus}
      expanded
      onFocusInput={vi.fn()}
      onOpenAccounts={vi.fn()}
      onEscapeGuard={vi.fn()}
    />,
  );
}

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(ipc.events.onTodosChanged).mockResolvedValue(() => undefined);
  vi.mocked(ipc.googleTasks.lists).mockResolvedValue({ ok: true, value: [] });
  vi.mocked(ipc.todos.list).mockResolvedValue({
    ok: true,
    value: [todo('a', 'Buy milk'), todo('b', 'Call Ayşe', false, '2026-12-24')],
  });
});

afterEach(() => {
  vi.useRealTimers();
});

describe('Tasks tab, local list', () => {
  it('lists open tasks with the dated one first and no delete button hidden', async () => {
    renderTab();
    const rows = await screen.findAllByTestId('task-row');
    expect(rows).toHaveLength(2);
    expect(rows[0]).toHaveTextContent('Call Ayşe');
    expect(screen.getByRole('button', { name: 'Delete task: Buy milk' })).toBeInTheDocument();
  });

  it('completes a task at once and puts it back when the change fails', async () => {
    vi.mocked(ipc.todos.toggle).mockResolvedValue({ ok: false, error: { code: 'storage', message: 'Disk is busy.' } });
    renderTab();
    const box = await screen.findByRole('checkbox', { name: /Buy milk/ });
    await userEvent.click(box);
    expect(await screen.findByRole('alert')).toHaveTextContent('Disk is busy.');
    await waitFor(() => expect(screen.getByRole('checkbox', { name: /Buy milk/ })).not.toBeChecked());
    expect(screen.getByRole('button', { name: TASKS_COPY.retry })).toBeInTheDocument();
  });

  it('keeps what was typed when adding fails, and clears it when adding works', async () => {
    vi.mocked(ipc.todos.create).mockResolvedValueOnce({
      ok: false,
      error: { code: 'storage', message: 'Could not save.' },
    });
    renderTab();
    const input = await screen.findByRole('textbox', { name: TASKS_COPY.addLabel });
    await userEvent.type(input, 'Water plants');
    await userEvent.click(screen.getByRole('button', { name: new RegExp(TASKS_COPY.addButton) }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not save.');
    expect(input).toHaveValue('Water plants');

    vi.mocked(ipc.todos.create).mockResolvedValueOnce({ ok: true, value: todo('c', 'Water plants') });
    await userEvent.click(screen.getByRole('button', { name: new RegExp(TASKS_COPY.addButton) }));
    await waitFor(() => expect(input).toHaveValue(''));
    expect(await screen.findByText('Water plants')).toBeInTheDocument();
  });

  it('deletes after the undo window and not before', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    vi.mocked(ipc.todos.delete).mockResolvedValue({ ok: true, value: null });
    renderTab();
    await userEvent.click(await screen.findByRole('button', { name: 'Delete task: Buy milk' }));
    expect(screen.queryByText('Buy milk')).not.toBeInTheDocument();
    expect(screen.getByTestId('tasks-undo')).toHaveTextContent(TASKS_COPY.deleted);
    expect(ipc.todos.delete).not.toHaveBeenCalled();

    // Wait out the undo window with the fake clock.
    await act(async () => {
      vi.advanceTimersByTime(UNDO_WINDOW_MS + 10);
    });
    expect(ipc.todos.delete).toHaveBeenCalledWith('a');
  });

  it('brings a deleted task back on Undo and never sends the delete', async () => {
    renderTab();
    await userEvent.click(await screen.findByRole('button', { name: 'Delete task: Buy milk' }));
    await userEvent.click(screen.getByRole('button', { name: TASKS_COPY.undo }));
    expect(await screen.findByText('Buy milk')).toBeInTheDocument();
    expect(ipc.todos.delete).not.toHaveBeenCalled();
  });

  it('sends a waiting delete when the tab closes', async () => {
    vi.mocked(ipc.todos.delete).mockResolvedValue({ ok: true, value: null });
    const view = renderTab();
    await userEvent.click(await screen.findByRole('button', { name: 'Delete task: Buy milk' }));
    view.unmount();
    expect(ipc.todos.delete).toHaveBeenCalledWith('a');
  });

  it('shows completed tasks only when asked', async () => {
    vi.mocked(ipc.todos.list).mockResolvedValue({ ok: true, value: [todo('a', 'Open one'), todo('d', 'Done one', true)] });
    renderTab();
    await screen.findByText('Open one');
    expect(screen.queryByText('Done one')).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: TASKS_COPY.showCompleted }));
    expect(await screen.findByText('Done one')).toBeInTheDocument();
  });

  it('shows an empty state with no account needed', async () => {
    vi.mocked(ipc.todos.list).mockResolvedValue({ ok: true, value: [] });
    renderTab(null);
    expect(await screen.findByText(TASKS_COPY.emptyTitle)).toBeInTheDocument();
    expect(screen.queryByTestId('tasks-readonly-note')).not.toBeInTheDocument();
  });
});

describe('Tasks tab, reminders', () => {
  const reminder = (): HTMLElement => screen.getByRole('combobox', { name: TASKS_COPY.reminderLabel });

  it('defaults to No reminder and offers the presets and a custom time', async () => {
    renderTab();
    await screen.findByText('Buy milk');
    expect(reminder()).toHaveValue('none');
    const labels = Array.from((reminder() as HTMLSelectElement).options).map((o) => o.textContent);
    expect(labels).toEqual(expect.arrayContaining(['No reminder', 'In 10 minutes', 'In 1 hour', 'Tomorrow morning', 'Pick date and time']));
  });

  it('adds with Enter and sends the reminder time ten minutes ahead', async () => {
    vi.mocked(ipc.todos.create).mockResolvedValue({ ok: true, value: todo('n', 'Stretch') });
    renderTab();
    await screen.findByText('Buy milk');
    await userEvent.selectOptions(reminder(), 'in10');
    const before = Date.now();
    await userEvent.type(screen.getByRole('textbox', { name: TASKS_COPY.addLabel }), 'Stretch{Enter}');
    await waitFor(() => expect(ipc.todos.create).toHaveBeenCalled());
    const [title, due, at] = vi.mocked(ipc.todos.create).mock.calls[0] ?? [];
    expect([title, due]).toEqual(['Stretch', null]);
    expect(at as number).toBeGreaterThanOrEqual(before + 600_000);
    expect(at as number).toBeLessThan(before + 600_000 + 5_000);
    await waitFor(() => expect(reminder()).toHaveValue('none'));
    expect(screen.getByTestId('tasks-live')).toHaveTextContent(/^Reminder set for /);
  });

  it('adds with no reminder as null', async () => {
    vi.mocked(ipc.todos.create).mockResolvedValue({ ok: true, value: todo('n', 'Plain') });
    renderTab();
    await screen.findByText('Buy milk');
    await userEvent.type(screen.getByRole('textbox', { name: TASKS_COPY.addLabel }), 'Plain');
    await userEvent.click(screen.getByRole('button', { name: new RegExp(TASKS_COPY.addButton) }));
    await waitFor(() => expect(ipc.todos.create).toHaveBeenCalledWith('Plain', null, null));
  });

  it('refuses a custom time in the past with a clear message and sends nothing', async () => {
    renderTab();
    await screen.findByText('Buy milk');
    await userEvent.selectOptions(reminder(), 'custom');
    const field = screen.getByLabelText(TASKS_COPY.customTimeLabel);
    fireEvent.change(field, { target: { value: '2020-01-01T09:00' } });
    await userEvent.type(screen.getByRole('textbox', { name: TASKS_COPY.addLabel }), 'Old news{Enter}');
    expect(await screen.findByRole('alert')).toHaveTextContent(TASKS_COPY.pastTime);
    expect(ipc.todos.create).not.toHaveBeenCalled();
    expect(field).toHaveAttribute('aria-invalid', 'true');
  });

  it('asks for a time when Pick date and time is chosen but left empty', async () => {
    renderTab();
    await screen.findByText('Buy milk');
    await userEvent.selectOptions(reminder(), 'custom');
    await userEvent.type(screen.getByRole('textbox', { name: TASKS_COPY.addLabel }), 'Soon{Enter}');
    expect(await screen.findByRole('alert')).toHaveTextContent(TASKS_COPY.emptyTime);
    expect(ipc.todos.create).not.toHaveBeenCalled();
  });

  it('shows Due now with Done and Snooze for a reminder that has come, and snoozes it', async () => {
    vi.mocked(ipc.todos.list).mockResolvedValue({ ok: true, value: [todo('r', 'Call Sam', false, null, Date.now() - 60_000)] });
    vi.mocked(ipc.todos.snooze).mockResolvedValue({ ok: true, value: todo('r', 'Call Sam', false, null, Date.now() + 600_000) });
    renderTab();
    expect(await screen.findByText(TASKS_COPY.dueNow)).toBeInTheDocument();
    expect(screen.getByTestId('tasks-live')).toHaveTextContent('1 reminder is due.');
    await userEvent.click(screen.getByRole('button', { name: `${TASKS_COPY.snoozeAction}: Call Sam` }));
    await waitFor(() => expect(ipc.todos.snooze).toHaveBeenCalledWith('r'));
    await waitFor(() => expect(screen.queryByText(TASKS_COPY.dueNow)).not.toBeInTheDocument());
  });

  it('completes a due task with Done', async () => {
    vi.mocked(ipc.todos.list).mockResolvedValue({ ok: true, value: [todo('r', 'Call Sam', false, null, Date.now() - 60_000)] });
    vi.mocked(ipc.todos.toggle).mockResolvedValue({ ok: true, value: todo('r', 'Call Sam', true, null, Date.now() - 60_000) });
    renderTab();
    await userEvent.click(await screen.findByRole('button', { name: `${TASKS_COPY.doneAction}: Call Sam` }));
    await waitFor(() => expect(ipc.todos.toggle).toHaveBeenCalledWith('r', true));
  });

  it('shows the reminder time on a waiting task', async () => {
    vi.mocked(ipc.todos.list).mockResolvedValue({ ok: true, value: [todo('r', 'Later', false, null, Date.now() + 3 * 3_600_000)] });
    renderTab();
    await screen.findByText('Later');
    expect(screen.queryByText(TASKS_COPY.dueNow)).not.toBeInTheDocument();
    expect(screen.getAllByTestId('task-row')[0]?.querySelector('[data-tone="reminder"]')).not.toBeNull();
  });
});

describe('Tasks tab, Google lists', () => {
  const connected = (taskEditing: boolean, granted: boolean): GoogleStatusSnapshot =>
    status({ state: 'connected', taskEditing, tasksWriteGranted: granted });

  beforeEach(() => {
    vi.mocked(ipc.googleTasks.lists).mockResolvedValue({ ok: true, value: [{ id: 'L1', title: 'Work list' }] });
    vi.mocked(ipc.googleTasks.list).mockResolvedValue({
      ok: true,
      value: [{ id: 'g1', listId: 'L1', title: 'Send invoice', notes: null, due: null, done: false }],
    });
  });

  it('hides the source menu and the reminder chip until Google is connected', async () => {
    renderTab(status());
    await screen.findByText('Buy milk');
    expect(screen.queryByRole('combobox', { name: TASKS_COPY.sourceLabel })).not.toBeInTheDocument();
  });

  it('shows the source menu with the reminder note, and no reminder chip for a Google list', async () => {
    renderTab(connected(true, true));
    const menu = await screen.findByRole('combobox', { name: TASKS_COPY.sourceLabel });
    expect(screen.getByText(TASKS_COPY.sourceNote)).toBeInTheDocument();
    await userEvent.selectOptions(menu, 'L1');
    await screen.findByText('Send invoice');
    expect(screen.queryByRole('combobox', { name: TASKS_COPY.reminderLabel })).not.toBeInTheDocument();
  });

  it('is read only until editing is allowed and granted', async () => {
    renderTab(connected(false, false));
    await userEvent.selectOptions(await screen.findByRole('combobox', { name: TASKS_COPY.sourceLabel }), 'L1');
    expect(await screen.findByText('Send invoice')).toBeInTheDocument();
    expect(screen.getByTestId('tasks-readonly-note')).toBeInTheDocument();
    expect(screen.getByRole('checkbox', { name: /Send invoice/ })).toBeDisabled();
    expect(screen.queryByRole('button', { name: /Delete task/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('textbox', { name: TASKS_COPY.addLabel })).not.toBeInTheDocument();
  });

  it('stays read only when the toggle is on but Google did not grant the scope', async () => {
    renderTab(connected(true, false));
    await userEvent.selectOptions(await screen.findByRole('combobox', { name: TASKS_COPY.sourceLabel }), 'L1');
    await screen.findByText('Send invoice');
    expect(screen.getByTestId('tasks-readonly-note')).toBeInTheDocument();
  });

  it('writes to the chosen list once editing is on and granted', async () => {
    vi.mocked(ipc.googleTasks.setDone).mockResolvedValue({
      ok: true,
      value: { id: 'g1', listId: 'L1', title: 'Send invoice', notes: null, due: null, done: true },
    });
    renderTab(connected(true, true));
    await userEvent.selectOptions(await screen.findByRole('combobox', { name: TASKS_COPY.sourceLabel }), 'L1');
    await userEvent.click(await screen.findByRole('checkbox', { name: /Send invoice/ }));
    await waitFor(() => expect(ipc.googleTasks.setDone).toHaveBeenCalledWith('L1', 'g1', true));
  });

  it('offers Settings when Google says the scope is missing', async () => {
    vi.mocked(ipc.googleTasks.setDone).mockResolvedValue({
      ok: false,
      error: { code: 'needsScope', message: 'Allow editing tasks in Settings > Connections.' },
    });
    renderTab(connected(true, true));
    await userEvent.selectOptions(await screen.findByRole('combobox', { name: TASKS_COPY.sourceLabel }), 'L1');
    await userEvent.click(await screen.findByRole('checkbox', { name: /Send invoice/ }));
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Allow editing tasks in Settings');
    expect(screen.getByRole('button', { name: TASKS_COPY.openConnections })).toBeInTheDocument();
  });
});
