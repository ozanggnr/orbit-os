// UI-5 screenshot capture (not an assertion suite). Runs only when UI5_DIR is set, e.g.
//   UI5_DIR=docs/design/screens/ui5/before pnpm exec playwright test orbit-ui5-capture --project=orbit
// All data is synthetic mocked IPC (tests/e2e/support/mockIpc.ts); no real desktop content is touched.
import { mkdirSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc } from './support/mockIpc';
import type { MockPlanet } from './support/mockIpc';

const OUT = process.env['UI5_DIR'];
const THEMES = ['dark', 'light'] as const;
const VIEWPORTS = [
  { name: '1920', width: 1920, height: 1080 },
  { name: '1440', width: 1440, height: 900 },
] as const;

test.skip(OUT === undefined, 'set UI5_DIR to capture');

function shot(name: string): string {
  mkdirSync(OUT ?? '.', { recursive: true });
  return `${OUT}/${name}.png`;
}

function richPlanets(): readonly MockPlanet[] {
  const now = Date.now();
  return [
    ...FIXTURE_PLANETS,
    { id: 'git:orbit-os', providerId: 'git', orbit: 'projects', title: 'orbit-os', subtitle: 'v2 · 2 modified', badge: '2', weight: 0.95 },
    { id: 'claude:s1', providerId: 'claude', orbit: 'now', title: 'Visual system pass', subtitle: 'orbit-os', weight: 0.9 },
    { id: 'folders:proj', providerId: 'folders', orbit: 'tools', title: 'Projects', subtitle: 'Desktop', weight: 0.6 },
    { id: 'skills:tdd', providerId: 'skills', orbit: 'skills', title: 'tdd-workflow', subtitle: 'testing', weight: 0.5 },
    { id: 'calendar:standup', providerId: 'calendar', orbit: 'day', title: 'Morning Standup', subtitle: 'Room 4B', badge: '15m', weight: 0.85, startsAt: now + 15 * 60_000, endsAt: now + 45 * 60_000 },
    { id: 'calendar:review', providerId: 'calendar', orbit: 'day', title: 'Design review', subtitle: 'Room 2A', weight: 0.6, startsAt: now + 3 * 3_600_000, endsAt: now + 4 * 3_600_000 },
  ];
}

const DOCK_SNAPSHOT = {
  items: [
    { key: 'apps:code', planetId: 'apps:code', label: 'VS Code', iconKey: null, pinned: true, running: true, active: true, windows: [
      { id: 'win:1-0', title: 'orbit-os - Visual Studio Code', active: true, minimized: false },
      { id: 'win:1-1', title: 'docs - Visual Studio Code', active: false, minimized: false },
    ] },
    { key: 'apps:term', planetId: 'apps:term', label: 'Terminal', iconKey: null, pinned: true, running: true, active: false, windows: [
      { id: 'win:1-2', title: 'PowerShell - orbit-os', active: false, minimized: false },
    ] },
    { key: 'apps:browser', planetId: 'apps:browser', label: 'Browser', iconKey: null, pinned: true, running: false, active: false, windows: [] },
    { key: 'exe:0123456789abcdef', planetId: null, label: 'Notepad', iconKey: null, pinned: false, running: true, active: false, windows: [
      { id: 'win:1-3', title: 'Release notes.txt - Notepad', active: false, minimized: false },
    ] },
  ],
  separatorIndex: 3,
  battery: { percent: 84, charging: true },
};

const NOTES = [
  { id: 'n1', body: 'Release checklist\nVerify island tabs', createdAt: 1000, updatedAt: 3000 },
  { id: 'n2', body: 'Ideas\nDay ring labels', createdAt: 1000, updatedAt: 2000 },
];
const TODOS = [
  { id: 't1', text: 'Verify focus return', done: false, createdAt: 3000, source: 'local' as const },
  { id: 't2', text: 'Write the release notes', done: false, createdAt: 2000, source: 'local' as const },
  { id: 't3', text: 'Update the dependency list', done: true, createdAt: 1000, source: 'local' as const },
];

