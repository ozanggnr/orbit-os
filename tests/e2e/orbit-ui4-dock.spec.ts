import { createRequire } from 'node:module';
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { installMockIpc, mockCalls } from './support/mockIpc';

const require = createRequire(import.meta.url);

interface AxeViolation {
  readonly id: string;
  readonly impact: string | null;
  readonly nodes: ReadonlyArray<{ readonly target: readonly string[] }>;
}

const SAMPLE_DOCK = {
  items: [
    {
      key: 'apps:code',
      planetId: 'apps:code',
      label: 'VS Code',
      iconKey: null,
      pinned: true,
      running: true,
      active: true,
      windows: [
        { id: 'win:1-0', title: 'orbit-os — Visual Studio Code', active: true, minimized: false },
        { id: 'win:1-1', title: 'docs — Visual Studio Code', active: false, minimized: false },
      ],
    },
    {
      key: 'apps:term',
      planetId: 'apps:term',
      label: 'Terminal',
      iconKey: null,
      pinned: true,
      running: true,
      active: false,
      windows: [{ id: 'win:1-2', title: 'PowerShell — orbit-os', active: false, minimized: false }],
    },
    {
      key: 'apps:browser',
      planetId: 'apps:browser',
      label: 'Browser',
      iconKey: null,
      pinned: true,
      running: false,
      active: false,
      windows: [],
    },
    {
      key: 'exe:0123456789abcdef',
      planetId: null,
      label: 'Notepad',
      iconKey: null,
      pinned: false,
      running: true,
      active: false,
      windows: [{ id: 'win:1-3', title: 'Release notes.txt — Notepad', active: false, minimized: false }],
    },
  ],
  separatorIndex: 3,
  battery: { percent: 84, charging: true },
};

