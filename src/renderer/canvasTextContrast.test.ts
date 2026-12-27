// Contrast of text that axe cannot see: ring names and Day hour labels are drawn on the canvas, and the
// hub branch chip sits over the galaxy. Each is measured against its real backdrops in both themes: the
// canvas, the hub surface and the worst-case nebula (dark) or dawn mist (light) from tokens.test.ts.
// The Dialog scrim is not a backdrop here: it dims the whole orbit on purpose while a dialog is open.
import { describe, expect, it } from 'vitest';
import { AA_NORMAL, contrastRatio } from '../ui/tokens/contrast';
import { DARK_COLORS, LIGHT_COLORS } from '../ui/tokens/colors';
import type { ColorTokens } from '../ui/tokens/colors';
import { orbitNameColor, paletteFor } from './palette';
import type { RenderColor } from './palette';

const THEMES: ReadonlyArray<readonly [string, ColorTokens, string]> = [
  ['dark', DARK_COLORS, '#181d36'],
  ['light', LIGHT_COLORS, '#e6dfd2'],
];
const ORBIT_IDS = ['favorites', 'frequent', 'day', 'now', 'projects'] as const;
/** The branch chip is mono caption text on a faint tint, so it is held to 6:1, above the 4.5:1 minimum. */
const CHIP_MIN = 6;

function css(color: RenderColor): string {
  const hex = color.color.toString(16).padStart(6, '0');
  const r = Number.parseInt(hex.slice(0, 2), 16);
  const g = Number.parseInt(hex.slice(2, 4), 16);
  const b = Number.parseInt(hex.slice(4, 6), 16);
  return `rgba(${r}, ${g}, ${b}, ${color.alpha})`;
}

describe('canvas-drawn and chip text contrast', () => {
  for (const [theme, colors, worst] of THEMES) {
    const palette = paletteFor(colors);
    const backdrops: ReadonlyArray<readonly [string, string]> = [
      ['canvas', colors.canvas],
      ['hub surface', colors.surface],
      ['worst nebula', worst],
    ];

    it(`draws every ring name at 4.5:1 or better in the ${theme} theme`, () => {
      for (const orbitId of ORBIT_IDS) {
        const fill = orbitNameColor(palette, orbitId);
        expect(fill.alpha).toBe(1);
        for (const [label, backdrop] of backdrops) {
          const ratio = contrastRatio(css(fill), backdrop, backdrop);
          expect(ratio, `${theme} ${orbitId} name on ${label}`).toBeGreaterThanOrEqual(AA_NORMAL);
        }
      }
    });

    it(`draws the Day hour labels at 4.5:1 or better in the ${theme} theme`, () => {
      expect(palette.domainTimeText.alpha).toBe(1);
      for (const [label, backdrop] of backdrops) {
        const ratio = contrastRatio(css(palette.domainTimeText), backdrop, backdrop);
        expect(ratio, `${theme} hour label on ${label}`).toBeGreaterThanOrEqual(AA_NORMAL);
      }
    });

    it(`keeps the hub branch chip at ${CHIP_MIN}:1 or better in the ${theme} theme`, () => {
      for (const [label, backdrop] of backdrops) {
        const ratio = contrastRatio(colors.orbitProjectsText, colors.orbitProjectsSubtle, backdrop);
        expect(ratio, `${theme} branch chip on ${label}`).toBeGreaterThanOrEqual(CHIP_MIN);
      }
    });
  }
});
