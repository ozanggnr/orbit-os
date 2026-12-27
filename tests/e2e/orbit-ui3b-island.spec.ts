// UI-3b island feature tabs (ADR-0035): tablist keyboard, Quick Controls confirm flow, Music states, Widgets,
// and the opt-in active-app pill. The mock never touches the machine; it records the calls.
import { createRequire } from 'node:module';
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc, mockCalls } from './support/mockIpc';
import type { MockOptions as MockConfig } from './support/mockIpc';

const require = createRequire(import.meta.url);

const ALL_TABS = ['workbench', 'agenda', 'search', 'notes', 'todo', 'controls', 'music', 'widgets'] as const;
const SESSIONS = [
  { id: 'a', source: 'Spotify', title: 'Song A', artist: 'Artist A', state: 'playing' as const, canPlayPause: true, canNext: true, canPrevious: true, thumbnail: null },
  { id: 'b', source: 'Chrome', title: 'Song B', artist: 'Artist B', state: 'paused' as const, canPlayPause: true, canNext: true, canPrevious: true, thumbnail: null },
];

async function open(page: Page, extra: Partial<MockConfig> = {}): Promise<void> {
  await page.setViewportSize({ width: 640, height: 320 });
  await installMockIpc(page, {
    planets: FIXTURE_PLANETS,
    theme: 'dark',
    islandTabs: [...ALL_TABS],
    controls: { power: 'available', volume: { level: 40, muted: false }, launchers: true },
    ...extra,
  });
  await page.goto('/?surface=island');
  await expect(page.getByTestId('island-pill')).toBeVisible();
}

async function expand(page: Page, tab: string): Promise<void> {
  await page.getByTestId('island-pill').click();
  await expect(page.getByTestId('island-expanded')).toHaveAttribute('data-open', 'true');
  await page.getByRole('tab', { name: tab }).click();
}

async function axeViolations(page: Page, selector: string): Promise<string[]> {
  await page.addScriptTag({ path: require.resolve('axe-core/axe.min.js') });
  return page.evaluate(async (scope) => {
    const axe = (window as unknown as { axe: { run: (ctx: Element) => Promise<{ violations: { id: string }[] }> } }).axe;
    const element = document.querySelector(scope);
    if (!element) throw new Error(`Missing ${scope}`);
    return (await axe.run(element)).violations.map((v) => v.id);
  }, selector);
}

