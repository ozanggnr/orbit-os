import { createRequire } from 'node:module';
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc, mockCalls } from './support/mockIpc';
import type { MockPlanet } from './support/mockIpc';

const require = createRequire(import.meta.url);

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

function islandPlanets(): readonly MockPlanet[] {
  const now = Date.now();
  return [
    ...FIXTURE_PLANETS,
    { id: 'git:orbit-os', providerId: 'git', orbit: 'projects', title: 'orbit-os', subtitle: 'v2 · 2 modified', badge: '2', weight: 0.95 },
    { id: 'claude:s1', providerId: 'claude', orbit: 'now', title: 'UI-3 island implementation', subtitle: 'orbit-os', weight: 0.9 },
    { id: 'folders:proj', providerId: 'folders', orbit: 'tools', title: 'Projects', subtitle: 'Desktop', weight: 0.6 },
    { id: 'skills:tdd', providerId: 'skills', orbit: 'skills', title: 'tdd-workflow', subtitle: 'testing', weight: 0.5 },
    {
      id: 'calendar:standup',
      providerId: 'calendar',
      orbit: 'day',
      title: 'Morning Standup',
      subtitle: 'Room 4B',
      badge: '15m',
      weight: 0.85,
      startsAt: now + 15 * 60_000,
      endsAt: now + 45 * 60_000,
    },
  ];
}

async function openIsland(
  page: Page,
  options: { theme?: 'dark' | 'light'; motion?: 'full' | 'reduced'; includeCalendar?: boolean } = {},
): Promise<void> {
  await page.setViewportSize({ width: 640, height: 320 });
  const planets = options.includeCalendar === false
    ? islandPlanets().filter((p) => p.providerId !== 'calendar')
    : islandPlanets();
  await installMockIpc(page, {
    planets,
    theme: options.theme ?? 'dark',
    motion: options.motion ?? 'full',
    notes: [{ id: 'note-seed', body: 'Release checklist\nVerify island tabs', createdAt: 1000, updatedAt: 1000 }],
    todos: [{ id: 'todo-seed', text: 'Verify focus return', done: false, createdAt: 1000, source: 'local' }],
  });
  await page.goto('/?surface=island');
  await expect(page.getByTestId('island-pill')).toBeVisible();
}

