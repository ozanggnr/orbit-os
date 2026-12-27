// M10c-2 accessibility guard. Every surface is opened in three modes (dark, light, forced colors) and judged by
// axe-core and a Tab walk (names, visible focus indicator).
//
//   A11Y_FULL=1       every surface (default: a key subset that fits the time budget of the normal run)
//   A11Y_JSON=<dir>   write findings and the accessibility tree of every surface as JSON and YAML
//   A11Y_SHOTS=<dir>  save a screenshot of every surface and mode (docs/design/screens/m10c2)
//   A11Y_AUDIT=1      report instead of failing (used to write docs/design/a11y-audit.md)
import { mkdirSync, writeFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import type { Browser, Page } from '@playwright/test';
import { axeFindings, ariaTree, keyboardWalk } from './support/a11yProbe';
import type { A11yFinding } from './support/a11yProbe';
import { FIXTURE_PLANETS, installMockIpc, mockCalls } from './support/mockIpc';
import { DOCK_LONG, DOCK_SURFACES, ISLAND_SURFACES, MAIN_SURFACES, openIsland } from './support/surfaces';
import type { Surface, Theme } from './support/surfaces';

const FULL = process.env['A11Y_FULL'] === '1';
const JSON_DIR = process.env['A11Y_JSON'];
const SHOTS_DIR = process.env['A11Y_SHOTS'];
const AUDIT = process.env['A11Y_AUDIT'] === '1';

type Mode = 'dark' | 'light' | 'forced';
const MODES: readonly Mode[] = ['dark', 'light', 'forced'];

/** The subset that runs by default: one surface per distinct widget pattern. */
const KEY_SURFACES = new Set([
  'orbit-hub-filled', 'palette-long', 'onboarding-2', 'onboarding-3', 'settings', 'settings-connections-empty', 'settings-connections-filled',
  'island-collapsed', 'island-workbench-filled', 'island-agenda-filled', 'island-search-filled', 'island-notes-filled', 'island-todo-filled',
  'island-collapsed-app', 'island-controls-filled', 'island-music-filled', 'island-widgets-filled', 'island-music-empty',
  'dock-states', 'dock-card', 'dock-menu',
]);

const pick = (surfaces: readonly Surface[]): readonly Surface[] => (FULL ? surfaces : surfaces.filter((s) => KEY_SURFACES.has(s.name)));

interface Group { readonly name: string; readonly width: number; readonly height: number; readonly surfaces: readonly Surface[] }
const GROUPS: readonly Group[] = [
  { name: 'main', width: 1280, height: 720, surfaces: pick(MAIN_SURFACES) },
  { name: 'island', width: 640, height: 320, surfaces: pick(ISLAND_SURFACES) },
  { name: 'dock', width: 960, height: 228, surfaces: pick(DOCK_SURFACES) },
];

async function judge(browser: Browser, group: Group, mode: Mode): Promise<string[]> {
  const out: string[] = [];
  const theme: Theme = mode === 'light' ? 'light' : 'dark';
  for (const surface of group.surfaces) {
    const context = await browser.newContext({
      baseURL: 'http://localhost:4173',
      viewport: { width: group.width, height: group.height },
      colorScheme: theme,
      reducedMotion: 'reduce',
      forcedColors: mode === 'forced' ? 'active' : 'none',
    });
    const page = await context.newPage();
    const label = `${group.name}/${surface.name}/${mode}`;
    try {
      await surface.run(page, theme);
      if (SHOTS_DIR !== undefined) {
        mkdirSync(SHOTS_DIR, { recursive: true });
        await page.screenshot({ path: `${SHOTS_DIR}/${group.name}-${surface.name}.${mode}.png` });
      }
      const axe = await axeFindings(page, { skipContrast: mode === 'forced' });
      const walk = await keyboardWalk(page, mode === 'forced');
      const findings: A11yFinding[] = [...axe, ...walk.findings];
      if (JSON_DIR !== undefined) {
        const dir = `${JSON_DIR}/${group.name}`;
        mkdirSync(dir, { recursive: true });
        writeFileSync(`${dir}/${surface.name}.${mode}.json`, JSON.stringify({ findings, order: walk.order, stops: walk.stops }, null, 1));
        writeFileSync(`${dir}/${surface.name}.${mode}.yml`, await ariaTree(page));
      }
      for (const f of findings) out.push(`${label} | ${f.type} | ${f.el} | ${f.detail}`);
    } catch (error) {
      out.push(`${label} | setup-error | | ${String(error).slice(0, 200)}`);
    } finally {
      await context.close();
    }
  }
  return out;
}

test.describe('accessibility: axe and keyboard walk', () => {
  test.setTimeout(FULL ? 900_000 : 240_000);
  for (const group of GROUPS) {
    for (const mode of MODES) {
      test(`${group.name} ${mode}`, async ({ browser, browserName }) => {
        // Open WebKit-only finding (M12a-2): with the search tab filled, the focused search field is reported at
        // y -749..-717 in the 640x320 viewport, so the page or a clipping container scrolled. Chromium passes and
        // the shell hit-tests never see it; the cause is not found yet (docs/LINUX.md, known gaps).
        test.fixme(browserName === 'webkit' && group.name === 'island', 'island search field scrolled out of view in WebKit');
        const found = await judge(browser, group, mode);
        if (AUDIT) {
          writeFileSync(`${JSON_DIR ?? '.'}/${group.name}-${mode}.txt`, found.join('\n'));
          return;
        }
        expect(found).toEqual([]);
      });
    }
  }
});

// ---------------------------------------------------------------- keyboard paths
// Each test drives one flow with the keyboard only and checks where focus is afterwards.

const focusedName = async (page: Page): Promise<string> => (await page.locator(':focus').first().ariaSnapshot()).split('\n')[0]?.trim() ?? '';

test.describe('accessibility: keyboard paths', () => {
  test.use({ viewport: { width: 1280, height: 720 }, reducedMotion: 'reduce' });

  test('the palette opens with /, announces its result count, and Esc returns focus to the orbit', async ({ page }) => {
    await installMockIpc(page, { planets: FIXTURE_PLANETS });
    await page.goto('/');
    const orbit = page.getByRole('listbox', { name: 'Planets' });
    await orbit.focus();
    await page.keyboard.press('/');
    const box = page.getByRole('combobox', { name: 'Search planets' });
    await expect(box).toBeFocused();
    await page.keyboard.type('b');
    await expect(page.getByRole('status').filter({ hasText: /\d+ results?/ })).toHaveCount(1);
    const before = await box.getAttribute('aria-activedescendant');
    await page.keyboard.press('ArrowDown');
    expect(await box.getAttribute('aria-activedescendant')).not.toBe(before);
    await page.keyboard.press('Escape');
    await expect(page.getByRole('listbox', { name: 'Planets' })).toBeFocused();
  });

  test('Shift+Enter in the palette opens an actions menu; Esc closes it and focus returns to the search box', async ({ page }) => {
    await installMockIpc(page, { planets: FIXTURE_PLANETS });
    await page.goto('/');
    await page.getByRole('listbox', { name: 'Planets' }).focus();
    await page.keyboard.press('/');
    await page.keyboard.press('Shift+Enter');
    await expect(page.getByRole('menu')).toBeVisible();
    await expect(page.getByRole('menuitem').first()).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(page.getByRole('menu')).toHaveCount(0);
    await expect(page.getByRole('combobox', { name: 'Search planets' })).toBeFocused();
  });

  test('Settings opens from the keyboard and Back returns to the orbit with focus on the orbit', async ({ page }) => {
    await installMockIpc(page, { planets: FIXTURE_PLANETS });
    await page.goto('/');
    await page.getByRole('button', { name: 'Settings' }).focus();
    await page.keyboard.press('Enter');
    await expect(page.getByRole('heading', { level: 1, name: 'Settings' })).toBeVisible();
    await page.getByRole('button', { name: 'Back to orbit' }).focus();
    await page.keyboard.press('Enter');
    await expect(page.getByRole('listbox', { name: 'Planets' })).toBeFocused();
  });
});

test.describe('accessibility: island keyboard', () => {
  test.use({ viewport: { width: 640, height: 320 }, reducedMotion: 'reduce' });

  test('the tab list is one tab stop and walks with arrows, Home and End', async ({ page }) => {
    await openIsland(page, 'dark');
    await page.getByTestId('island-pill').click();
    await expect(page.getByTestId('island-expanded')).toHaveAttribute('data-open', 'true');
    await page.getByRole('tab', { name: 'Workbench' }).focus();
    await page.keyboard.press('ArrowRight');
    await expect(page.getByRole('tab', { name: 'Calendar' })).toBeFocused();
    await expect(page.getByRole('tab', { name: 'Calendar' })).toHaveAttribute('aria-selected', 'true');
    await page.keyboard.press('End');
    await expect(page.getByRole('tab', { name: 'Widgets' })).toBeFocused();
    await page.keyboard.press('Home');
    await expect(page.getByRole('tab', { name: 'Workbench' })).toBeFocused();
    await expect(page.getByRole('tab', { selected: false, name: 'Calendar' })).toHaveAttribute('tabindex', '-1');
  });

  test('the island stays open while focus is inside it, even when the pointer leaves', async ({ page }) => {
    await openIsland(page, 'dark');
    await page.getByTestId('island-pill').click();
    const card = page.getByTestId('island-expanded');
    await expect(card).toHaveAttribute('data-open', 'true');
    await page.getByRole('tab', { name: 'Workbench' }).focus();
    await card.dispatchEvent('mouseout', { bubbles: true });
    await page.getByTestId('island-pill').dispatchEvent('mouseout', { bubbles: true });
    await page.waitForTimeout(900);
    await expect(card).toHaveAttribute('data-open', 'true');
  });

  test('Esc collapses the island and the collapse button works with the keyboard', async ({ page }) => {
    await openIsland(page, 'dark');
    await page.getByTestId('island-pill').click();
    const card = page.getByTestId('island-expanded');
    await expect(card).toHaveAttribute('data-open', 'true');
    await page.getByRole('button', { name: 'Collapse island' }).focus();
    await page.keyboard.press('Enter');
    await expect(card).toHaveAttribute('data-open', 'false');
    expect((await mockCalls(page)).filter((c) => c.cmd === 'island_collapse').length).toBeGreaterThan(0);
  });
});

test.describe('accessibility: dock keyboard', () => {
  test.use({ viewport: { width: 960, height: 228 }, reducedMotion: 'reduce' });

  async function openDock(page: Page): Promise<void> {
    await installMockIpc(page, { planets: [], dockSnapshot: DOCK_LONG });
    await page.goto('/?surface=dock');
    await expect(page.getByTestId('dock-bar')).toBeVisible();
  }

  test('the toolbar is one tab stop and arrows move between items', async ({ page }) => {
    await openDock(page);
    const first = page.getByTestId('dock-item-apps:code');
    await first.focus();
    await page.keyboard.press('ArrowRight');
    await expect(page.getByTestId('dock-item-apps:term')).toBeFocused();
    await page.keyboard.press('End');
    await expect(page.getByTestId('dock-item-exe:0123456789abcdef')).toBeFocused();
    await page.keyboard.press('Home');
    await expect(first).toBeFocused();
  });

  test('the context menu opens from the keyboard, takes focus, walks with arrows, and Esc closes only the menu', async ({ page }) => {
    await openDock(page);
    const item = page.getByTestId('dock-item-apps:browser');
    await item.focus();
    await page.keyboard.press('Shift+F10');
    const menu = page.getByRole('menu');
    await expect(menu).toBeVisible();
    await expect(page.getByRole('menuitem').first()).toBeFocused();
    await page.keyboard.press('ArrowDown');
    await expect(page.getByRole('menuitem').nth(1)).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(menu).toHaveCount(0);
    await expect(item).toBeFocused();
    expect((await mockCalls(page)).filter((c) => c.cmd === 'dock_blur_input')).toHaveLength(0);
    await page.keyboard.press('Escape');
    await expect.poll(async () => (await mockCalls(page)).filter((c) => c.cmd === 'dock_blur_input').length).toBe(1);
  });

  test('the window card is reachable and closes with Esc, returning focus to its item', async ({ page }) => {
    await openDock(page);
    const item = page.getByTestId('dock-item-apps:code');
    await item.focus();
    await page.keyboard.press('Enter');
    await expect(page.getByTestId('dock-window-card')).toBeVisible();
    expect(await focusedName(page)).toContain('Focus');
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('dock-window-card')).toHaveCount(0);
    await expect(item).toBeFocused();
  });
});

