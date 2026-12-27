import { expect, test } from '@playwright/test';
import type { Locator, Page } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc, mockCalls } from './support/mockIpc';

const SETTLE_MS = 700;

async function open(page: Page, planets = FIXTURE_PLANETS): Promise<void> {
  await installMockIpc(page, { planets });
  await page.goto('/');
  await expect(page.getByRole('option')).toHaveCount(planets.length);
  await expect(page.locator('[data-orbit-host] canvas')).toBeVisible();
}

async function activeText(page: Page): Promise<string> {
  const listbox = page.getByRole('listbox');
  const id = await listbox.getAttribute('aria-activedescendant');
  if (id === null) return '';
  return (await page.locator(`[id="${id}"]`).textContent()) ?? '';
}

/** The orbit redraws its "now" marker when the minute changes, which is correct. A comparison of two shots that
 * must be identical therefore starts only when the next minute boundary is further away than the whole window. */
const QUIET_WINDOW_MS = 6_000;
const MINUTE_MS = 60_000;
async function waitForQuietMinute(page: Page): Promise<void> {
  const remaining = MINUTE_MS - (Date.now() % MINUTE_MS);
  if (remaining < QUIET_WINDOW_MS) {
    await page.waitForTimeout(remaining + 100);
  }
}

async function canvasShot(page: Page): Promise<Buffer> {
  return page.locator('[data-orbit-host] canvas').screenshot();
}

/** Finds a point over the planet by probing in the page, then moves the real pointer there. */
/** Puts the pointer on a planet. The dev build tells where the planet is now; it drifts a little between the
 * lookup and the move, so the lookup repeats until the tooltip shows. */
async function hoverPlanet(page: Page, host: Locator, title: string, planetId: string): Promise<boolean> {
  const tip = page.getByText(title, { exact: true }).and(page.locator('[aria-hidden="true"]'));
  for (let attempt = 0; attempt < 5; attempt += 1) {
    const point = await page.evaluate((id) => window.__orbitDebug?.planetPoint(id) ?? null, planetId);
    const box = await host.boundingBox();
    if (point === null || box === null) return false;
    await page.mouse.move(box.x + point.x, box.y + point.y);
    if (await tip.isVisible()) return true;
    await page.waitForTimeout(100);
  }
  return tip.isVisible();
}

test.describe('orbit', () => {
  test('focusing the orbit lets left/right walk a ring and up/down change ring', async ({ page }) => {
    await open(page);
    await page.getByRole('listbox', { name: 'Planets' }).focus();
    await expect(page.getByRole('listbox')).toBeFocused();
    const seen = new Set<string>();
    for (let i = 0; i < FIXTURE_PLANETS.length * 2; i += 1) {
      seen.add(await activeText(page));
      await page.keyboard.press('ArrowRight');
    }
    expect(seen.size).toBeGreaterThan(1);
    const start = await activeText(page);
    await page.keyboard.press('ArrowDown');
    const down = await activeText(page);
    await page.keyboard.press('ArrowUp');
    const back = await activeText(page);
    const ring = (text: string): string => text.split(', ')[1] ?? '';
    expect(ring(down)).not.toBe(ring(start));
    expect(ring(back)).toBe(ring(start));
  });

  test('Enter sends the activation command for the focused planet', async ({ page }) => {
    await open(page);
    await page.getByRole('listbox', { name: 'Planets' }).focus();
    await page.keyboard.press('ArrowRight');
    const focused = await activeText(page);
    await page.keyboard.press('Enter');
    await expect.poll(async () => (await mockCalls(page)).filter((c) => c.cmd === 'planet_activate').length).toBe(1);
    const call = (await mockCalls(page)).find((c) => c.cmd === 'planet_activate');
    const title = focused.split(',')[0] ?? '';
    const expected = FIXTURE_PLANETS.find((p) => p.title === title)?.id;
    expect(JSON.stringify(call?.args)).toContain(expected);
  });

  test('Shift+Enter opens the action menu and Esc closes it', async ({ page }) => {
    await open(page);
    await page.getByRole('listbox', { name: 'Planets' }).focus();
    await page.keyboard.press('ArrowRight');
    await page.keyboard.press('Shift+Enter');
    await expect(page.getByRole('menuitem', { name: 'Open' })).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(page.getByRole('menu')).toHaveCount(0);
    await expect(page.getByRole('listbox')).toBeFocused();
  });

  test('Esc leaves the orbit', async ({ page }) => {
    await open(page);
    await page.getByRole('listbox', { name: 'Planets' }).focus();
    await expect(page.getByRole('listbox')).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(page.getByRole('listbox')).not.toBeFocused();
  });

  test('the mirror labels planets with title, subtitle, badge and urgency', async ({ page }) => {
    await open(page);
    await expect(page.getByRole('option', { name: 'Build, favorites, badge 1, urgent' })).toHaveCount(1);
    await expect(page.locator('[data-orbit-host]')).toHaveAttribute('aria-hidden', 'true');
    await expect(page.locator('[role="status"]').filter({ hasText: 'added' })).toHaveCount(0);
  });

  test('hover pauses the orbit', async ({ page }) => {
    const single = [{ id: 'apps:one', providerId: 'apps', orbit: 'favorites', title: 'Solo', subtitle: 'favorites', glyph: 'orbit' }] as const;
    await open(page, single);
    const host = page.locator('[data-orbit-host]');
    const found = await hoverPlanet(page, host, 'Solo', 'apps:one');
    expect(found).toBe(true);
    const tip = page.getByText('Solo', { exact: true }).and(page.locator('[aria-hidden="true"]'));
    const before = await tip.boundingBox();
    expect(before).not.toBeNull();
    await page.waitForTimeout(SETTLE_MS);
    const after = await tip.boundingBox();
    expect(after).not.toBeNull();
    expect(Math.abs((after?.x ?? 0) - (before?.x ?? 0))).toBeLessThan(0.5);
    expect(Math.abs((after?.y ?? 0) - (before?.y ?? 0))).toBeLessThan(0.5);
  });

  test('orbit moves when idle in motion mode', async ({ page }) => {
    const single = [{ id: 'apps:one', providerId: 'apps', orbit: 'favorites', title: 'Solo', subtitle: 'favorites', glyph: 'orbit' }] as const;
    await open(page, single);
    await page.mouse.move(0, 0);
    const first = await canvasShot(page);
    await page.waitForTimeout(3000);
    const second = await canvasShot(page);
    expect(second.equals(first)).toBe(false);
  });

  test('reduced motion keeps planets static', async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await open(page);
    await waitForQuietMinute(page);
    await page.waitForTimeout(SETTLE_MS);
    const first = await canvasShot(page);
    await page.waitForTimeout(3000);
    const second = await canvasShot(page);
    expect(second.equals(first)).toBe(true);
  });

  test('a static orbit requests no animation frames', async ({ page }) => {
    await page.addInitScript(() => {
      const counted = window as Window & { frameRequests?: number };
      const request = window.requestAnimationFrame.bind(window);
      counted.frameRequests = 0;
      window.requestAnimationFrame = (callback) => {
        counted.frameRequests = (counted.frameRequests ?? 0) + 1;
        return request(callback);
      };
    });
    const count = (): Promise<number> =>
      page.evaluate(() => (window as Window & { frameRequests?: number }).frameRequests ?? 0);
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await open(page);
    await page.waitForTimeout(3000);
    const before = await count();
    expect(before).toBeGreaterThan(0);
    await page.waitForTimeout(1000);
    expect(await count()).toBe(before);
  });
});
