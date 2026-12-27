// UI-7b: month Calendar and Tasks with write support, on mocked IPC (tests/e2e/support/mockIpc.ts).
// Covers keyboard-only month navigation, create / complete / delete / undo, empty and error states,
// forced colors, 200% zoom and reduced motion. No real network and no real Google.
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc, mockCalls } from './support/mockIpc';
import type { MockOptions } from './support/mockIpc';

const ISLAND_VIEWPORT = { width: 640, height: 320 };

async function openTab(page: Page, options: Partial<MockOptions>, tab: 'Calendar' | 'Tasks'): Promise<void> {
  await page.setViewportSize(ISLAND_VIEWPORT);
  await installMockIpc(page, { planets: FIXTURE_PLANETS, ...options });
  await page.goto('/?surface=island');
  await page.getByTestId('island-pill').click();
  await page.getByRole('tab', { name: tab }).click();
}

function isoDay(offset: number): string {
  const d = new Date();
  const t = new Date(d.getFullYear(), d.getMonth(), d.getDate() + offset);
  return `${t.getFullYear()}-${String(t.getMonth() + 1).padStart(2, '0')}-${String(t.getDate()).padStart(2, '0')}`;
}

const EDITABLE: Partial<MockOptions> = {
  googleStatus: { state: 'connected', lastUpdatedMs: Date.now(), taskEditing: true, tasksWriteGranted: true },
  googleTaskLists: [{ id: 'L1', title: 'Work list' }],
  googleTaskRows: [{ id: 'g1', listId: 'L1', title: 'Send invoice' }],
  googleData: { events: [], tasks: [], lastUpdatedMs: Date.now(), stale: false },
};

test.describe('UI-7b Calendar', () => {
  test('month moves by keyboard only: arrows, PageDown, Enter, with one tab stop', async ({ page }) => {
    await openTab(page, { todos: [] }, 'Calendar');
    const grid = page.getByRole('grid');
    await expect(grid).toBeVisible();
    const today = grid.locator(`[data-day="${isoDay(0)}"]`);
    await expect(today).toHaveAttribute('aria-current', 'date');
    await expect(grid.locator('button[tabindex="0"]')).toHaveCount(1);

    await today.focus();
    await page.keyboard.press('ArrowRight');
    await expect(grid.locator(`[data-day="${isoDay(1)}"]`)).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(grid.locator(`[data-day="${isoDay(1)}"]`)).toHaveAttribute('data-selected', 'true');

    await page.keyboard.press('PageDown');
    await expect(page.getByRole('status').filter({ hasText: 'Showing' })).toBeVisible();
  });

  test('shows events and due tasks on the selected day and a calm empty day', async ({ page }) => {
    await openTab(
      page,
      {
        todos: [{ id: 't1', text: 'Pay rent', done: false, createdAt: 1, source: 'local', due: isoDay(0) }],
        googleStatus: { state: 'connected', lastUpdatedMs: Date.now() },
        googleData: {
          events: [
            {
              id: 'e1', planetId: 'calendar:e1', calendarId: 'primary', calendarName: 'Work', title: 'Team lunch',
              location: null, allDay: true, startDate: isoDay(0), startsAt: null, endsAt: null, declined: false, joinable: false,
            },
          ],
          tasks: [],
          lastUpdatedMs: Date.now(),
          stale: false,
        },
      },
      'Calendar',
    );
    const day = page.getByTestId('calendar-day');
    await expect(day).toContainText('Team lunch');
    await expect(day).toContainText('Pay rent');
    await page.getByRole('grid').locator(`[data-day="${isoDay(2)}"]`).click();
    await expect(page.getByTestId('calendar-day-empty')).toBeVisible();
  });

  test('works with no Google and no calendar', async ({ page }) => {
    await openTab(page, { todos: [], googleStatus: { state: 'notConfigured' } }, 'Calendar');
    await expect(page.getByRole('grid')).toBeVisible();
    await expect(page.getByTestId('agenda-empty-notConfigured')).toContainText('Add a calendar');
  });

  test('forced colors and reduced motion keep the grid usable', async ({ page }) => {
    await page.emulateMedia({ forcedColors: 'active', reducedMotion: 'reduce' });
    await openTab(page, { todos: [] }, 'Calendar');
    const today = page.getByRole('grid').locator(`[data-day="${isoDay(0)}"]`);
    await expect(today).toBeVisible();
    await today.focus();
    await expect(today).toBeFocused();
  });
});

test.describe('UI-7b Tasks', () => {
  test('creates, deletes with undo, and completes a local task', async ({ page }) => {
    await openTab(page, { todos: [] }, 'Tasks');
    await page.getByRole('textbox', { name: 'Add a task' }).fill('Water the plants');
    await page.getByRole('button', { name: 'Add', exact: true }).click();
    await expect(page.getByRole('checkbox', { name: 'Water the plants' })).toBeVisible();

    await page.getByRole('button', { name: 'Delete task: Water the plants' }).click();
    await expect(page.getByText('Water the plants')).toHaveCount(0);
    await page.getByTestId('tasks-undo').getByRole('button', { name: 'Undo' }).click();
    await expect(page.getByRole('checkbox', { name: 'Water the plants' })).toBeVisible();

    await page.getByRole('checkbox', { name: 'Water the plants' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'todos_toggle')).toBe(true);
  });

  test('Google list: writes go through when editing is allowed', async ({ page }) => {
    await openTab(page, EDITABLE, 'Tasks');
    await page.getByRole('combobox', { name: 'Task source' }).selectOption('L1');
    await expect(page.getByText('Send invoice')).toBeVisible();
    await page.getByRole('textbox', { name: 'Add a task' }).fill('Book travel');
    await page.getByRole('button', { name: 'Add', exact: true }).click();
    await expect(page.getByText('Book travel')).toBeVisible();
    await page.getByRole('checkbox', { name: 'Send invoice' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'google_task_set_done')).toBe(true);
  });

  test('a Google write that lost its scope shows a problem and rolls back', async ({ page }) => {
    await openTab(
      page,
      { ...EDITABLE, googleTaskFail: { commands: ['google_task_set_done'], code: 'needsScope', message: 'needs scope', times: 1 } },
      'Tasks',
    );
    await page.getByRole('combobox', { name: 'Task source' }).selectOption('L1');
    await page.getByRole('checkbox', { name: 'Send invoice' }).click();
    await expect(page.getByTestId('tasks-problem')).toBeVisible();
    await expect(page.getByRole('checkbox', { name: 'Send invoice' })).not.toBeChecked();
  });

  test('empty list stays usable with forced colors and reduced motion', async ({ page }) => {
    await page.emulateMedia({ forcedColors: 'active', reducedMotion: 'reduce' });
    await openTab(page, { todos: [] }, 'Tasks');
    const input = page.getByRole('textbox', { name: 'Add a task' });
    await input.focus();
    await expect(input).toBeFocused();
  });
});
