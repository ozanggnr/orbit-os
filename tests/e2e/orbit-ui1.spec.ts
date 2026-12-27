import { expect, test } from '@playwright/test';
import { installMockIpc, mockCalls } from './support/mockIpc';
import type { MockPlanet } from './support/mockIpc';

const APP_CATALOG: readonly MockPlanet[] = [
  { id: 'apps:code', providerId: 'apps', orbit: 'tools', title: 'VS Code', subtitle: 'Editor', glyph: 'monitor' },
  { id: 'apps:term', providerId: 'apps', orbit: 'tools', title: 'Terminal', subtitle: 'Shell', glyph: 'keyboard' },
  { id: 'apps:figma', providerId: 'apps', orbit: 'tools', title: 'Figma', subtitle: 'Design', glyph: 'palette' },
  { id: 'apps:slack', providerId: 'apps', orbit: 'tools', title: 'Slack', subtitle: 'Chat', glyph: 'plug' },
  { id: 'git:orbit-os', providerId: 'git', orbit: 'projects', title: 'orbit-os', subtitle: 'v2 · clean', glyph: 'rocket' },
  { id: 'skills:review', providerId: 'skills', orbit: 'skills', title: 'code-reviewer', subtitle: 'Review', glyph: 'settings' },
];

test.describe('UI-1: app-only orbit, onboarding picker, auto-add, cap, and removal', () => {
  test('first-run picker selects favorites and excludes non-app planets from the orbit', async ({ page }) => {
    await installMockIpc(page, {
      planets: APP_CATALOG,
      orbitApps: { favorites: [], frequent: [] },
      onboardingCompleted: false,
    });
    await page.goto('/');

    // Step 1: desktop question -> Step 2: Choose your apps.
    await page.getByRole('button', { name: 'Use Orbit as my desktop' }).click();
    await expect(page.getByRole('heading', { name: 'Choose your apps' })).toBeVisible();

    await page.getByLabel('Search apps').fill('Code');
    await page.getByRole('button', { name: 'VS Code' }).click();
    await page.getByLabel('Search apps').fill('');
    await page.getByRole('button', { name: 'Terminal' }).click();
    await page.getByRole('button', { name: 'Continue (2)' }).click();
    await page.getByRole('button', { name: 'Skip' }).click();

    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'orbit_set_favorites')).toBe(true);
    // Only the 2 selected apps appear on the orbit (git and skills stay out of the orbit).
    await expect(page.getByRole('option')).toHaveCount(2);
    await expect(page.getByRole('option', { name: /VS Code/ })).toHaveCount(1);
    await expect(page.getByRole('option', { name: /Terminal/ })).toHaveCount(1);
    await expect(page.getByRole('option', { name: /orbit-os/ })).toHaveCount(0);
    // Panels default to none (orbit-only).
    await expect(page.getByRole('complementary', { name: 'Agenda' })).toHaveCount(0);
    await expect(page.getByRole('complementary', { name: 'Workbench' })).toHaveCount(0);
  });

  test('auto-adds an app to Frequent after three launches from the palette and supports removal', async ({ page }) => {
    await installMockIpc(page, {
      planets: APP_CATALOG,
      orbitApps: { favorites: ['apps:code'], frequent: [] },
    });
    await page.goto('/');
    await expect(page.getByRole('option')).toHaveCount(1);

    // Launch Figma 3 times via the command palette.
    for (let i = 0; i < 3; i += 1) {
      await page.getByRole('button', { name: 'Open command palette' }).click();
      const search = page.getByRole('combobox', { name: 'Search planets' });
      await search.fill('Figma');
      await page.keyboard.press('Enter');
      await expect(page.locator('[data-orbit-host] canvas')).toBeVisible();
    }

    // Figma now joins the Frequent ring alongside VS Code.
    await expect(page.getByRole('option')).toHaveCount(2);
    await expect(page.getByRole('option', { name: /Figma/ })).toHaveCount(1);

    // Open Settings -> Orbit apps -> Reset auto-added apps removes Frequent while keeping Favorites.
    await page.getByRole('button', { name: 'Settings' }).click();
    await page.getByRole('button', { name: 'Reset auto-added apps' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'orbit_reset_auto_apps')).toBe(true);
    await page.getByRole('button', { name: 'Back to orbit' }).click();
    await expect(page.getByRole('option')).toHaveCount(1);
    await expect(page.getByRole('option', { name: /VS Code/ })).toHaveCount(1);
  });

  test('cap reached by Favorites hides auto-added apps and Settings explains why', async ({ page }) => {
    const tenApps: MockPlanet[] = Array.from({ length: 10 }, (_, i) => ({
      id: `apps:a${i}`,
      providerId: 'apps',
      orbit: 'tools',
      title: `App ${i + 1}`,
      glyph: 'monitor',
    }));
    await installMockIpc(page, {
      planets: tenApps,
      orbitApps: {
        favorites: tenApps.slice(0, 8).map((a) => a.id),
        frequent: ['apps:a8', 'apps:a9'],
      },
      maxPlanets: 8,
    });
    await page.goto('/');
    // Only the 8 Favorites appear; the 2 Frequent apps do not appear because cap is 8.
    await expect(page.getByRole('option')).toHaveCount(8);

    await page.getByRole('button', { name: 'Settings' }).click();
    await expect(page.getByText(/fill all 8 slots/i)).toBeVisible();

    // Remove one Favorite -> frees 1 slot -> Frequent app appears.
    await page.getByRole('button', { name: 'Remove' }).first().click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'planet_unfavorite')).toBe(true);
    await expect(page.getByText(/fill all 8 slots/i)).toHaveCount(0);
    await page.getByRole('button', { name: 'Back to orbit' }).click();
    await expect(page.getByRole('option')).toHaveCount(8);
  });
});
