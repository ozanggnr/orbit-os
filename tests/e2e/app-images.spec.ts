// UI-8a: app pictures. Renders a fixture set (a broken black silhouette, a white glyph, a light tile, a colourful icon,
// no icon at all) through the shared compose path in a real browser, in a light and a dark page, and samples the
// pixels: the glyph keeps at least 3:1 against its backing, the picture is not one flat colour, and an app with no
// usable icon gets a planet. Screenshots go to docs/design/screens/ui8a (local only).
import { mkdirSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';

const SCREENS_DIR = 'docs/design/screens/ui8a';
const THEMES = ['light', 'dark'] as const;

interface Sample {
  readonly name: string;
  readonly kind: string;
  /** Contrast between the mean icon luminance and the backing; null for a planet. */
  readonly contrast: number | null;
  /** Variance of the luma over the opaque pixels of the finished picture. */
  readonly variance: number;
  readonly opaqueShare: number;
  readonly dataUrl: string;
}

async function composeFixtures(page: Page, choice: string): Promise<Sample[]> {
  return page.evaluate(async (mode) => {
    // The dev server serves the source modules; the path is a variable so the type checker does not resolve it.
    const composePath = '/src/shared/appImage/compose.ts';
    const classifyPath = '/src/shared/appImage/classify.ts';
    const compose = (await import(/* @vite-ignore */ composePath)) as typeof import('../../src/shared/appImage/compose');
    const classify = (await import(/* @vite-ignore */ classifyPath)) as typeof import('../../src/shared/appImage/classify');
    const png = async (paint: (c: CanvasRenderingContext2D) => void): Promise<Uint8Array<ArrayBuffer>> => {
      const canvas = document.createElement('canvas');
      canvas.width = 64;
      canvas.height = 64;
      const context = canvas.getContext('2d');
      if (context === null) throw new Error('no 2d context');
      paint(context);
      const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/png'));
      if (blob === null) throw new Error('no blob');
      return new Uint8Array(await blob.arrayBuffer());
    };
    const glyph = (color: string) => (c: CanvasRenderingContext2D) => {
      c.fillStyle = color;
      c.fillRect(12, 12, 40, 40);
      c.clearRect(26, 26, 12, 12);
    };
    const fixtures: Array<readonly [string, Uint8Array<ArrayBuffer> | null]> = [
      ['broken black silhouette', await png(glyph('#000000'))],
      ['white glyph', await png(glyph('#ffffff'))],
      ['light tile', await png(glyph('#e8e8ec'))],
      [
        'colourful',
        await png((c) => {
          const g = c.createLinearGradient(0, 0, 64, 64);
          g.addColorStop(0, '#ff5a36');
          g.addColorStop(1, '#2b6cff');
          c.fillStyle = g;
          c.beginPath();
          c.arc(32, 32, 26, 0, Math.PI * 2);
          c.fill();
        }),
      ],
      ['no icon', null],
    ];
    const out: Sample[] = [];
    for (const [name, bytes] of fixtures) {
      const result = await compose.composeAppImage(`fixture:${name}`, bytes, mode as 'auto' | 'icons' | 'planets');
      const context = result.canvas.getContext('2d');
      if (context === null) throw new Error('no 2d context');
      const stats = classify.measureIcon(context.getImageData(0, 0, result.canvas.width, result.canvas.height).data);
      const verdict = result.verdict;
      const backing = verdict === null ? null : classify.backingColor(verdict.backing);
      const contrast =
        verdict === null || backing === null
          ? null
          : classify.contrastRatio(
              verdict.stats.meanLuminance,
              verdict.backing === 'light' ? classify.LIGHT_LUMINANCE : classify.DARK_LUMINANCE,
            );
      out.push({
        name,
        kind: result.kind,
        contrast,
        variance: stats.variance,
        opaqueShare: stats.coverage,
        dataUrl: result.canvas.toDataURL('image/png'),
      });
    }
    return out;
  }, choice);
}

test.describe('app images', () => {
  test.beforeAll(() => {
    mkdirSync(SCREENS_DIR, { recursive: true });
  });

  for (const theme of THEMES) {
    test(`auto: every picture is readable and not flat on a ${theme} page`, async ({ page }) => {
      await page.goto('/');
      await page.emulateMedia({ colorScheme: theme });
      const samples = await composeFixtures(page, 'auto');
      for (const sample of samples) {
        expect(sample.variance, sample.name).toBeGreaterThan(40);
        expect(sample.opaqueShare, sample.name).toBeGreaterThan(0.3);
        if (sample.contrast !== null) expect(sample.contrast, sample.name).toBeGreaterThanOrEqual(3);
      }
      expect(samples.find((s) => s.name === 'no icon')?.kind).toBe('planet');
      expect(samples.find((s) => s.name === 'broken black silhouette')?.kind).toBe('icon');
      expect(samples.find((s) => s.name === 'colourful')?.kind).toBe('icon');

      await page.setContent(
        `<body style="margin:0;padding:24px;background:${theme === 'light' ? '#f7f7f8' : '#0d0d10'};display:flex;gap:16px">${samples
          .map((s) => `<img src="${s.dataUrl}" width="96" height="96" alt="${s.name}">`)
          .join('')}</body>`,
      );
      await page.screenshot({ path: `${SCREENS_DIR}/fixtures-${theme}.png` });
    });
  }

  test('planets mode ignores the icon and is stable for the same id', async ({ page }) => {
    await page.goto('/');
    const first = await composeFixtures(page, 'planets');
    const second = await composeFixtures(page, 'planets');
    expect(first.every((s) => s.kind === 'planet')).toBe(true);
    expect(first.map((s) => s.dataUrl)).toEqual(second.map((s) => s.dataUrl));
    expect(new Set(first.map((s) => s.dataUrl)).size).toBe(first.length);
  });

  test('icons mode keeps a poor icon but still gives it a backing', async ({ page }) => {
    await page.goto('/');
    const samples = await composeFixtures(page, 'icons');
    expect(samples.find((s) => s.name === 'broken black silhouette')?.kind).toBe('icon');
    expect(samples.find((s) => s.name === 'no icon')?.kind).toBe('planet');
  });
});