async function openDock(
  page: Page,
  options?: {
    readonly theme?: 'dark' | 'light';
    readonly motion?: 'full' | 'reduced';
    readonly empty?: boolean;
  },
): Promise<void> {
  await installMockIpc(page, {
    planets: [],
    theme: options?.theme ?? 'dark',
    motion: options?.motion ?? 'full',
    dockSnapshot: options?.empty
      ? { items: [], separatorIndex: null, battery: null }
      : SAMPLE_DOCK,
  });
  await page.setViewportSize({ width: 960, height: 228 });
  await page.goto('/?surface=dock');
  await expect(page.getByTestId('dock-bar')).toBeVisible();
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

test.describe('UI-4 bottom dock surface (?surface=dock)', () => {
  test('renders pinned apps, separator, running apps, battery, and empty state', async ({ page }) => {
    await openDock(page);
    await expect(page.getByTestId('dock-item-apps:code')).toHaveAttribute('data-active', 'true');
    await expect(page.getByTestId('dock-item-apps:browser')).toHaveAttribute('data-running', 'false');
    await expect(page.getByTestId('dock-item-exe:0123456789abcdef')).toHaveAttribute('data-pinned', 'false');
    await expect(page.getByRole('separator')).toHaveCount(2); // pinned/running + battery
    await expect(page.getByTestId('dock-battery')).toContainText('84%');

    await openDock(page, { empty: true });
    await expect(page.getByTestId('dock-empty')).toContainText('Dock is empty');
    await expect(page.getByTestId('dock-empty')).toContainText('Settings');
  });

  test('applies cosine-squared magnification on hover and disables it under reduced motion', async ({ page }) => {
    await openDock(page, { motion: 'full' });
    const codeBtn = page.getByTestId('dock-item-apps:code');
    const box = await codeBtn.boundingBox();
    expect(box).not.toBeNull();
    await page.mouse.move(box!.x + box!.width / 2, box!.y + box!.height / 2);
    await expect.poll(async () => await codeBtn.evaluate((el) => getComputedStyle(el).transform)).not.toBe('none');

    await openDock(page, { motion: 'reduced' });
    const codeReduced = page.getByTestId('dock-item-apps:code');
    const box2 = await codeReduced.boundingBox();
    await page.mouse.move(box2!.x + box2!.width / 2, box2!.y + box2!.height / 2);
    const transform = await codeReduced.evaluate((el) => getComputedStyle(el).transform);
    expect(transform).toBe('none');
  });

  test('opens window-list card, honors triangle-aim hysteresis, and runs Focus and Close actions', async ({ page }) => {
    await openDock(page);
    const codeBtn = page.getByTestId('dock-item-apps:code');
    const termBtn = page.getByTestId('dock-item-apps:term');
    // Multi-window app opens card immediately on click.
    await codeBtn.click();
    const card = page.getByTestId('dock-window-card');
    await expect(card).toBeVisible();
    await expect(card).toContainText('orbit-os — Visual Studio Code');
    await expect(card).toContainText('docs — Visual Studio Code');

    // Moving diagonally from VS Code toward its card keeps VS Code's card open even when grazing Terminal.
    const codeBox = (await codeBtn.boundingBox())!;
    const cardBox = (await card.boundingBox())!;
    await page.mouse.move(codeBox.x + codeBox.width / 2, codeBox.y + codeBox.height / 2);
    const termBox = (await termBtn.boundingBox())!;
    await page.mouse.move(termBox.x + 2, cardBox.y + cardBox.height - 2);
    await page.waitForTimeout(350);
    await expect(card).toContainText('orbit-os — Visual Studio Code');

    // Explicit Close button sends dock_close_window with opaque ID.
    await page.getByRole('button', { name: 'Close docs — Visual Studio Code' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'dock_close_window')).toBe(true);

    // Focus button sends dock_focus_window with opaque ID.
    await page.getByRole('button', { name: 'Focus orbit-os — Visual Studio Code' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'dock_focus_window')).toBe(true);
  });

  test('supports drag-reorder, context menu keep/unkeep, and toolbar keyboard navigation', async ({ page }) => {
    await openDock(page);
    // Drag-reorder Browser before VS Code.
    await page.getByTestId('dock-item-apps:browser').dragTo(page.getByTestId('dock-item-apps:code'));
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'dock_reorder')).toBe(true);

    // Context menu on running unpinned app offers Keep in dock + Close window.
    await page.getByTestId('dock-item-exe:0123456789abcdef').click({ button: 'right' });
    const menu = page.getByTestId('dock-context-menu');
    await expect(menu).toBeVisible();
    await menu.getByRole('menuitem', { name: 'Keep in dock' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'dock_pin')).toBe(true);

    // Toolbar roving keyboard nav + Esc returns focus via dock_blur_input.
    const firstBtn = page.getByRole('toolbar', { name: 'Orbit dock' }).getByRole('button').first();
    await firstBtn.focus();
    await page.keyboard.press('ArrowRight');
    const secondBtn = page.getByRole('toolbar', { name: 'Orbit dock' }).getByRole('button').nth(1);
    await expect(secondBtn).toBeFocused();
    await page.keyboard.press('Escape');
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'dock_blur_input')).toBe(true);
  });

  test('passes axe accessibility in dark and light themes with card open', async ({ page }) => {
    for (const theme of ['dark', 'light'] as const) {
      await openDock(page, { theme, motion: 'reduced' });
      await expect(page.locator('html')).toHaveAttribute('data-theme', theme);
      await page.getByTestId('dock-item-apps:code').click();
      await expect(page.getByTestId('dock-window-card')).toBeVisible();
      const violations = await runAxe(page, '[data-testid="dock-surface"]');
      expect(
        violations.map((v) => `${theme} ${v.id} (${v.impact}): ${v.nodes.map((n) => n.target.join(' ')).join(' | ')}`),
      ).toEqual([]);
    }
  });

  test('renders generated planet fallback with data: URL and no broken images when icon loading fails', async ({
    page,
  }) => {
    const withKeys = {
      ...SAMPLE_DOCK,
      items: SAMPLE_DOCK.items.map((item, idx) => ({ ...item, iconKey: `missing-icon-${idx}` })),
    };
    await installMockIpc(page, {
      planets: [],
      theme: 'dark',
      motion: 'reduced',
      dockSnapshot: withKeys,
    });
    await page.setViewportSize({ width: 960, height: 228 });
    await page.goto('/?surface=dock');
    await expect(page.getByTestId('dock-bar')).toBeVisible();

    // Every dock item must resolve to a valid, decoded data: image (never blob: or broken).
    await expect(page.locator('[data-testid="dock-bar"] img[data-app-image]')).toHaveCount(withKeys.items.length);
    const states = await page.evaluate(() =>
      Array.from(document.querySelectorAll<HTMLImageElement>('[data-testid="dock-bar"] img[data-app-image]')).map(
        (img) => ({
          src: img.src,
          complete: img.complete,
          naturalWidth: img.naturalWidth,
          naturalHeight: img.naturalHeight,
        }),
      ),
    );
    for (const img of states) {
      expect(img.src.startsWith('data:image/')).toBe(true);
      expect(img.src.startsWith('blob:')).toBe(false);
      expect(img.complete).toBe(true);
      expect(img.naturalWidth).toBeGreaterThan(0);
      expect(img.naturalHeight).toBeGreaterThan(0);
    }

    // Triggering an error event on an image swaps to the deterministic generated planet fallback without breaking.
    await page.evaluate(() => {
      const first = document.querySelector<HTMLImageElement>('[data-testid="dock-bar"] img[data-app-image]');
      first?.dispatchEvent(new Event('error'));
    });
    const firstFallback = page.locator('[data-testid="dock-bar"] img[data-app-image]').first();
    await expect(firstFallback).toHaveAttribute('data-app-image-fallback', 'true');
    const afterError = await firstFallback.evaluate((img: HTMLImageElement) => ({
      src: img.src,
      complete: img.complete,
      naturalWidth: img.naturalWidth,
    }));
    expect(afterError.src.startsWith('data:image/')).toBe(true);
    expect(afterError.complete).toBe(true);
    expect(afterError.naturalWidth).toBeGreaterThan(0);
  });
});