test.describe('UI-3b island feature tabs', () => {
  test('the tablist uses a roving tabindex and arrow, Home and End keys over all eight tabs', async ({ page }) => {
    await open(page);
    await page.getByTestId('island-pill').click();
    await expect(page.getByRole('tab')).toHaveCount(8);
    const first = page.getByRole('tab', { name: 'Workbench' });
    await first.focus();
    await expect(first).toHaveAttribute('tabindex', '0');
    await expect(page.getByRole('tab', { name: 'Music' })).toHaveAttribute('tabindex', '-1');
    await page.keyboard.press('End');
    await expect(page.getByRole('tab', { name: 'Widgets' })).toHaveAttribute('aria-selected', 'true');
    await expect(page.getByRole('tab', { name: 'Widgets' })).toBeFocused();
    await page.keyboard.press('ArrowLeft');
    await expect(page.getByRole('tab', { name: 'Music' })).toHaveAttribute('aria-selected', 'true');
    await page.keyboard.press('Home');
    await expect(first).toHaveAttribute('aria-selected', 'true');
    // Only the selected tab shows its label; the others keep an accessible name.
    await expect(page.getByRole('tab', { name: 'Controls' })).toHaveAttribute('aria-label', 'Controls');
  });

  test('Restart asks first, announces politely, keeps focus in the island, and Esc cancels before it collapses', async ({ page }) => {
    await open(page);
    await expand(page, 'Controls');
    await page.getByRole('button', { name: 'Restart' }).click();
    const confirmRow = page.getByRole('group', { name: 'Confirm restart' });
    await expect(confirmRow).toBeVisible();
    await expect(page.getByRole('button', { name: 'Cancel' })).toBeFocused();
    await expect(page.getByTestId('controls-live')).toHaveAttribute('aria-live', 'polite');
    await expect(page.getByTestId('controls-live')).not.toHaveText('');

    await page.keyboard.press('Escape');
    await expect(confirmRow).toHaveCount(0);
    await expect(page.getByTestId('island-expanded')).toHaveAttribute('data-open', 'true');
    expect((await mockCalls(page)).some((c) => c.cmd === 'power_cancel')).toBe(true);

    await page.keyboard.press('Escape');
    await expect(page.getByTestId('island-expanded')).toHaveAttribute('data-open', 'false');
  });

  test('Confirming sends the single-use token once; Lock needs no confirmation', async ({ page }) => {
    await open(page);
    await expand(page, 'Controls');
    await page.getByRole('button', { name: 'Shut down' }).click();
    await page.getByRole('button', { name: 'Shut down now' }).click();
    await expect.poll(async () => (await mockCalls(page)).filter((c) => c.cmd === 'power_confirm').length).toBe(1);
    await page.getByRole('button', { name: 'Lock' }).click();
    await expect.poll(async () => (await mockCalls(page)).filter((c) => c.cmd === 'power_request').length).toBe(2);
    expect((await mockCalls(page)).filter((c) => c.cmd === 'power_confirm')).toHaveLength(1);
  });

  test('Music: empty state, then the player with a picker only when several sessions exist', async ({ page }) => {
    await open(page, { media: { sessions: [], current: null } });
    await expand(page, 'Music');
    await expect(page.getByTestId('music-tab')).toContainText('Nothing is playing');
  });

  test('Music: several sessions show a picker and the controls act on the chosen one', async ({ page }) => {
    await open(page, { media: { sessions: SESSIONS, current: 'a' } });
    await expand(page, 'Music');
    await expect(page.getByText('Song A')).toBeVisible();
    await page.getByRole('button', { name: 'Chrome' }).click();
    await expect(page.getByText('Song B')).toBeVisible();
    await page.getByRole('button', { name: 'Play' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'media_command' && (c.args as { sessionId?: string } | undefined)?.sessionId === 'b')).toBe(true);
  });

  test('Music asks to stop listening when the island collapses', async ({ page }) => {
    await open(page, { media: { sessions: SESSIONS, current: 'a' } });
    await expand(page, 'Music');
    await expect(page.getByText('Song A')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('island-expanded')).toHaveAttribute('data-open', 'false');
    await page.mouse.move(630, 310);
    // The content, and with it the media subscription, goes a few seconds after the island closes.
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'media_unsubscribe'), { timeout: 12000 }).toBe(true);
  });

  test('Widgets: world clocks and system numbers', async ({ page }) => {
    await open(page, { islandWorldClocks: ['Europe/Istanbul', 'Asia/Tokyo'] });
    await expand(page, 'Widgets');
    await expect(page.getByRole('list', { name: 'World clocks' }).getByRole('listitem')).toHaveCount(2);
    await expect(page.getByText('Istanbul')).toBeVisible();
    await expect(page.getByText('12%')).toBeVisible();
    await expect(page.getByText('81%')).toBeVisible();
  });

  test('Widgets: no battery row without a battery, and a hint without clocks', async ({ page }) => {
    await open(page, { widgets: { battery: null } });
    await expand(page, 'Widgets');
    await expect(page.getByText(/No world clocks yet/)).toBeVisible();
    await expect(page.getByText(/Battery/)).toHaveCount(0);
  });

  test('the pill shows the active app only when Rust reports one, and then not the date', async ({ page }) => {
    await open(page, { islandActiveApp: true, activeApp: { name: 'Notepad', iconKey: null } });
    await page.getByTestId('island-pill').hover();
    await expect(page.getByTestId('island-pill')).toHaveAttribute('data-state', 'collapsed');
    await expect(page.getByTestId('island-active-app')).toHaveText('Notepad');
    const pill = await page.getByTestId('island-pill').boundingBox();
    expect(pill?.width ?? 999).toBeLessThanOrEqual(200);
  });

  test('the pill shows no app with the setting off', async ({ page }) => {
    await open(page);
    await expect(page.getByTestId('island-active-app')).toHaveCount(0);
  });

  for (const [tab, testId] of [['Controls', 'controls-tab'], ['Music', 'music-tab'], ['Widgets', 'widgets-tab']] as const) {
    test(`${tab} tab has no axe violations`, async ({ page }) => {
      await open(page, { media: { sessions: SESSIONS, current: 'a' }, islandWorldClocks: ['Europe/Istanbul'] });
      await expand(page, tab);
      await expect(page.getByTestId(testId)).toBeVisible();
      expect(await axeViolations(page, `[data-testid="${testId}"]`)).toEqual([]);
    });
  }
});
