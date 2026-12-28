import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc, mockCalls } from './support/mockIpc';

async function openOrbit(page: Page): Promise<void> {
  await installMockIpc(page, { planets: FIXTURE_PLANETS });
  await page.goto('/');
  await expect(page.getByRole('option')).toHaveCount(FIXTURE_PLANETS.length);
  await expect(page.locator('[data-orbit-host] canvas')).toBeVisible();
}

test.describe('M8 flows: pin, hide, palette', () => {
  test('the action menu stays where it opened while the orbit keeps moving', async ({ page }) => {
    await openOrbit(page);
    await page.getByRole('listbox', { name: 'Planets' }).focus();
    await page.keyboard.press('Shift+Enter');
    const menu = page.getByRole('menu');
    await expect(menu).toBeVisible();
    const opened = await menu.boundingBox();
    // The orbit drifts at its resting rate meanwhile; the menu must not follow the planet.
    await page.waitForTimeout(1200);
    expect(await menu.boundingBox()).toEqual(opened);
  });

  test('pin and unpin from the planet action menu', async ({ page }) => {
    await openOrbit(page);
    await page.getByRole('listbox', { name: 'Planets' }).focus();
    await page.keyboard.press('Shift+Enter');
    await page.getByRole('menuitem', { name: 'Pin here' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'planet_pin')).toBe(true);

    // Reopen menu: now shows Unpin.
    await page.keyboard.press('Shift+Enter');
    await page.getByRole('menuitem', { name: 'Unpin' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'planet_unpin')).toBe(true);
  });

  test('hide a planet from the action menu and unhide it in Settings', async ({ page }) => {
    await openOrbit(page);
    await page.getByRole('listbox', { name: 'Planets' }).focus();
    await page.keyboard.press('Shift+Enter');
    await page.getByRole('menuitem', { name: 'Remove from Orbit' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'planet_hide')).toBe(true);
    await expect(page.getByRole('option')).toHaveCount(FIXTURE_PLANETS.length - 1);

    await page.getByRole('button', { name: 'Settings' }).click();
    await expect(page.getByRole('heading', { name: 'Hidden planets' })).toBeVisible();
    await page.getByRole('button', { name: 'Unhide' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'planet_unhide')).toBe(true);

    await page.getByRole('button', { name: 'Back to orbit' }).click();
    await expect(page.getByRole('option')).toHaveCount(FIXTURE_PLANETS.length);
  });

  test('palette opens on "/", filters by query and orbit, activates with Enter, returns on Esc', async ({ page }) => {
    await openOrbit(page);
    await page.getByRole('listbox', { name: 'Planets' }).focus();
    await page.keyboard.press('/');

    const search = page.getByRole('combobox', { name: 'Search planets' });
    await expect(search).toBeFocused();
    await search.fill('term');
    await expect(page.getByRole('option')).toHaveCount(1);
    await expect(page.getByRole('option').first()).toContainText('Terminal');

    await search.fill('');
    await page.getByRole('button', { name: 'Favorites' }).click();
    await expect(page.getByRole('option')).toHaveCount(4);

    // Esc returns to orbit.
    await search.focus();
    await page.keyboard.press('Escape');
    await expect(page.locator('[data-orbit-host] canvas')).toBeVisible();

    // Reopen and activate with Enter.
    await page.getByRole('listbox', { name: 'Planets' }).focus();
    await page.keyboard.press('/');
    const searchAgain = page.getByRole('combobox', { name: 'Search planets' });
    await searchAgain.fill('orbit');
    await page.keyboard.press('Enter');
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'planet_activate')).toBe(true);
  });
});