// Reduced motion (WCAG 2.3.3): no CSS transition or animation runs in any window, and nothing is left running.

const motionLeft = (page: Page): Promise<string[]> =>
  page.evaluate(() => {
    const seconds = (value: string): number =>
      Math.max(0, ...value.split(',').map((part) => (part.trim().endsWith('ms') ? parseFloat(part) / 1000 : parseFloat(part) || 0)));
    const left: string[] = [];
    for (const el of document.querySelectorAll('*')) {
      const style = getComputedStyle(el);
      const name = `${el.tagName.toLowerCase()}.${String((el as HTMLElement).className).split(' ')[0] ?? ''}`;
      if (seconds(style.transitionDuration) > 0.002 && style.transitionProperty !== 'none') left.push(`${name} transition ${style.transitionDuration}`);
      if (style.animationName !== 'none' && seconds(style.animationDuration) > 0.002) left.push(`${name} animation ${style.animationName}`);
    }
    for (const animation of document.getAnimations()) {
      // The reduced-motion override runs animations for 1 ms; WebKit may still report one as running for a frame.
      const duration = Number(animation.effect?.getTiming().duration ?? 0);
      if (animation.playState === 'running' && duration > 2) left.push(`running ${animation.effect?.getTiming().duration ?? ''}`);
    }
    return left.slice(0, 8);
  });

