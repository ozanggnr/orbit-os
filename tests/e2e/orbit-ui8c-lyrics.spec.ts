// UI-8c synced lyrics on the island Music tab (ADR-0040). Mock backend only: no network, no real player.
import { createRequire } from 'node:module';
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc, mockCalls } from './support/mockIpc';
import type { MockOptions as MockConfig } from './support/mockIpc';

const require = createRequire(import.meta.url);

const TABS = ['workbench', 'agenda', 'search', 'notes', 'todo', 'controls', 'music', 'widgets'] as const;
const SESSION = {
  id: 'a',
  source: 'Spotify',
  title: 'Song A',
  artist: 'Artist A',
  state: 'paused' as const,
  canPlayPause: true,
  canNext: true,
  canPrevious: true,
  thumbnail: null,
  durationMs: 240_000,
  positionMs: 12_000,
  ratePermille: 1000,
};
const LONG_LINE = 'A very long lyric line that keeps going and going so that it has to wrap onto a second row of the card';
const SYNCED = {
  kind: 'synced',
  lines: [
    { timeMs: 0, text: 'Opening line' },
    { timeMs: 10_000, text: LONG_LINE },
    { timeMs: 20_000, text: 'Closing line' },
  ],
};

async function open(page: Page, extra: Partial<MockConfig> = {}): Promise<void> {
  await page.setViewportSize({ width: 640, height: 320 });
  await installMockIpc(page, {
    planets: FIXTURE_PLANETS,
    theme: 'dark',
    islandTabs: [...TABS],
    media: { sessions: [SESSION], current: 'a' },
    ...extra,
  });
  await page.goto('/?surface=island');
  await page.getByTestId('island-pill').click();
  await expect(page.getByTestId('island-expanded')).toHaveAttribute('data-open', 'true');
  await page.getByRole('tab', { name: 'Music' }).click();
}

test.describe('Music tab lyrics', () => {
  test('off by default: one Show lyrics button, no request, and it opens the opt-in in Settings', async ({ page }) => {
    await open(page);
    await expect(page.getByTestId('lyrics-off')).toBeVisible();
    await page.getByRole('button', { name: 'Show lyrics' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'shell_open_settings_lyrics')).toBe(true);
    expect((await mockCalls(page)).some((c) => c.cmd === 'lyrics_get_for_current')).toBe(false);
  });

  test('synced: current line, wrapped inside the card, labelled region, not a live region, no axe violations', async ({ page }) => {
    await open(page, { lyricsEnabled: true, lyrics: SYNCED });
    const current = page.getByTestId('lyrics-current');
    await expect(current).toHaveText(LONG_LINE);
    const region = page.getByRole('region', { name: /Lyrics, following the song/ });
    await expect(region).toBeVisible();
    await expect(region).not.toHaveAttribute('aria-live', /.+/);
    const box = await current.boundingBox();
    const card = await page.getByTestId('music-tab').boundingBox();
    expect(box !== null && card !== null && box.x + box.width <= card.x + card.width + 1).toBe(true);
    expect(box !== null && box.height <= 48 + 1).toBe(true);
    await page.addScriptTag({ path: require.resolve('axe-core/axe.min.js') });
    const ids = await page.evaluate(async () => {
      const axe = (window as unknown as { axe: { run: (c: Element) => Promise<{ violations: { id: string }[] }> } }).axe;
      return (await axe.run(document.querySelector('[data-testid="music-tab"]') as Element)).violations.map((v) => v.id);
    });
    expect(ids).toEqual([]);
  });

  test('timing buttons and the keyboard shift the lines; hide and show work', async ({ page }) => {
    await open(page, { lyricsEnabled: true, lyrics: SYNCED });
    await expect(page.getByTestId('lyrics-current')).toBeVisible();
    await page.getByRole('button', { name: 'Show lyrics earlier' }).click();
    await expect(page.getByText('Earlier by 0.25 s')).toBeVisible();
    await page.getByRole('region', { name: /Lyrics, following/ }).focus();
    await page.keyboard.press('-');
    await expect(page.getByText('In time')).toBeVisible();
    await page.getByRole('button', { name: 'Hide lyrics' }).click();
    await expect(page.getByTestId('lyrics-current')).toHaveCount(0);
    await page.getByRole('button', { name: 'Show lyrics' }).click();
    await expect(page.getByTestId('lyrics-current')).toBeVisible();
  });

  test('attribution opens the source through Rust, never in the page', async ({ page }) => {
    await open(page, { lyricsEnabled: true, lyrics: SYNCED });
    await page.getByRole('button', { name: 'Lyrics from LRCLIB' }).click();
    await expect.poll(async () => (await mockCalls(page)).some((c) => c.cmd === 'lyrics_open_source')).toBe(true);
  });

  test('plain text shows the not-synced note and a keyboard-reachable list', async ({ page }) => {
    await open(page, { lyricsEnabled: true, lyrics: { kind: 'plain', text: 'line one\nline two\nline three' } });
    await expect(page.getByText("Lyrics aren't time-synced")).toBeVisible();
    await page.getByRole('group', { name: 'Lyrics text' }).focus();
    await expect(page.getByRole('group', { name: 'Lyrics text' })).toBeFocused();
  });

  for (const [kind, message] of [
    ['notFound', 'No lyrics found'],
    ['instrumental', 'Instrumental'],
    ['offline', 'Lyrics unavailable offline'],
  ] as const) {
    test(`${kind} shows a calm message`, async ({ page }) => {
      await open(page, { lyricsEnabled: true, lyrics: { kind } });
      await expect(page.getByText(message)).toBeVisible();
    });
  }

  test('reduced motion swaps the line without an animation', async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await open(page, { lyricsEnabled: true, lyrics: SYNCED });
    const name = await page.getByTestId('lyrics-current').evaluate((el) => getComputedStyle(el).animationName);
    expect(['none', '']).toContain(name);
  });
});
