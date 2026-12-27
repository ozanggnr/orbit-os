import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc, mockCalls } from './support/mockIpc';
import type { MockPlanet } from './support/mockIpc';

function unifiedPlanets(): readonly MockPlanet[] {
  const now = Date.now();
  return [
    ...FIXTURE_PLANETS,
    {
      id: 'git:orbit-os',
      providerId: 'git',
      orbit: 'projects',
      title: 'Orbit OS',
      subtitle: 'v2 · clean',
      weight: 0.9,
    },
    {
      id: 'calendar:meeting',
      providerId: 'calendar',
      orbit: 'day',
      title: 'Architecture Sync',
      subtitle: 'Room 4B',
      weight: 0.85,
      urgency: 'soon',
      startsAt: now + 30 * 60_000,
      endsAt: now + 75 * 60_000,
    },
  ];
}

async function openShell(
  page: Page,
  options: { islandEnabled?: boolean; motion?: 'system' | 'full' | 'reduced' } = {},
): Promise<void> {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installMockIpc(page, {
    planets: unifiedPlanets(),
    ...(options.islandEnabled !== undefined ? { islandEnabled: options.islandEnabled } : {}),
    ...(options.motion ? { motion: options.motion } : {}),
  });
  await page.goto('/');
  await expect(page.getByRole('option')).toHaveCount(FIXTURE_PLANETS.length);
  await expect(page.locator('[data-orbit-host] canvas')).toBeVisible();
}

test.describe('Unified shell view (post-UI-3)', () => {
  test('hides TopStatusStrip when island is enabled and shows hub readouts cleanly', async ({ page }) => {
    await openShell(page, { islandEnabled: true });
    await expect(page.getByRole('banner', { name: 'Status' })).toHaveCount(0);
    await expect(page.getByTestId('hub-overlay')).toContainText('Architecture Sync');
    await expect(page.getByTestId('hub-overlay')).toContainText('Orbit OS');
  });

  test('shows TopStatusStrip fallback when island is disabled and allows toggling Island in Settings', async ({ page }) => {
    await openShell(page, { islandEnabled: false });
    await expect(page.getByRole('banner', { name: 'Status' })).toBeVisible();

    await page.getByRole('button', { name: 'Settings' }).click();
    await expect(page.getByRole('heading', { name: 'Island' })).toBeVisible();
    await page.getByRole('switch', { name: 'Show top island' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'settings_set')).toBe(true);
    await page.getByRole('button', { name: 'Back to orbit' }).click();
    await expect(page.getByRole('banner', { name: 'Status' })).toHaveCount(0);
  });

  test('opens command palette from bottom command bar and supports reduced motion', async ({ page }) => {
    await openShell(page, { motion: 'reduced' });
    await page.getByRole('button', { name: 'Open command palette' }).click();
    const search = page.getByRole('combobox', { name: 'Search planets' });
    await expect(search).toBeFocused();
    await search.fill('Architecture');
    await expect(page.getByRole('option')).toHaveCount(1);
    await page.keyboard.press('Escape');
    await expect(page.locator('[data-orbit-host] canvas')).toBeVisible();
  });
});