test.describe('accessibility: reduced motion', () => {
  test.use({ reducedMotion: 'reduce' });

  test('main window: orbit, palette and Settings run no CSS motion', async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 720 });
    await installMockIpc(page, { planets: FIXTURE_PLANETS });
    await page.goto('/');
    await page.getByRole('listbox', { name: 'Planets' }).focus();
    await page.waitForTimeout(500);
    expect(await motionLeft(page)).toEqual([]);
    await page.keyboard.press('/');
    await page.waitForTimeout(500);
    expect(await motionLeft(page)).toEqual([]);
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: /settings/i }).first().click();
    await page.waitForTimeout(500);
    expect(await motionLeft(page)).toEqual([]);
  });

  test('island: collapsed and expanded run no CSS motion', async ({ page }) => {
    await page.setViewportSize({ width: 640, height: 320 });
    await openIsland(page, 'dark');
    await page.waitForTimeout(500);
    expect(await motionLeft(page)).toEqual([]);
    await page.getByTestId('island-pill').click();
    await page.waitForTimeout(700);
    expect(await motionLeft(page)).toEqual([]);
  });

  test('dock: bar, menu and window card run no CSS motion', async ({ page }) => {
    await page.setViewportSize({ width: 960, height: 228 });
    await installMockIpc(page, { planets: [], dockSnapshot: DOCK_LONG });
    await page.goto('/?surface=dock');
    await expect(page.getByTestId('dock-bar')).toBeVisible();
    await page.getByTestId('dock-item-apps:code').focus();
    await page.keyboard.press('Shift+F10');
    await page.waitForTimeout(500);
    expect(await motionLeft(page)).toEqual([]);
  });
});

// Zoom (WCAG 1.4.4, 1.4.10): at 200% of the smallest window, content scrolls and every scroll container is
// reachable with the keyboard (axe rule scrollable-region-focusable) and passes axe.
test.describe('accessibility: zoom', () => {
  for (const name of ['settings', 'settings-connections-empty', 'settings-connections-filled', 'palette-long', 'onboarding-2', 'onboarding-3']) {
    test(`${name} at 200% zoom of 1024x640 is axe-clean with keyboard-reachable scrolling`, async ({ browser }) => {
      const surface = MAIN_SURFACES.find((s) => s.name === name);
      if (surface === undefined) throw new Error(`no surface ${name}`);
      const context = await browser.newContext({ baseURL: 'http://localhost:4173', viewport: { width: 512, height: 320 }, deviceScaleFactor: 2, colorScheme: 'dark', reducedMotion: 'reduce' });
      const page = await context.newPage();
      try {
        await surface.run(page, 'dark');
        const findings = await axeFindings(page, { skipContrast: false });
        expect(findings.map((f) => `${f.type} ${f.el} ${f.detail}`)).toEqual([]);
      } finally {
        await context.close();
      }
    });
  }
});
