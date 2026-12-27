import { createRequire } from 'node:module';
import { mkdirSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';

const require = createRequire(import.meta.url);
const SCREENS_DIR = 'docs/design/screens';
const THEMES = ['dark', 'light'] as const;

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

test.describe('component gallery', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/#gallery');
    await expect(page.getByRole('heading', { name: 'Orbit OS component gallery' })).toBeVisible();
  });

  for (const theme of THEMES) {
    test(`${theme} column has no axe violations, contrast included`, async ({ page }) => {
      const violations = await runAxe(page, `section[data-theme='${theme}']`);
      expect(violations.map((v) => `${v.id} (${v.impact}): ${v.nodes.map((n) => n.target.join(' ')).join(' | ')}`)).toEqual([]);
    });

    test(`${theme} column screenshot`, async ({ page }) => {
      mkdirSync(SCREENS_DIR, { recursive: true });
      await page.locator(`section[data-theme='${theme}']`).screenshot({ path: `${SCREENS_DIR}/gallery-${theme}.png` });
    });
  }

  test('reduced motion keeps dialogs working with crossfade only', async ({ page }) => {
    await page.evaluate(() => {
      document.documentElement.dataset['motion'] = 'reduced';
    });
    await page.getByRole('button', { name: 'Open dialog' }).first().click();
    await expect(page.getByRole('dialog', { name: 'Dialog title' })).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.getByRole('dialog')).toHaveCount(0);
  });
});
