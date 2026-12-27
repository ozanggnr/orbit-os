// UI-8b / FIX-1 Playwright spec: the first-run question "Use Orbit as your desktop?" keeps its sticky action
// bar and both buttons inside the viewport (without scrolling) at 1024x640 and 1280x800 across 100/125/150/200%
// zoom, can be answered with the keyboard, and stores nothing before a button is pressed.
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { installMockIpc, mockCalls } from './support/mockIpc';

async function countOf(page: Page, command: string): Promise<number> {
  return (await mockCalls(page)).filter((call) => call.cmd === command).length;
}

const VIEWPORTS = [
  { width: 1024, height: 640 },
  { width: 1280, height: 800 },
] as const;

const ZOOMS = [1, 1.25, 1.5, 2] as const;

for (const base of VIEWPORTS) {
  for (const zoom of ZOOMS) {
    // True browser zoom scales CSS pixels by 1/zoom identically in Chromium and WebKit.
    const width = Math.round(base.width / zoom);
    const height = Math.round(base.height / zoom);
    test(`consent buttons stay inside viewport at ${base.width}x${base.height} @ ${zoom * 100}% zoom`, async ({ page }) => {
      await installMockIpc(page, { planets: [], onboardingCompleted: false });
      await page.setViewportSize({ width, height });
      await page.goto('/');

      const actions = page.getByTestId('consent-actions');
      await expect(actions).toBeVisible();
      const noHorizOverflow = await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth + 1);
      expect(noHorizOverflow).toBe(true);

      // Both action buttons must sit completely inside the viewport with zero scrolling required and >= 24px target height.
      for (const name of ['Use Orbit as my desktop', 'Keep Windows as it is']) {
        const button = page.getByRole('button', { name });
        await expect(button).toBeVisible();
        const box = await button.boundingBox();
        expect(box, `${name} must have a bounding box`).not.toBeNull();
        expect(box!.y, `${name} top must be >= 0`).toBeGreaterThanOrEqual(0);
        expect(box!.y + box!.height, `${name} bottom must be inside viewport (${height})`).toBeLessThanOrEqual(height + 1);
        expect(box!.x, `${name} left must be >= 0`).toBeGreaterThanOrEqual(0);
        expect(box!.x + box!.width, `${name} right must be inside viewport (${width})`).toBeLessThanOrEqual(width + 1);
        expect(box!.height, `${name} target height >= 24px`).toBeGreaterThanOrEqual(24);
        const clipped = await button.evaluate((el) => el.scrollWidth > el.clientWidth + 1);
        expect(clipped, `${name} label must not clip`).toBe(false);
        await button.focus();
        await expect(button).toBeFocused();
      }
    });
  }
}

test('the consent screen can be answered with the keyboard and stores nothing first', async ({ page }) => {
  await installMockIpc(page, { planets: [], onboardingCompleted: false });
  await page.goto('/');
  const keep = page.getByRole('button', { name: 'Keep Windows as it is' });
  await keep.focus();
  await expect(keep).toBeFocused();
  expect(await countOf(page, 'settings_set')).toBe(0);
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: 'Choose your apps' })).toBeVisible();
});
