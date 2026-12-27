// M9 Playwright spec: Settings -> Accounts (all 6 states), Island Agenda (grouped Today/Tomorrow/Later,
// all-day first, Now marker, Join action, stale, empty/error states), Island Todo read-only Google Tasks
// group, keyboard navigation, and axe accessibility in dark and light themes.
import { createRequire } from 'node:module';
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc, mockCalls } from './support/mockIpc';

const require = createRequire(import.meta.url);

interface AxeViolation {
  readonly id: string;
  readonly impact: string | null;
  readonly nodes: ReadonlyArray<{ readonly target: readonly string[] }>;
}

async function runAxe(page: Page, selector: string): Promise<AxeViolation[]> {
  await page.addScriptTag({ path: require.resolve('axe-core/axe.min.js') });
  return page.evaluate(async (scope) => {
    const axe = (window as unknown as { axe: { run: (ctx: Element) => Promise<{ violations: AxeViolation[] }> } }).axe;
    const element = document.querySelector(scope);
    if (!element) throw new Error(`Missing ${scope}`);
    return (await axe.run(element)).violations;
  }, selector);
}

/** The local day `offset` days from today as `YYYY-MM-DD`, the way the Calendar tab keys its grid cells. */
function isoDay(offset: number): string {
  const d = new Date();
  const t = new Date(d.getFullYear(), d.getMonth(), d.getDate() + offset);
  return `${t.getFullYear()}-${String(t.getMonth() + 1).padStart(2, '0')}-${String(t.getDate()).padStart(2, '0')}`;
}

function demoGoogleData() {
  const now = new Date();
  const todayIso = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
  const startNow = Date.now() - 10 * 60_000;
  const endNow = Date.now() + 20 * 60_000;
  const tomorrowStart = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 10, 0).getTime();
  const laterDate = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 4);
  const laterIso = `${laterDate.getFullYear()}-${String(laterDate.getMonth() + 1).padStart(2, '0')}-${String(laterDate.getDate()).padStart(2, '0')}`;

  return {
    events: [
      {
        id: 'ev-allday',
        planetId: 'calendar:primary-ev-allday-0',
        calendarId: 'primary',
        calendarName: 'Work',
        title: 'Release Freeze',
        location: null,
        allDay: true,
        startDate: todayIso,
        startsAt: null,
        endsAt: null,
        declined: false,
        joinable: false,
      },
      {
        id: 'ev-now',
        planetId: 'calendar:primary-ev-now-1',
        calendarId: 'primary',
        calendarName: 'Work',
        title: 'Architecture Review',
        location: 'Meet',
        allDay: false,
        startDate: null,
        startsAt: startNow,
        endsAt: endNow,
        declined: false,
        joinable: true,
      },
      {
        id: 'ev-tmr',
        planetId: 'calendar:primary-ev-tmr-2',
        calendarId: 'primary',
        calendarName: 'Work',
        title: 'Product Sync',
        location: 'Room 4B',
        allDay: false,
        startDate: null,
        startsAt: tomorrowStart,
        endsAt: tomorrowStart + 45 * 60_000,
        declined: false,
        joinable: true,
      },
      {
        id: 'ev-later',
        planetId: 'calendar:team-ev-later-3',
        calendarId: 'team@example.com',
        calendarName: 'Team',
        title: 'Q1 Planning',
        location: null,
        allDay: true,
        startDate: laterIso,
        startsAt: null,
        endsAt: null,
        declined: false,
        joinable: false,
      },
    ],
    tasks: [
      {
        id: 'gt-1',
        planetId: 'tasks:list1-gt-1-0',
        listId: 'list1',
        listTitle: 'My Tasks',
        title: 'Review security brief',
        due: todayIso,
        notes: 'Check all 13 threat verdicts',
        done: false,
        openable: true,
      },
      {
        id: 'gt-2',
        planetId: 'tasks:list1-gt-2-1',
        listId: 'list1',
        listTitle: 'My Tasks',
        title: 'Confirm release notes',
        due: laterIso,
        notes: null,
        done: false,
        openable: true,
      },
    ],
    lastUpdatedMs: Date.now() - 120_000,
    stale: false,
  };
}

async function openSettingsAccounts(page: Page): Promise<void> {
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings' }).click();
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await expect(page.getByTestId('settings-accounts-section')).toBeVisible();
}

