// UI-8a: the simplified Tasks tab with reminders, on mocked IPC. One input, a time chip, a simple list; a past time is
// refused with a message; a reminder that came due shows "Due now" with Done and Snooze 10 min and lights the island
// pill; nothing clips at 150% and 200% zoom; forced colours keep the states apart. No real notification exists here.
import { mkdirSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc } from './support/mockIpc';
import type { MockOptions } from './support/mockIpc';

const SCREENS_DIR = 'docs/design/screens/ui8a';
const ISLAND_VIEWPORT = { width: 640, height: 320 };

async function openTasks(page: Page, options: Partial<MockOptions> = {}): Promise<void> {
  await page.setViewportSize(ISLAND_VIEWPORT);
  await installMockIpc(page, { planets: FIXTURE_PLANETS, todos: [], ...options });
  await page.goto('/?surface=island');
  await page.getByTestId('island-pill').click();
  await page.getByRole('tab', { name: 'Tasks' }).click();
  await expect(page.getByTestId('island-tab-todo')).toBeVisible();
}

const DUE_NOW: Partial<MockOptions> = {
  todos: [
    { id: 'r1', text: 'Call Sam about the invoice', done: false, createdAt: 2, source: 'local', remindAt: Date.now() - 60_000 },
    { id: 'r2', text: 'Water the plants', done: false, createdAt: 1, source: 'local', remindAt: Date.now() + 3 * 3_600_000 },
  ],
};

test.describe('UI-8a Tasks and reminders', () => {
  test('adds a task with Enter, with the default No reminder', async ({ page }) => {
    await openTasks(page);
    const reminder = page.getByRole('combobox', { name: 'Reminder' });
    await expect(reminder).toHaveValue('none');
    await page.getByRole('textbox', { name: 'Add a task' }).fill('Book dentist');
    await page.keyboard.press('Enter');
    await expect(page.getByTestId('task-row')).toContainText('Book dentist');
    await expect(page.getByRole('textbox', { name: 'Add a task' })).toHaveValue('');
  });

  test('adds a task with a preset and shows its time', async ({ page }) => {
    await openTasks(page);
    await page.getByRole('combobox', { name: 'Reminder' }).selectOption('in1h');
    await page.getByRole('textbox', { name: 'Add a task' }).fill('Stretch');
    await page.getByRole('button', { name: 'Add' }).click();
    const row = page.getByTestId('task-row');
    await expect(row).toContainText('Stretch');
    await expect(row.locator('[data-tone="reminder"]')).toHaveText(/\d{1,2}[:.]\d{2}/);
    await expect(page.getByTestId('tasks-live')).toContainText('Reminder set for');
  });

  test('refuses a time in the past and says what to do', async ({ page }) => {
    await openTasks(page);
    await page.getByRole('combobox', { name: 'Reminder' }).selectOption('custom');
    await page.getByLabel('Reminder date and time').fill('2020-01-01T09:00');
    await page.getByRole('textbox', { name: 'Add a task' }).fill('Too late');
    await page.keyboard.press('Enter');
    await expect(page.getByRole('alert')).toContainText('Pick a time in the future');
    await expect(page.getByTestId('task-row')).toHaveCount(0);
  });

  test('a due reminder lights the pill, shows Due now, and Snooze clears it', async ({ page }) => {
    await openTasks(page, DUE_NOW);
    await expect(page.getByTestId('tasks-live')).toContainText('1 reminder is due.');
    const dueRow = page.locator('[data-due-now="true"]');
    await expect(dueRow).toContainText('Due now');
    await dueRow.getByRole('button', { name: /Snooze 10 min/ }).click();
    await expect(page.locator('[data-due-now="true"]')).toHaveCount(0);
  });

  test('the collapsed pill shows the due badge and names it', async ({ page }) => {
    await page.setViewportSize(ISLAND_VIEWPORT);
    await installMockIpc(page, { planets: FIXTURE_PLANETS, ...DUE_NOW });
    await page.goto('/?surface=island');
    const pill = page.getByTestId('island-pill');
    await expect(pill).toHaveAttribute('data-alert', 'true');
    await expect(pill).toHaveAttribute('aria-label', /1 reminder is due/);
    await expect(pill).toContainText('1 due');
    await expect(page.getByTestId('island-live')).toContainText('1 reminder is due.');
  });

  test('delete can be undone', async ({ page }) => {
    await openTasks(page, DUE_NOW);
    await page.getByRole('button', { name: 'Delete task: Water the plants' }).click();
    await expect(page.getByTestId('tasks-undo')).toBeVisible();
    await page.getByRole('button', { name: 'Undo' }).click();
    await expect(page.getByText('Water the plants')).toBeVisible();
  });

  for (const zoom of [1, 1.5, 2]) {
    test(`nothing clips or overlaps at ${zoom * 100}% zoom`, async ({ page }) => {
      await openTasks(page, DUE_NOW);
      await page.getByRole('combobox', { name: 'Reminder' }).selectOption('custom');
      await page.evaluate((z) => {
        document.documentElement.style.zoom = String(z);
      }, zoom);
      const result = await page.getByTestId('island-tab-todo').evaluate((body) => {
        const bodyRect = body.getBoundingClientRect();
        const scroller = body.querySelector('[class*="scroll"]') as HTMLElement | null;
        const addBar = body.querySelector('form') as HTMLElement;
        const controls = Array.from(addBar.querySelectorAll('input, select, button')).map((el) => el.getBoundingClientRect());
        return {
          horizontalOverflow: body.scrollWidth > body.clientWidth + 1,
          bodyRight: bodyRect.right,
          controlsRight: Math.max(...controls.map((r) => r.right)),
          scrollerCanScroll: scroller ? scroller.scrollHeight >= scroller.clientHeight : true,
        };
      });
      expect(result.horizontalOverflow).toBe(false);
      expect(result.controlsRight).toBeLessThanOrEqual(result.bodyRight + 1);
      expect(result.scrollerCanScroll).toBe(true);
      await expect(page.getByRole('textbox', { name: 'Add a task' })).toBeVisible();
      await expect(page.getByRole('button', { name: 'Add' })).toBeVisible();
    });
  }

  test('forced colours keep the due state and the time chip visible', async ({ page }) => {
    mkdirSync(SCREENS_DIR, { recursive: true });
    await page.emulateMedia({ forcedColors: 'active' });
    await openTasks(page, DUE_NOW);
    await expect(page.locator('[data-due-now="true"] [data-tone="now"]')).toBeVisible();
    await page.screenshot({ path: `${SCREENS_DIR}/tasks-reminders-forced-colors.png` });
  });

  test('the tab has no source menu without Google', async ({ page }) => {
    await openTasks(page);
    await expect(page.getByRole('combobox', { name: 'Task source' })).toHaveCount(0);
  });
});
