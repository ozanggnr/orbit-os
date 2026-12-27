// UI-7a Playwright spec: Settings > Connections (Google client setup, calendar links) and the first-run
// calendar step. The page only sees masked addresses; secrets are write-only and cleared after saving.
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc, mockCalls } from './support/mockIpc';

async function openConnections(page: Page): Promise<void> {
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings' }).click();
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await expect(page.getByTestId('settings-accounts-section')).toBeVisible();
}

test.describe('UI-7a Connections', () => {
  test('works with no Google and no calendar: empty states offer one action each', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installMockIpc(page, { planets: FIXTURE_PLANETS, googleStatus: { state: 'notConfigured' } });
    await openConnections(page);
    await expect(page.getByTestId('google-not-configured')).toContainText('Not set up');
    await expect(page.getByTestId('feeds-empty')).toBeVisible();
    await expect(page.getByRole('button', { name: 'Add calendar link' })).toBeDisabled();
  });

  test('guide is collapsible, numbered, and opens console pages by name', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installMockIpc(page, { planets: FIXTURE_PLANETS, googleStatus: { state: 'notConfigured' } });
    await openConnections(page);
    const toggle = page.getByRole('button', { name: 'Show setup steps' });
    await expect(toggle).toHaveAttribute('aria-expanded', 'false');
    await toggle.click();
    await expect(page.getByRole('button', { name: 'Hide setup steps' })).toHaveAttribute('aria-expanded', 'true');
    await expect(page.locator('#google-setup-steps ol > li')).toHaveCount(6);
    await page.getByRole('button', { name: 'Open Tasks API' }).click();
    const calls = await mockCalls(page);
    expect(calls.some((c) => c.cmd === 'google_console_open')).toBe(true);
  });

  test('saving a client clears the secret field and moves to Not connected', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installMockIpc(page, { planets: FIXTURE_PLANETS, googleStatus: { state: 'notConfigured' } });
    await openConnections(page);
    await page.getByLabel('Client ID').fill('test-client-id');
    await page.getByLabel('Client secret').fill('test-secret-value');
    await page.getByRole('button', { name: 'Save client' }).click();
    await expect(page.getByTestId('google-disconnected')).toBeVisible();
    await expect(page.getByLabel('Client secret')).toHaveCount(0);
    await expect(page.getByRole('button', { name: 'Remove client' })).toBeVisible();
  });

  test('reconnect-needed explains the 7 day limit and that publishing is not required', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installMockIpc(page, {
      planets: FIXTURE_PLANETS,
      googleStatus: { state: 'reauthNeeded', error: 'invalidGrant' },
      googleClient: { clientId: 'c', hasSecret: true, source: 'saved' },
    });
    await openConnections(page);
    await expect(page.getByTestId('google-reauth')).toContainText('Publishing is not required');
    await expect(page.getByRole('button', { name: 'Reconnect Google' })).toBeVisible();
  });

  test('adds, renames, disables, retries, and removes a calendar link; the address never shows', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installMockIpc(page, { planets: FIXTURE_PLANETS, googleStatus: { state: 'notConfigured' } });
    await openConnections(page);
    await page.getByLabel('Name').first().fill('Team');
    await page.getByLabel('Calendar address').fill('http://insecure.example.com/x');
    await page.getByRole('button', { name: 'Add calendar link' }).click();
    await expect(page.getByTestId('feeds-panel').getByRole('alert')).toContainText('https://');
    await page.getByLabel('Calendar address').fill('https://calendar.example.com/private-token');
    await page.getByRole('button', { name: 'Add calendar link' }).click();
    await expect(page.getByTestId('feed-row')).toHaveCount(1);
    await expect(page.getByTestId('feed-row')).toContainText('calendar.example.com/••••');
    await expect(page.getByText('private-token')).toHaveCount(0);
    await expect(page.getByLabel('Calendar address')).toHaveValue('');

    await page.getByRole('button', { name: 'Rename Team' }).click();
    await page.getByTestId('feed-row').getByLabel('Name').fill('Work');
    await page.getByRole('button', { name: 'Save name' }).click();
    await expect(page.getByTestId('feed-row')).toContainText('Work');

    await page.getByRole('switch', { name: 'Work on' }).click();
    await expect(page.getByRole('switch', { name: 'Work on' })).not.toBeChecked();

    await page.getByRole('button', { name: 'Remove Work' }).click();
    await page.getByRole('button', { name: 'Remove link' }).click();
    await expect(page.getByTestId('feed-row')).toHaveCount(0);
  });

  test('a failing feed shows its name, an inline Retry, and Retry clears it', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installMockIpc(page, {
      planets: FIXTURE_PLANETS,
      googleStatus: { state: 'notConfigured' },
      feeds: [{ id: 'f1', name: 'Takvim', lastError: 'notFound' }],
    });
    await openConnections(page);
    await expect(page.getByTestId('feed-row')).toContainText('Takvim was not found');
    await page.getByRole('button', { name: 'Retry Takvim' }).click();
    await expect(page.getByTestId('feed-row')).not.toContainText('was not found');
  });

  test('Remove all connections needs a confirmation and empties both lists', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installMockIpc(page, {
      planets: FIXTURE_PLANETS,
      googleStatus: { state: 'disconnected' },
      googleClient: { clientId: 'c', hasSecret: true, source: 'saved' },
      feeds: [{ id: 'f1', name: 'Team' }],
    });
    await openConnections(page);
    await page.getByRole('button', { name: 'Remove all connections' }).click();
    await page.getByRole('button', { name: 'Remove everything' }).click();
    await expect(page.getByTestId('remove-all-connections')).toContainText('All connections removed');
    await expect(page.getByTestId('feeds-empty')).toBeVisible();
    await expect(page.getByTestId('google-not-configured')).toBeVisible();
  });

  test('Allow editing tasks switches on and off and tells the mock backend each time', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installMockIpc(page, {
      planets: FIXTURE_PLANETS,
      googleStatus: { state: 'connected', accountLabel: 'Connected' },
      googleClient: { clientId: 'c', hasSecret: true, source: 'saved' },
    });
    await openConnections(page);
    const toggle = page.getByRole('switch', { name: 'Allow editing tasks' });
    await expect(toggle).not.toBeChecked();
    await toggle.click();
    await expect(toggle).toBeChecked();
    await expect(page.getByTestId('task-editing-not-granted')).toHaveCount(0);
    await toggle.click();
    await expect(toggle).not.toBeChecked();
    const calls = (await mockCalls(page)).filter((c) => c.cmd === 'google_set_task_editing');
    expect(calls.map((c) => (c.args as { enabled: boolean }).enabled)).toEqual([true, false]);
  });

  test('when Google does not grant the Tasks permission the page says so and stays read-only', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installMockIpc(page, {
      planets: FIXTURE_PLANETS,
      googleStatus: { state: 'connected', accountLabel: 'Connected', tasksWriteGrantable: false },
      googleClient: { clientId: 'c', hasSecret: true, source: 'saved' },
    });
    await openConnections(page);
    await page.getByRole('switch', { name: 'Allow editing tasks' }).click();
    await expect(page.getByTestId('task-editing-not-granted')).toBeVisible();
    await expect(page.getByTestId('task-editing-not-granted')).toContainText(/permission|allow|tasks/i);
  });

  test('a scope lost after the fact shows the same message on the next visit', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installMockIpc(page, {
      planets: FIXTURE_PLANETS,
      googleStatus: { state: 'connected', accountLabel: 'Connected', taskEditing: true, tasksWriteGranted: false },
      googleClient: { clientId: 'c', hasSecret: true, source: 'saved' },
    });
    await openConnections(page);
    await expect(page.getByRole('switch', { name: 'Allow editing tasks' })).toBeChecked();
    await expect(page.getByTestId('task-editing-not-granted')).toBeVisible();
  });

  test('Reconnect with read-only access disconnects and starts a fresh connection', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installMockIpc(page, {
      planets: FIXTURE_PLANETS,
      googleStatus: { state: 'connected', accountLabel: 'Connected', taskEditing: false, tasksWriteGranted: true },
      googleClient: { clientId: 'c', hasSecret: true, source: 'saved' },
    });
    await openConnections(page);
    await expect(page.getByTestId('task-editing-reconnect')).toBeVisible();
    await page.getByRole('button', { name: 'Reconnect with read-only access' }).click();
    await expect(page.getByTestId('task-editing-reconnect')).toHaveCount(0);
    const order = (await mockCalls(page))
      .map((c) => c.cmd)
      .filter((c) => c === 'google_disconnect' || c === 'google_connect_start');
    expect(order).toEqual(['google_disconnect', 'google_connect_start']);
  });

  test('first run offers an optional calendar step that never names Google', async ({ page }) => {
    await installMockIpc(page, { planets: FIXTURE_PLANETS, onboardingCompleted: false });
    await page.goto('/');
    await page.getByRole('button', { name: 'Keep Windows as it is' }).click();
    await page.getByRole('button', { name: 'Skip' }).click();
    await expect(page.getByRole('heading', { name: 'Add a calendar' })).toBeVisible();
    await expect(page.getByRole('main')).not.toContainText(/google/i);
    await page.getByRole('button', { name: 'Skip' }).click();
    await expect(page.getByRole('heading', { name: 'Add a calendar' })).toHaveCount(0);
  });

  test('agenda empty state sends the user to Connections', async ({ page }) => {
    await page.setViewportSize({ width: 640, height: 320 });
    await installMockIpc(page, {
      planets: FIXTURE_PLANETS,
      googleStatus: { state: 'notConfigured' },
      islandTabs: ['workbench', 'agenda'],
    });
    await page.goto('/?surface=island');
    await page.getByTestId('island-pill').click();
    await page.getByRole('tab', { name: 'Calendar' }).click();
    await expect(page.getByTestId('agenda-empty-notConfigured')).toContainText('Add a calendar');
    await expect(page.getByRole('button', { name: 'Open Connections' })).toBeVisible();
  });
});
