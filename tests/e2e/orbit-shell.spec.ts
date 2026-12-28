import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc, mockCalls } from './support/mockIpc';

async function countOf(page: Page, command: string): Promise<number> {
  return (await mockCalls(page)).filter((call) => call.cmd === command).length;
}

/** Exactly one call, also after a moment in which a duplicate would arrive. */
async function expectOnce(page: Page, command: string): Promise<void> {
  await expect.poll(() => countOf(page, command)).toBe(1);
  await page.waitForTimeout(300);
  expect(await countOf(page, command)).toBe(1);
}

test.describe('shell', () => {
  test('reports the first frame once', async ({ page }) => {
    await installMockIpc(page, { planets: FIXTURE_PLANETS });
    await page.goto('/');
    await expectOnce(page, 'shell_ready');
  });

  test('an open overlay on the desktop has the focus on the planets, and Esc dismisses it', async ({ page }) => {
    const shell = { windowMode: 'desktop-bottom', state: 'overlay' };
    await installMockIpc(page, { planets: FIXTURE_PLANETS, shell });
    await page.goto('/');
    await expect(page.getByRole('listbox')).toBeFocused();
    await page.keyboard.press('Escape');
    await expectOnce(page, 'shell_dismiss_overlay');
  });

  test('a click on empty space raises the resting window', async ({ page }) => {
    await installMockIpc(page, { planets: [], shell: { windowMode: 'desktop-bottom' } });
    await page.goto('/');
    await page.locator('[data-orbit-host]').click({ position: { x: 20, y: 20 } });
    await expectOnce(page, 'shell_open_overlay');
  });

  test('a right-click on the orbit opens the Orbit menu, copies nothing, and Esc closes it', async ({ page }) => {
    await installMockIpc(page, { planets: FIXTURE_PLANETS, shell: { windowMode: 'desktop-bottom' } });
    await page.goto('/');
    await page.evaluate(() => {
      (window as unknown as { __clipboardWrites: number }).__clipboardWrites = 0;
      document.addEventListener('copy', () => {
        (window as unknown as { __clipboardWrites: number }).__clipboardWrites += 1;
      });
    });
    await page.locator('[data-orbit-host]').click({ button: 'right', position: { x: 4, y: 4 } });
    const menu = page.getByRole('menu');
    await expect(menu).toBeVisible();
    await expect(menu.getByRole('menuitem')).toHaveText(['Add app', 'Settings']);
    expect(await page.evaluate(() => (window as unknown as { __clipboardWrites: number }).__clipboardWrites)).toBe(0);
    await page.keyboard.press('Escape');
    await expect(menu).toBeHidden();
    expect(await countOf(page, 'shell_open_overlay')).toBe(0);
  });

  test('the safe mode banner names the reason and its actions reach Rust', async ({ page }) => {
    await installMockIpc(page, { planets: [], shell: { safeMode: 'crashLoop' } });
    await page.goto('/');
    await expect(page.getByRole('region', { name: 'Safe mode' })).toContainText('did not finish its last starts');
    await page.getByRole('button', { name: 'Disable autostart' }).click();
    await expect(page.getByText('Autostart is off')).toBeVisible();
    await page.getByRole('button', { name: 'Reset layout' }).click();
    await expect(page.getByText('The layout was reset')).toBeVisible();
  });

  test('onboarding stores the desktop answer only after a button press', async ({ page }) => {
    await installMockIpc(page, { planets: [], onboardingCompleted: false });
    await page.goto('/');
    await expect(page.getByRole('heading', { name: 'Use Orbit as your desktop?' })).toBeVisible();
    await page.getByRole('switch', { name: 'Hide the Windows taskbar' }).click();
    expect(await countOf(page, 'settings_set')).toBe(0);
    await page.getByRole('button', { name: 'Use Orbit as my desktop' }).click();
    await expect(page.getByRole('heading', { name: 'Choose your apps' })).toBeVisible();
    expect(await countOf(page, 'settings_set')).toBe(0);
    await page.getByRole('button', { name: 'Skip' }).click();
    await expect(page.getByRole('heading', { name: 'Add a calendar' })).toBeVisible();
    await page.getByRole('button', { name: 'Skip' }).click();
    // desktopMode, autostart (when offered) and the onboarding flag; the taskbar switch was turned off.
    await expect.poll(() => countOf(page, 'settings_set')).toBeGreaterThanOrEqual(2);
  });

  test('Exit Orbit OS asks twice and says what happens', async ({ page }) => {
    await installMockIpc(page, { planets: [], onboardingCompleted: true });
    await page.goto('/');
    await page.getByRole('button', { name: 'Settings' }).click();
    await page.getByRole('button', { name: 'Exit Orbit OS' }).click();
    await expect(page.getByText(/normal Windows view/)).toBeVisible();
    expect(await countOf(page, 'app_exit_confirm')).toBe(0);
    await page.getByRole('button', { name: 'Keep running' }).click();
    expect(await countOf(page, 'app_exit_confirm')).toBe(0);
  });
});
