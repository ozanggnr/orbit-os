// Scratch capture spec for M9 screenshots (dark & light at 1920x1080 & 1440x900).
import fs from 'node:fs';
import path from 'node:path';
import { expect, test } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc } from './support/mockIpc';

const OUT = path.resolve(process.cwd(), 'docs/design/screens/m9');

function demoGoogleData() {
  const now = new Date();
  const todayIso = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
  const startNow = Date.now() - 10 * 60_000;
  const endNow = Date.now() + 25 * 60_000;
  const nextStart = Date.now() + 75 * 60_000;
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
        location: 'Google Meet',
        allDay: false,
        startDate: null,
        startsAt: startNow,
        endsAt: endNow,
        declined: false,
        joinable: true,
      },
      {
        id: 'ev-next',
        planetId: 'calendar:primary-ev-next-2',
        calendarId: 'primary',
        calendarName: 'Work',
        title: 'Design Critique',
        location: 'Room 4B',
        allDay: false,
        startDate: null,
        startsAt: nextStart,
        endsAt: nextStart + 45 * 60_000,
        declined: false,
        joinable: true,
      },
      {
        id: 'ev-tmr',
        planetId: 'calendar:primary-ev-tmr-3',
        calendarId: 'primary',
        calendarName: 'Work',
        title: 'Product Sync',
        location: 'Google Meet',
        allDay: false,
        startDate: null,
        startsAt: tomorrowStart,
        endsAt: tomorrowStart + 45 * 60_000,
        declined: false,
        joinable: true,
      },
      {
        id: 'ev-later',
        planetId: 'calendar:team-ev-later-4',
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
        title: 'Review M9 security brief',
        due: todayIso,
        notes: 'Verify all 13 threat verdicts',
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
    lastUpdatedMs: Date.now() - 180_000,
    stale: false,
  };
}

test.describe('M9 screenshot capture', () => {
  test.skip(process.env['CAPTURE_M9'] !== '1', 'Run with CAPTURE_M9=1 to capture screenshots');

  for (const theme of ['dark', 'light'] as const) {
    for (const vp of [
      { name: '1920', width: 1920, height: 1080 },
      { name: '1440', width: 1440, height: 900 },
    ] as const) {
      test(`accounts connected & disconnected (${theme}-${vp.name})`, async ({ page }) => {
        fs.mkdirSync(OUT, { recursive: true });
        await page.setViewportSize({ width: vp.width, height: vp.height });
        const data = demoGoogleData();

        await installMockIpc(page, {
          planets: FIXTURE_PLANETS,
          theme,
          googleStatus: {
            state: 'connected',
            accountLabel: 'Connected',
            calendars: [
              { id: 'primary', name: 'Work', color: '#3b82f6', primary: true },
              { id: 'team@example.com', name: 'Team Schedule', color: '#10b981', primary: false },
            ],
            selectedCalendarIds: ['primary'],
            showDeclined: false,
            lastUpdatedMs: data.lastUpdatedMs,
            stale: false,
          },
          googleData: data,
        });
        await page.goto('/');
        await page.getByRole('button', { name: 'Settings' }).click();
        await page.getByRole('button', { name: 'Connections', exact: true }).click();
        const section = page.getByTestId('settings-accounts-section');
        await section.scrollIntoViewIfNeeded();
        await expect(page.getByTestId('google-connected')).toBeVisible();
        await page.waitForTimeout(450);
        await page.screenshot({ path: path.join(OUT, `accounts-connected-${theme}-${vp.name}.png`) });

        if (vp.name === '1440') {
          await installMockIpc(page, {
            planets: FIXTURE_PLANETS,
            theme,
            googleStatus: { state: 'reauthNeeded', error: 'invalidGrant' },
          });
          await page.goto('/');
          await page.getByRole('button', { name: 'Settings' }).click();
          await page.getByRole('button', { name: 'Connections', exact: true }).click();
          await page.getByTestId('settings-accounts-section').scrollIntoViewIfNeeded();
          await expect(page.getByTestId('google-reauth')).toBeVisible();
          await page.waitForTimeout(450);
          await page.screenshot({ path: path.join(OUT, `accounts-reauth-${theme}-${vp.name}.png`) });
        }
      });
    }

    test(`island agenda & todo (${theme})`, async ({ page }) => {
      fs.mkdirSync(OUT, { recursive: true });
      await page.setViewportSize({ width: 640, height: 320 });
      const data = demoGoogleData();
      await installMockIpc(page, {
        planets: FIXTURE_PLANETS,
        theme,
        todos: [
          { id: 'local-1', text: 'Verify live Google OAuth sign-in', done: false, createdAt: 2000, source: 'local' },
        ],
        googleStatus: { state: 'connected', lastUpdatedMs: data.lastUpdatedMs, stale: false },
        googleData: data,
      });
      await page.goto('/?surface=island');
      await page.getByTestId('island-pill').click();
      await page.getByRole('tab', { name: 'Calendar' }).click();
      await expect(page.getByTestId('island-tab-agenda')).toContainText('Architecture Review');
      await page.waitForTimeout(200);
      await page.screenshot({ path: path.join(OUT, `island-agenda-${theme}.png`) });

      await page.getByRole('tab', { name: 'Tasks' }).click();
      await expect(page.getByTestId('island-tab-todo')).toBeVisible();
      await page.waitForTimeout(200);
      await page.screenshot({ path: path.join(OUT, `island-todo-${theme}.png`) });
    });
  }
});