test.describe('UI-3 top island surface (?surface=island)', () => {
  test('expands on click, renders the tabs, and supports keyboard tablist navigation + Esc collapse', async ({ page }) => {
    await openIsland(page);
    await page.getByTestId('island-pill').click();
    await expect(page.getByTestId('island-expanded')).toHaveAttribute('data-open', 'true');

    // Workbench tab (default)
    await expect(page.getByTestId('island-tab-workbench')).toBeVisible();
    await expect(page.getByRole('button', { name: /^orbit-os/ })).toBeVisible();
    await expect(page.getByRole('button', { name: /UI-3 island implementation/ })).toBeVisible();

    // Keyboard arrow navigation through tablist
    const wbTab = page.getByRole('tab', { name: 'Workbench' });
    await wbTab.focus();
    await page.keyboard.press('ArrowRight');
    await expect(page.getByRole('tab', { name: 'Calendar' })).toHaveAttribute('aria-selected', 'true');
    await expect(page.getByTestId('island-tab-agenda')).toContainText('Morning Standup');

    await page.getByRole('tab', { name: 'Tasks' }).click();
    await expect(page.getByTestId('island-tab-todo')).toContainText('Verify focus return');

    await page.keyboard.press('Escape');
    await expect(page.getByTestId('island-expanded')).toHaveAttribute('data-open', 'false');
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'island_collapse')).toBe(true);
  });

  test('Agenda empty state offers adding a calendar in Settings > Connections', async ({ page }) => {
    await openIsland(page, { includeCalendar: false });
    await page.getByTestId('island-pill').click();
    await page.getByRole('tab', { name: 'Calendar' }).click();
    await expect(page.getByTestId('island-tab-agenda')).toContainText('Add a calendar');
    await page.getByRole('button', { name: 'Open Connections' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'shell_open_settings_accounts')).toBe(true);
  });

  test('Search filters all planets, activates on Enter, and clears query on first Esc before collapsing', async ({ page }) => {
    await openIsland(page);
    await page.getByTestId('island-pill').click();
    await page.getByRole('tab', { name: 'Search' }).click();

    const input = page.getByRole('searchbox');
    await input.fill('orbit-os');
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'island_focus_input')).toBe(true);
    await expect(page.getByRole('option')).toHaveCount(2);

    await input.press('Enter');
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'planet_activate')).toBe(true);

    // First Esc clears query; second Esc collapses island.
    await input.press('Escape');
    await expect(input).toHaveValue('');
    await expect(page.getByTestId('island-expanded')).toHaveAttribute('data-open', 'true');
    await input.press('Escape');
    await expect(page.getByTestId('island-expanded')).toHaveAttribute('data-open', 'false');
  });

  test('Notes supports creating, autosaving, and inline delete confirmation', async ({ page }) => {
    await openIsland(page);
    await page.getByTestId('island-pill').click();
    await page.getByRole('tab', { name: 'Notes' }).click();

    await expect(page.getByRole('button', { name: 'Release checklist' })).toBeVisible();
    await page.getByRole('button', { name: 'New note' }).click();
    const editor = page.getByRole('textbox', { name: 'Note text' });
    await editor.fill('Sprint goals\nShip lean island');
    await editor.blur();

    await expect(page.getByRole('button', { name: 'Sprint goals' })).toBeVisible();
    await page.getByRole('button', { name: 'Delete note' }).click();
    await page.getByRole('button', { name: 'Confirm delete' }).click();
    await expect(page.getByRole('button', { name: 'Sprint goals' })).toHaveCount(0);
  });

  test('Tasks supports adding, completing, and clearing completed items', async ({ page }) => {
    await openIsland(page);
    await page.getByTestId('island-pill').click();
    await page.getByRole('tab', { name: 'Tasks' }).click();

    const input = page.getByRole('textbox', { name: 'Add a task' });
    await input.fill('Measure 60s release build');
    await page.getByRole('button', { name: 'Add', exact: true }).click();
    await expect(page.getByText('Measure 60s release build')).toBeVisible();

    const checkbox = page.getByRole('checkbox', { name: 'Measure 60s release build' });
    await checkbox.click();
    // Completed tasks are tucked away until asked for.
    await expect(page.getByText('Measure 60s release build')).toHaveCount(0);
    await page.getByRole('button', { name: 'Show completed' }).click();
    await expect(page.getByRole('button', { name: 'Clear completed' })).toBeVisible();
    await page.getByRole('button', { name: 'Clear completed' }).click();
    await expect(page.getByText('Measure 60s release build')).toHaveCount(0);
  });

  test('error state offers a Retry button that re-runs the existing planets_list command', async ({ page }) => {
    await page.setViewportSize({ width: 640, height: 320 });
    await installMockIpc(page, { planets: [], planetsError: 'Provider refresh failed' });
    await page.goto('/?surface=island');
    await page.getByTestId('island-pill').click();
    await expect(page.getByRole('alert')).toContainText('Could not load your workbench');
    const before = (await mockCalls(page)).filter((c) => c.cmd === 'planets_list').length;
    await page.getByRole('button', { name: 'Retry' }).click();
    await expect.poll(async () => (await mockCalls(page)).filter((c) => c.cmd === 'planets_list').length).toBeGreaterThan(before);
  });

  test('honors reduced motion and passes axe accessibility in dark and light themes', async ({ page }) => {
    for (const theme of ['dark', 'light'] as const) {
      await openIsland(page, { theme, motion: 'reduced' });
      await expect(page.locator('html')).toHaveAttribute('data-theme', theme);
      await expect(page.locator('html')).toHaveAttribute('data-motion', 'reduced');
      await page.getByTestId('island-pill').click();
      await expect(page.getByTestId('island-tab-workbench')).toBeVisible();
      const violations = await runAxe(page, '[data-testid="island-expanded"]');
      expect(
        violations.map((v) => `${theme} ${v.id} (${v.impact}): ${v.nodes.map((n) => n.target.join(' ')).join(' | ')}`),
      ).toEqual([]);
    }
  });
});
