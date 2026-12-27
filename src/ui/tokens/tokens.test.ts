import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { EASINGS, cubicBezier, DURATIONS_MS as ENGINE_DURATIONS, SPRING_PRESETS as ENGINE_SPRINGS } from '../../engine/motion';
import { CONTRAST_PAIRS, ORBIT_TINTS, THEMES } from './colors';
import type { ColorTokens } from './colors';
import { AA_LARGE, AA_NORMAL, contrastRatio, parseColor, relativeLuminance } from './contrast';
import { compileTokensCss, staticDeclarations } from './css';
import { cssDuration, cssEasing, DURATIONS_MS, EASING_POINTS, SPRING_PRESETS } from './motion';
import { ELEVATION, FONT_FAMILY, ICON_STROKE, RADIUS, SIZE, SPACE, TYPE, TYPE_FLOOR_PX } from './scale';

const GRID = 8;
const HAIRLINE = 4;

describe('contrast', () => {
  for (const theme of ['dark', 'light'] as const) {
    const colors = THEMES[theme];
    for (const pair of CONTRAST_PAIRS) {
      const min = pair.large ? AA_LARGE : AA_NORMAL;
      it(`${theme}: ${pair.fg} on ${pair.bg} >= ${min}:1`, () => {
        const ratio = contrastRatio(colors[pair.fg], colors[pair.bg], colors.canvas);
        expect(ratio).toBeGreaterThanOrEqual(min);
      });
    }
  }

  it('measures known WCAG values', () => {
    expect(contrastRatio('#000000', '#ffffff', '#ffffff')).toBeCloseTo(21, 5);
    expect(contrastRatio('#777777', '#ffffff', '#ffffff')).toBeCloseTo(4.48, 1);
  });

  it('rejects unsupported color syntax', () => {
    expect(() => contrastRatio('hsl(0 0% 0%)', '#fff', '#fff')).toThrow(/Unsupported color/);
  });
});

describe('surface ladder (visual system v2)', () => {
  const MIN_STEP = 1.02;
  const ladder = (colors: ColorTokens): string[] => [colors.canvas, colors.surface, colors.raised, colors.overlay];
  const luminance = (value: string): number => relativeLuminance(parseColor(value));

  for (const theme of ['dark', 'light'] as const) {
    it(`${theme}: each step is visibly distinct from the one below and the order is monotonic`, () => {
      const colors = THEMES[theme];
      const steps = ladder(colors);
      for (let i = 1; i < steps.length; i += 1) {
        const lower = luminance(steps[i - 1] as string);
        const upper = luminance(steps[i] as string);
        const ratio = (upper + 0.05) / (lower + 0.05);
        expect(upper).toBeGreaterThan(lower);
        expect(ratio).toBeGreaterThanOrEqual(MIN_STEP);
      }
    });
  }
});

describe('orbit tints, selection and icons (visual system v2)', () => {
  it('defines text, fill and subtle variants for each of the five orbits in both themes', () => {
    expect(ORBIT_TINTS).toEqual(['favorites', 'frequent', 'day', 'now', 'projects']);
    for (const theme of ['dark', 'light'] as const) {
      const colors = THEMES[theme] as unknown as Record<string, string>;
      for (const orbit of ORBIT_TINTS) {
        const key = `orbit${orbit[0]?.toUpperCase()}${orbit.slice(1)}`;
        for (const suffix of ['', 'Text', 'Subtle']) expect(colors[`${key}${suffix}`]).toBeTypeOf('string');
      }
    }
  });

  it('keeps rendered planet rings >= 3:1 on canvas and worst-case nebula backdrop across all five orbits', () => {
    const worstBackdrop = { dark: '#181d36', light: '#e6dfd2' } as const;
    const ringAlpha = { dark: 0.65, light: 0.88 } as const;
    for (const theme of ['dark', 'light'] as const) {
      const colors = THEMES[theme] as unknown as Record<string, string>;
      const canvas = THEMES[theme].canvas;
      const worst = worstBackdrop[theme];
      for (const orbit of ORBIT_TINTS) {
        const key = `orbit${orbit[0]?.toUpperCase()}${orbit.slice(1)}`;
        const rgb = parseColor(colors[key] as string);
        const ring = `rgba(${rgb.r}, ${rgb.g}, ${rgb.b}, ${ringAlpha[theme]})`;
        expect(contrastRatio(ring, canvas, canvas)).toBeGreaterThanOrEqual(AA_LARGE);
        expect(contrastRatio(ring, worst, worst)).toBeGreaterThanOrEqual(AA_LARGE);
      }
    }
  });

  it('keeps the selection marker at 3:1 and selected-row text readable', () => {
    for (const theme of ['dark', 'light'] as const) {
      const colors = THEMES[theme];
      expect(contrastRatio(colors.selectEdge, colors.surface, colors.canvas)).toBeGreaterThanOrEqual(AA_LARGE);
      expect(contrastRatio(colors.text, colors.select, colors.surface)).toBeGreaterThanOrEqual(AA_NORMAL);
    }
  });

  it('uses one icon stroke and 4-aligned icon sizes', () => {
    expect(ICON_STROKE).toBe(1.5);
    expect([SIZE.iconBadge, SIZE.icon, SIZE.iconMd, SIZE.iconLg]).toEqual([12, 16, 20, 24]);
  });

  it('splits elevation into a flat edge and a lit hairline, with tinted floating shadows', () => {
    for (const theme of ['dark', 'light'] as const) {
      expect(ELEVATION[theme].edge).not.toContain('inset 0 1px');
      expect(ELEVATION[theme].hairline).toContain('inset 0 1px');
    }
    expect(ELEVATION.light.e2).not.toContain('rgba(20, 20, 40');
  });

  it('names no third-party brands or platforms in token sources', () => {
    const sources = ['colors.ts', 'scale.ts', 'motion.ts', 'css.ts'].map((f) => readFileSync(join(process.cwd(), 'src/ui/tokens', f), 'utf8'));
    const banned = /apple|macos|san francisco|\bsf[- ]|\bmica\b|spotify|raycast|vercel/i;
    for (const text of sources) expect(text).not.toMatch(banned);
    expect(JSON.stringify(FONT_FAMILY)).not.toMatch(banned);
  });
});