async function settle(page: Page, ms = 1800): Promise<void> {
  await page.waitForTimeout(ms);
}

for (const theme of THEMES) {
  for (const vp of VIEWPORTS) {
    const tag = `${theme}-${vp.name}`;
    test.describe(`main ${tag}`, () => {
      test.use({ viewport: { width: vp.width, height: vp.height } });

      test('orbit with hub and galaxy', async ({ page }) => {
        await installMockIpc(page, { planets: richPlanets(), theme });
        await page.goto('/');
        await expect(page.getByRole('option').first()).toBeVisible();
        await settle(page);
        await page.screenshot({ path: shot(`orbit-${tag}`) });
      });

      test('hub empty state', async ({ page }) => {
        await installMockIpc(page, { planets: FIXTURE_PLANETS, theme });
        await page.goto('/');
        await expect(page.getByRole('option').first()).toBeVisible();
        await settle(page);
        await page.screenshot({ path: shot(`hub-empty-${tag}`) });
      });

      test('command palette', async ({ page }) => {
        await installMockIpc(page, { planets: richPlanets(), theme });
        await page.goto('/');
        await expect(page.getByRole('option').first()).toBeVisible();
        await page.getByRole('listbox', { name: 'Planets' }).focus();
        await page.keyboard.press('/');
        await expect(page.getByRole('combobox', { name: 'Search planets' })).toBeVisible();
        await settle(page, 600);
        await page.screenshot({ path: shot(`palette-${tag}`) });
        await page.keyboard.type('te');
        await settle(page, 400);
        await page.screenshot({ path: shot(`palette-query-${tag}`) });
      });

      test('onboarding steps', async ({ page }) => {
        await installMockIpc(page, { planets: FIXTURE_PLANETS, theme, onboardingCompleted: false });
        await page.goto('/');
        await settle(page, 700);
        await page.screenshot({ path: shot(`onboarding-1-${tag}`) });
        await page.getByRole('button', { name: 'Use Orbit as my desktop' }).click();
        await expect(page.getByRole('heading', { name: 'Choose your apps' })).toBeVisible();
        await page.getByRole('button', { name: 'Terminal' }).click();
        await settle(page, 500);
        await page.screenshot({ path: shot(`onboarding-2-${tag}`) });
      });

      test('settings sections', async ({ page }) => {
        await installMockIpc(page, { planets: richPlanets(), theme });
        await page.goto('/');
        await expect(page.getByRole('option').first()).toBeVisible();
        await page.getByRole('button', { name: 'Settings' }).click();
        await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
        await settle(page, 700);
        await page.screenshot({ path: shot(`settings-top-${tag}`) });
        const sections = page.locator('main section[aria-labelledby]');
        const count = await sections.count();
        for (let i = 0; i < count; i += 1) {
          const id = (await sections.nth(i).getAttribute('aria-labelledby')) ?? `s${i}`;
          await sections.nth(i).scrollIntoViewIfNeeded();
          await sections.nth(i).screenshot({ path: shot(`${id}-${tag}`) });
        }
      });
    });
  }

  test.describe(`island ${theme}`, () => {
    test.use({ viewport: { width: 640, height: 320 } });
    const open = async (page: Page, opts: { empty?: boolean; delay?: number; error?: string } = {}): Promise<void> => {
      await installMockIpc(page, {
        planets: opts.empty ? FIXTURE_PLANETS : richPlanets(),
        theme,
        notes: opts.empty ? [] : NOTES,
        todos: opts.empty ? [] : TODOS,
        ...(opts.delay === undefined ? {} : { planetsDelayMs: opts.delay }),
        ...(opts.error === undefined ? {} : { planetsError: opts.error }),
      });
      await page.goto('/?surface=island');
      await expect(page.getByTestId('island-pill')).toBeVisible();
    };
    const TABS = ['Workbench', 'Calendar', 'Search', 'Notes', 'Tasks'] as const;

    test('collapsed and hovered', async ({ page }) => {
      await open(page);
      await settle(page, 500);
      await page.screenshot({ path: shot(`island-collapsed-${theme}`) });
      await page.getByTestId('island-pill').hover();
      await settle(page, 700);
      await page.screenshot({ path: shot(`island-hover-${theme}`) });
    });

    for (const empty of [false, true]) {
      test(`expanded tabs ${empty ? 'empty' : 'filled'}`, async ({ page }) => {
        await open(page, { empty });
        await page.getByTestId('island-pill').click();
        await expect(page.getByTestId('island-expanded')).toHaveAttribute('data-open', 'true');
        for (const tab of TABS) {
          await page.getByRole('tab', { name: tab }).click();
          await settle(page, 600);
          await page.screenshot({ path: shot(`island-${tab.toLowerCase()}-${empty ? 'empty' : 'filled'}-${theme}`) });
        }
      });
    }

    test('loading and error', async ({ page }) => {
      await open(page, { delay: 8000 });
      await page.getByTestId('island-pill').click();
      await settle(page, 700);
      await page.screenshot({ path: shot(`island-workbench-loading-${theme}`) });
      await page.goto('about:blank');
      await open(page, { error: 'Provider refresh failed' });
      await page.getByTestId('island-pill').click();
      await settle(page, 700);
      await page.screenshot({ path: shot(`island-workbench-error-${theme}`) });
    });
  });

  test.describe(`dock ${theme}`, () => {
    test.use({ viewport: { width: 960, height: 228 } });
    const open = async (page: Page, empty = false): Promise<void> => {
      await installMockIpc(page, {
        planets: [],
        theme,
        dockSnapshot: empty ? { items: [], separatorIndex: null, battery: null } : DOCK_SNAPSHOT,
      });
      await page.goto('/?surface=dock');
      await expect(page.getByTestId('dock-bar')).toBeVisible();
      await settle(page, 600);
    };

    test('idle, hovered, card, context menu, empty', async ({ page }) => {
      await open(page);
      await page.screenshot({ path: shot(`dock-idle-${theme}`) });
      const code = page.getByTestId('dock-item-apps:code');
      const box = await code.boundingBox();
      await page.mouse.move(box!.x + box!.width / 2, box!.y + box!.height / 2);
      await settle(page, 500);
      await page.screenshot({ path: shot(`dock-hover-${theme}`) });
      await page.waitForTimeout(500);
      if (!(await page.getByTestId('dock-window-card').isVisible())) await code.click();
      await expect(page.getByTestId('dock-window-card')).toBeVisible();
      await settle(page, 500);
      await page.screenshot({ path: shot(`dock-card-${theme}`) });
      await page.keyboard.press('Escape');
      await page.getByTestId('dock-item-apps:browser').click({ button: 'right' });
      await settle(page, 400);
      await page.screenshot({ path: shot(`dock-menu-${theme}`) });
      await open(page, true);
      await page.screenshot({ path: shot(`dock-empty-${theme}`) });
    });
  });

  test.describe(`composite ${theme}`, () => {
    test.use({ viewport: { width: 1920, height: 1080 } });
    test('island plus dock over orbit', async ({ page }) => {
      const base = 'http://localhost:4173';
      await installMockIpc(page, {
        planets: richPlanets(),
        theme,
        notes: NOTES,
        todos: TODOS,
        dockSnapshot: DOCK_SNAPSHOT,
      });
      await page.setContent(`<!doctype html><html style="color-scheme:${theme}"><body style="margin:0;background:#000;overflow:hidden">
        <iframe src="${base}/" style="position:absolute;inset:0;width:1920px;height:1080px;border:0"></iframe>
        <iframe src="${base}/?surface=island" style="position:absolute;left:640px;top:0;width:640px;height:320px;border:0;background:transparent"></iframe>
        <iframe src="${base}/?surface=dock" style="position:absolute;left:480px;top:852px;width:960px;height:228px;border:0;background:transparent"></iframe></body>`);
      await settle(page, 3000);
      await page.screenshot({ path: shot(`composite-${theme}`) });
    });
  });
}
