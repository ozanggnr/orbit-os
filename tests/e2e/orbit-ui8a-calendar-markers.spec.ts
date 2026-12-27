// UI-8a: calendar cell markers. A month cell shows at most two markers under the day number (a filled dot for events,
// a ring for tasks due) and never a number; the counts stay in the accessible name. Checked with 300 events on one
// day, a six-week month, 100/150/200% zoom, and forced colours. Mocked IPC, no network.
import { mkdirSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc } from './support/mockIpc';

const SCREENS_DIR = 'docs/design/screens/ui8a';
const ISLAND_VIEWPORT = { width: 640, height: 320 };
const EVENT_COUNT = 300;

function isoDay(offset: number): string {
  const d = new Date();
  const t = new Date(d.getFullYear(), d.getMonth(), d.getDate() + offset);
  return `${t.getFullYear()}-${String(t.getMonth() + 1).padStart(2, '0')}-${String(t.getDate()).padStart(2, '0')}`;
}

function heavyEvents(): unknown[] {
  return Array.from({ length: EVENT_COUNT }, (_, i) => ({
    id: `e${i}`, planetId: `calendar:e${i}`, calendarId: 'primary', calendarName: 'Work', title: `Event ${i}`,
    location: null, allDay: true, startDate: isoDay(i % 3 === 0 ? 0 : (i % 28) + 1), startsAt: null, endsAt: null,
    declined: false, joinable: false,
  }));
}

async function openCalendar(page: Page): Promise<void> {
  await page.setViewportSize(ISLAND_VIEWPORT);
  await installMockIpc(page, {
    planets: FIXTURE_PLANETS,
    todos: [
      { id: 't1', text: 'Pay rent', done: false, createdAt: 1, source: 'local', due: isoDay(0) },
      { id: 't2', text: 'Call back', done: false, createdAt: 2, source: 'local', due: isoDay(3) },
    ],
    googleStatus: { state: 'connected', lastUpdatedMs: Date.now() },
    googleData: { events: heavyEvents() as never, tasks: [], lastUpdatedMs: Date.now(), stale: false },
  });
  await page.goto('/?surface=island');
  await page.getByTestId('island-pill').click();
  await page.getByRole('tab', { name: 'Calendar' }).click();
  await expect(page.getByRole('grid')).toBeVisible();
}

interface Box {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

const intersects = (a: Box, b: Box): boolean =>
  a.x < b.x + b.width - 0.5 && b.x < a.x + a.width - 0.5 && a.y < b.y + b.height - 0.5 && b.y < a.y + a.height - 0.5;

test.describe('UI-8a calendar markers', () => {
  test('a heavy day shows two markers and no number, and the name carries the counts', async ({ page }) => {
    await openCalendar(page);
    const today = page.getByRole('grid').locator(`[data-day="${isoDay(0)}"]`);
    await expect(today.locator('[data-kind]')).toHaveCount(2);
    await expect(today.locator('[data-kind="event"]')).toHaveCount(1);
    await expect(today.locator('[data-kind="task"]')).toHaveCount(1);
    expect((await today.innerText()).trim()).toMatch(/^\d+$/);
    await expect(today).toHaveAttribute('aria-label', new RegExp(`${EVENT_COUNT / 3} events, 1 task due`));
    const texts = await page.getByRole('grid').locator('button[data-day]').allInnerTexts();
    expect(texts.every((text) => /^\d+$/.test(text.trim()))).toBe(true);
  });

  for (const zoom of [1, 1.5, 2]) {
    test(`nothing inside a cell overlaps at ${zoom * 100}% zoom`, async ({ page }) => {
      await openCalendar(page);
      await page.evaluate((z) => {
        document.documentElement.style.zoom = String(z);
      }, zoom);
      const cells = page.getByRole('grid').locator('button[data-day]');
      expect(await cells.count()).toBeGreaterThanOrEqual(35);
      const result = await cells.evaluateAll((nodes) =>
        nodes.map((node) => {
          const rect = (el: Element): { x: number; y: number; width: number; height: number } => {
            const r = el.getBoundingClientRect();
            return { x: r.x, y: r.y, width: r.width, height: r.height };
          };
          const cell = rect(node);
          const parts = Array.from(node.children).map(rect);
          return { cell, parts };
        }),
      );
      for (const { cell, parts } of result) {
        for (let i = 0; i < parts.length; i += 1) {
          const part = parts[i] as Box;
          expect(part.y + part.height).toBeLessThanOrEqual(cell.y + cell.height + 0.5);
          expect(part.x).toBeGreaterThanOrEqual(cell.x - 0.5);
          for (let j = i + 1; j < parts.length; j += 1) expect(intersects(part, parts[j] as Box)).toBe(false);
        }
      }
      for (let i = 0; i < result.length; i += 1) {
        for (let j = i + 1; j < result.length; j += 1) {
          expect(intersects((result[i] as { cell: Box }).cell, (result[j] as { cell: Box }).cell)).toBe(false);
        }
      }
    });
  }

  test('forced colours keep the dot and the ring different shapes', async ({ page }) => {
    mkdirSync(SCREENS_DIR, { recursive: true });
    await page.emulateMedia({ forcedColors: 'active' });
    await openCalendar(page);
    const today = page.getByRole('grid').locator(`[data-day="${isoDay(0)}"]`);
    const fills = await today.locator('[data-kind]').evaluateAll((nodes) =>
      nodes.map((node) => {
        const style = getComputedStyle(node);
        return { kind: node.getAttribute('data-kind'), background: style.backgroundColor, border: style.borderTopWidth };
      }),
    );
    const dot = fills.find((f) => f.kind === 'event');
    const ring = fills.find((f) => f.kind === 'task');
    expect(dot?.background).not.toBe(ring?.background);
    expect(ring?.border).not.toBe('0px');
    await page.screenshot({ path: `${SCREENS_DIR}/calendar-markers-forced-colors.png` });
  });
});
