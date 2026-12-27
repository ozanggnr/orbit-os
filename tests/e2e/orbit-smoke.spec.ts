import { expect, test } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc, mockCalls } from './support/mockIpc';

// A short smoke for engines other than Chromium (the Linux webview is WebKitGTK): the orbit canvas draws,
// the first frame is reported, and the DOM mirror lists the planets. Opt-in through PW_WEBKIT=1.
test.describe('orbit smoke', () => {
  test('draws the orbit canvas, reports the first frame and mirrors the planets in the DOM', async ({ page }) => {
    const problems: string[] = [];
    page.on('pageerror', (error) => problems.push(error.name));
    await installMockIpc(page, { planets: FIXTURE_PLANETS });
    await page.goto('/');

    await expect(page.locator('[data-orbit-host] canvas')).toBeVisible();
    await expect
      .poll(async () => (await mockCalls(page)).filter((call) => call.cmd === 'shell_ready').length)
      .toBe(1);
    await expect(page.getByRole('listbox')).toBeAttached();

    // The renderer made a drawing surface of the size of the host. (Pixels are not read back: a WebGL canvas
    // is cleared after it is composited unless it preserves its buffer, so a copy would be blank in some engines.)
    const size = await page
      .locator('[data-orbit-host] canvas')
      .evaluate((canvas: HTMLCanvasElement) => ({ width: canvas.width, height: canvas.height }));
    expect(size.width).toBeGreaterThan(0);
    expect(size.height).toBeGreaterThan(0);
    expect(problems).toEqual([]);
  });
});