describe('grid and scale', () => {
  it('keeps space on the 8pt grid, with 4 as the only half step', () => {
    for (const value of Object.values(SPACE)) {
      expect(value === 0 || value === HAIRLINE || value % GRID === 0).toBe(true);
    }
  });

  it('keeps sizes and radii on a 4/8 grid', () => {
    for (const value of [...Object.values(SIZE), ...Object.values(RADIUS)]) {
      if (value === RADIUS.full) continue;
      expect(value % HAIRLINE).toBe(0);
    }
    expect(SIZE.hit).toBeGreaterThanOrEqual(44);
  });

  it('uses the specified type scale and respects the 11px floor', () => {
    expect(Object.values(TYPE).map((step) => step.size)).toEqual([11, 12, 13, 15, 18, 24, 30, 40]);
    for (const step of Object.values(TYPE)) {
      expect(step.size).toBeGreaterThanOrEqual(TYPE_FLOOR_PX);
      expect(step.lineHeight).toBeGreaterThan(step.size);
      expect(step.lineHeight % HAIRLINE).toBe(0);
    }
  });
});

describe('motion parity (one source: src/shared/motion.ts)', () => {
  it('engine and ui tokens read the same durations', () => {
    expect(ENGINE_DURATIONS).toBe(DURATIONS_MS);
    expect(Object.values(DURATIONS_MS)).toEqual([80, 120, 160, 200, 320]);
  });

  it('engine and ui tokens read the same springs', () => {
    expect(ENGINE_SPRINGS).toBe(SPRING_PRESETS);
  });

  it('engine easings equal curves built from the css control points', () => {
    for (const token of Object.keys(EASING_POINTS) as Array<keyof typeof EASING_POINTS>) {
      const [x1, y1, x2, y2] = EASING_POINTS[token];
      const expected = cubicBezier(x1, y1, x2, y2);
      for (const t of [0.1, 0.25, 0.5, 0.75, 0.9]) {
        expect(EASINGS[token](t)).toBeCloseTo(expected(t), 10);
      }
    }
  });

  it('compiled css carries the same values', () => {
    const css = compileTokensCss();
    expect(css).toContain(`--duration-fast: ${cssDuration('fast')};`);
    expect(css).toContain(`--duration-slow: ${DURATIONS_MS.slow}ms;`);
    expect(css).toContain(`--duration-instant: ${DURATIONS_MS.instant}ms;`);
    expect(css).toContain(`--ease-standard: ${cssEasing('standard')};`);
    expect(css).toContain(`--spring-snappy-stiffness: ${SPRING_PRESETS.snappy.stiffness};`);
  });
});

describe('compiled stylesheet', () => {
  const css = compileTokensCss();

  it('defines both themes, a system fallback and the native material switch', () => {
    expect(css).toContain("[data-theme='light']");
    expect(css).toContain('@media (prefers-color-scheme: light)');
    expect(css).toContain(":root[data-material='native']");
  });

  it('gives dark and light the same color variable names', () => {
    const names = (theme: 'dark' | 'light'): string[] => Object.keys(THEMES[theme]).sort();
    expect(names('dark')).toEqual(names('light'));
  });

  it('defines every var() used by a css module', () => {
    const defined = new Set([...css.matchAll(/(--[\w-]+):/g)].map((m) => m[1]));
    const missing: string[] = [];
    for (const file of walk(join(process.cwd(), 'src'), '.css')) {
      const text = readFileSync(file, 'utf8');
      for (const match of text.matchAll(/var\((--[\w-]+)/g)) {
        const name = match[1] as string;
        if (!defined.has(name) && !text.includes(`${name}:`)) missing.push(`${file}: ${name}`);
      }
    }
    expect(missing).toEqual([]);
  });

  it('emits every static declaration', () => {
    for (const [name] of staticDeclarations()) expect(css).toContain(`${name}:`);
  });
});

function walk(dir: string, extension: string): string[] {
  return readdirSync(dir).flatMap((entry) => {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) return walk(full, extension);
    return full.endsWith(extension) ? [full] : [];
  });
}