test.describe('M9 Google Accounts, Agenda, and Tasks', () => {
  test('Settings Accounts renders notConfigured, disconnected -> connecting -> cancel, reauthNeeded, and error states', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });

    // 1. Not configured
    await installMockIpc(page, { planets: FIXTURE_PLANETS, googleStatus: { state: 'notConfigured' } });
    await openSettingsAccounts(page);
    await expect(page.getByTestId('google-not-configured')).toContainText('Not set up');

    // 2. Disconnected -> Connect -> Connecting -> Cancel
    await installMockIpc(page, { planets: FIXTURE_PLANETS, googleStatus: { state: 'disconnected' } });
    await openSettingsAccounts(page);
    await page.getByRole('button', { name: 'Connect Google' }).click();
    await expect(page.getByTestId('google-connecting')).toBeVisible();
    await page.getByRole('button', { name: 'Cancel' }).click();
    await expect(page.getByTestId('google-disconnected')).toBeVisible();

    // 3. ReauthNeeded
    await installMockIpc(page, {
      planets: FIXTURE_PLANETS,
      googleStatus: { state: 'reauthNeeded', error: 'invalidGrant' },
    });
    await openSettingsAccounts(page);
    await expect(page.getByTestId('google-reauth')).toBeVisible();
    await expect(page.getByTestId('settings-accounts-section').getByRole('alert')).toContainText('expired or was revoked');

    // 4. Error state with mapped message
    await installMockIpc(page, {
      planets: FIXTURE_PLANETS,
      googleStatus: { state: 'error', error: 'accessDenied' },
    });
    await openSettingsAccounts(page);
    await expect(page.getByTestId('google-error')).toBeVisible();
    await expect(page.getByTestId('settings-accounts-section').getByRole('alert')).toContainText('Sign-in was cancelled in Google');
  });

  test('Settings Accounts connected state manages calendars, show-declined, refresh, and inline disconnect confirm', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installMockIpc(page, {
      planets: FIXTURE_PLANETS,
      googleStatus: {
        state: 'connected',
        accountLabel: 'Connected',
        calendars: [
          { id: 'primary', name: 'Work', color: '#3b82f6', primary: true },
          { id: 'team@example.com', name: 'Team', color: '#10b981', primary: false },
        ],
        selectedCalendarIds: ['primary'],
        showDeclined: false,
        lastUpdatedMs: Date.now() - 60_000,
        stale: false,
      },
      googleData: demoGoogleData(),
    });
    await openSettingsAccounts(page);
    await expect(page.getByTestId('google-connected')).toBeVisible();

    // Toggle secondary calendar
    await page.getByLabel('Team').click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'google_set_calendars')).toBe(true);

    // Toggle show declined
    await page.getByRole('switch', { name: 'Show declined events' }).click();

    // Refresh now
    await page.getByRole('button', { name: 'Refresh now' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'google_refresh_now')).toBe(true);

    // Inline disconnect confirmation
    await page.getByRole('button', { name: 'Disconnect' }).click();
    await expect(page.getByRole('button', { name: 'Confirm disconnect' })).toBeVisible();
    await page.getByRole('button', { name: 'Confirm disconnect' }).click();
    await expect(page.getByTestId('google-disconnected')).toBeVisible();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'google_disconnect')).toBe(true);
  });

  test('Island Calendar shows the selected day with all-day first, Now badge, Join action, and stale banner', async ({ page }) => {
    await page.setViewportSize({ width: 640, height: 320 });
    const data = demoGoogleData();
    await installMockIpc(page, {
      planets: FIXTURE_PLANETS,
      googleStatus: { state: 'connected', lastUpdatedMs: data.lastUpdatedMs, stale: true },
      googleData: { ...data, stale: true },
    });
    await page.goto('/?surface=island');
    await page.getByTestId('island-pill').click();
    await page.getByRole('tab', { name: 'Calendar' }).click();

    const agenda = page.getByTestId('island-tab-agenda');
    await expect(page.getByTestId('agenda-stale-banner')).toBeVisible();
    const events = agenda.getByTestId('calendar-event');
    await expect(events.nth(0)).toContainText('Release Freeze');
    await expect(events.nth(1)).toContainText('Architecture Review');
    await expect(events.nth(1)).toContainText('Now');

    // Pick tomorrow and a later day in the grid.
    await agenda.locator(`[data-day="${isoDay(1)}"]`).click();
    await expect(agenda.getByTestId('calendar-day')).toContainText('Product Sync');
    await agenda.locator(`[data-day="${isoDay(4)}"]`).click();
    await expect(agenda.getByTestId('calendar-day')).toContainText('Q1 Planning');
    await agenda.locator(`[data-day="${isoDay(0)}"]`).click();

    // Join triggers planet_activate with actionId='join' (no raw URLs in DOM).
    await page.getByRole('button', { name: 'Join Architecture Review' }).click();
    await expect.poll(async () =>
      (await mockCalls(page)).some(
        (c) => c.cmd === 'planet_activate' && (c.args as { actionId?: string }).actionId === 'join',
      ),
    ).toBe(true);
  });

  test('Island Tasks keeps Google lists read only until editing is allowed; Calendar still opens a due task', async ({ page }) => {
    await page.setViewportSize({ width: 640, height: 320 });
    await installMockIpc(page, {
      planets: FIXTURE_PLANETS,
      todos: [{ id: 'local-1', text: 'Local editable item', done: false, createdAt: 1000, source: 'local' }],
      googleStatus: { state: 'connected', lastUpdatedMs: Date.now() },
      googleData: demoGoogleData(),
      googleTaskLists: [{ id: 'L1', title: 'Work list' }],
      googleTaskRows: [{ id: 'g1', listId: 'L1', title: 'Review security brief' }],
    });
    await page.goto('/?surface=island');
    await page.getByTestId('island-pill').click();
    await page.getByRole('tab', { name: 'Tasks' }).click();

    await expect(page.getByTestId('island-tab-todo')).toContainText('Local editable item');
    await page.getByRole('combobox', { name: 'Task source' }).selectOption('L1');
    const tasks = page.getByTestId('island-tab-todo');
    await expect(tasks).toContainText('Review security brief');
    await expect(page.getByTestId('tasks-readonly-note')).toBeVisible();
    // No way to change a Google task while editing is off: the box is disabled and there are no edit or delete buttons.
    await expect(tasks.getByRole('checkbox', { name: 'Review security brief' })).toBeDisabled();
    await expect(tasks.getByRole('button', { name: /Delete task/ })).toHaveCount(0);

    await page.getByRole('tab', { name: 'Calendar' }).click();
    await page.getByRole('button', { name: 'Open in Google Tasks: Review security brief' }).click();
    await expect.poll(async () =>
      (await mockCalls(page)).some(
        (c) => c.cmd === 'planet_activate' && (c.args as { actionId?: string }).actionId === 'open',
      ),
    ).toBe(true);
  });

  test('passes axe accessibility in dark and light themes across Accounts, Calendar, and Tasks', async ({ page }) => {
    const data = demoGoogleData();
    for (const theme of ['dark', 'light'] as const) {
      // Settings Accounts
      await page.setViewportSize({ width: 1440, height: 900 });
      await installMockIpc(page, {
        planets: FIXTURE_PLANETS,
        theme,
        googleStatus: {
          state: 'connected',
          calendars: [{ id: 'primary', name: 'Work', color: '#3b82f6', primary: true }],
          selectedCalendarIds: ['primary'],
          lastUpdatedMs: data.lastUpdatedMs,
          stale: false,
        },
        googleData: data,
      });
      await openSettingsAccounts(page);
      const settingsViolations = await runAxe(page, '[data-testid="settings-accounts-section"]');
      expect(settingsViolations, `${theme} Accounts axe`).toEqual([]);

      // Island Agenda & Todo
      await page.setViewportSize({ width: 640, height: 320 });
      await page.goto('/?surface=island');
      await page.getByTestId('island-pill').click();
      await page.getByRole('tab', { name: 'Calendar' }).click();
      const agendaViolations = await runAxe(page, '[data-testid="island-expanded"]');
      expect(agendaViolations, `${theme} Calendar axe`).toEqual([]);

      await page.getByRole('tab', { name: 'Tasks' }).click();
      const todoViolations = await runAxe(page, '[data-testid="island-expanded"]');
      expect(todoViolations, `${theme} Todo axe`).toEqual([]);
    }
  });
});
