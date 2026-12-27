// Compiles the typed tokens to CSS custom properties. Output is a static stylesheet (CSP: style-src 'self').
import { THEMES } from './colors';
import type { ColorTokens, Theme } from './colors';
import { cssDuration, cssEasing, SPRING_PRESETS } from './motion';
import { DURATIONS_MS, EASING_POINTS } from './motion';
import { ELEVATION, FONT_FAMILY, FOCUS_RING, NUMERIC_TABULAR, RADIUS, SIZE, SPACE, TYPE, WEIGHT, Z } from './scale';

type Declarations = ReadonlyArray<readonly [name: string, value: string]>;

const kebab = (name: string): string => name.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);
const px = (value: number): string => (value === 0 ? '0' : `${value}px`);

function colorDeclarations(colors: ColorTokens): Declarations {
  return Object.entries(colors).map(([name, value]) => [`--color-${kebab(name)}`, value]);
}

function elevationDeclarations(theme: Theme): Declarations {
  const set = ELEVATION[theme];
  return [
    ['--elevation-edge', set.edge],
    ['--elevation-1', set.e1],
    ['--elevation-2', set.e2],
    ['--elevation-3', set.e3],
    ['--elevation-hairline', set.hairline],
  ];
}

/** Declarations that depend on the theme. */
function themeDeclarations(theme: Theme): Declarations {
  return [...colorDeclarations(THEMES[theme]), ...elevationDeclarations(theme), ['color-scheme', theme]];
}

/** Declarations shared by every theme. */
export function staticDeclarations(): Declarations {
  const out: Array<readonly [string, string]> = [];
  for (const [key, value] of Object.entries(SPACE)) out.push([`--space-${key}`, px(value)]);
  for (const [key, value] of Object.entries(SIZE)) out.push([`--size-${kebab(key)}`, px(value)]);
  for (const [key, value] of Object.entries(RADIUS)) out.push([`--radius-${key}`, px(value)]);
  for (const [key, value] of Object.entries(Z)) out.push([`--z-${key}`, String(value)]);
  for (const key of Object.keys(DURATIONS_MS) as Array<keyof typeof DURATIONS_MS>) {
    out.push([`--duration-${key}`, cssDuration(key)]);
  }
  for (const key of Object.keys(EASING_POINTS) as Array<keyof typeof EASING_POINTS>) {
    out.push([`--ease-${key}`, cssEasing(key)]);
  }
  for (const [key, value] of Object.entries(SPRING_PRESETS)) {
    out.push([`--spring-${key}-stiffness`, String(value.stiffness)], [`--spring-${key}-damping`, String(value.damping)]);
  }
  for (const [key, step] of Object.entries(TYPE)) {
    out.push(
      [`--type-${key}-size`, px(step.size)],
      [`--type-${key}-line`, px(step.lineHeight)],
      [`--type-${key}-tracking`, `${step.tracking}em`],
    );
  }
  for (const [key, value] of Object.entries(WEIGHT)) out.push([`--weight-${key}`, String(value)]);
  out.push(
    ['--font-sans', FONT_FAMILY.sans],
    ['--font-mono', FONT_FAMILY.mono],
    ['--numeric-tabular', NUMERIC_TABULAR],
    ['--focus-ring-width', px(FOCUS_RING.width)],
    ['--focus-ring-offset', px(FOCUS_RING.offset)],
    ['--material-blur', '24px'],
    ['--shell-bottom-inset', '0px'],
  );
  return out;
}

function block(selector: string, declarations: Declarations): string {
  const body = declarations.map(([name, value]) => `  ${name}: ${value};`).join('\n');
  return `${selector} {\n${body}\n}`;
}

const REDUCED_MOTION_RULES = `[data-motion='reduced'] *,
[data-motion='reduced'] *::before,
[data-motion='reduced'] *::after {
  animation-iteration-count: 1 !important;
  scroll-behavior: auto !important;
}`;

/** The full token stylesheet. Dark is the default; `data-theme` overrides; no attribute follows the OS. */
export function compileTokensCss(): string {
  const root = [...staticDeclarations()];
  return [
    '/* Generated from src/ui/tokens. Do not edit. */',
    block(":root,\n[data-theme='dark']", [...root, ...themeDeclarations('dark')]),
    block("[data-theme='light']", themeDeclarations('light')),
    `@media (prefers-color-scheme: light) {\n${block(":root:not([data-theme])", themeDeclarations('light'))}\n}`,
    block(":root[data-material='native']", [
      ['--color-material-fill', 'transparent'],
      ['--material-blur', '0px'],
    ]),
    REDUCED_MOTION_RULES,
    '',
  ].join('\n\n');
}
