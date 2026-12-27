// Token enforcement for CSS Modules (no ESLint changes). Usage: node scripts/check-tokens.mjs [--self-test]
// Fails on: hex colors, rgb()/hsl() literals, px values off the 8pt grid, raw durations/easings, font sizes < 11px.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import process from 'node:process';
import { fileURLToPath, URL } from 'node:url';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const SRC = join(ROOT, 'src');
const GRID = 8;
/** Raw px allowed outside the grid: hairlines (1, 2) and icon padding (4). */
const ALLOWED_PX = new Set([0, 1, 2, 4]);
const FONT_FLOOR_PX = 11;
const REM_PX = 16;

function stripComments(css) {
  // Keep newlines so reported line numbers stay right.
  return css.replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, ' '));
}

function checkDeclaration(property, value, report) {
  if (/^(transition|animation)(-duration|-delay)?$/.test(property) && /(^|[\s,])\.?\d*\.?\d+m?s\b/.test(value)) {
    report('raw duration; use var(--duration-*)');
  }
  if (
    /^(transition|animation)(-timing-function)?$/.test(property) &&
    /(cubic-bezier|steps)\(|(^|[\s,])(ease|ease-in|ease-out|ease-in-out|linear)\b/.test(value)
  ) {
    report('raw easing; use var(--ease-*)');
  }
  if (property === 'font-size' || property === 'font') {
    const size = /(-?\d*\.?\d+)(px|rem|em)\b/.exec(value);
    if (size) {
      const px = Number(size[1]) * (size[2] === 'px' ? 1 : REM_PX);
      if (px < FONT_FLOOR_PX) report(`font size ${size[0]} is below the ${FONT_FLOOR_PX}px floor`);
    }
  }
}

/** Returns [{ line, message }] for one stylesheet's text. */
export function checkCss(css) {
  const problems = [];
  const lines = stripComments(css).split('\n');
  lines.forEach((text, index) => {
    const line = index + 1;
    const report = (message) => problems.push({ line, message });

    if (/#[0-9a-fA-F]{3,8}\b/.test(text.replace(/url\([^)]*\)/g, ''))) report('hex color; use a --color-* token');
    if (/\b(rgba?|hsla?)\(/.test(text)) report('color function literal; use a --color-* token');

    for (const match of text.matchAll(/(-?\d*\.?\d+)px\b/g)) {
      const value = Math.abs(Number(match[1]));
      if (!ALLOWED_PX.has(value) && value % GRID !== 0) {
        report(`${match[0]} is off the 8pt grid (allowed: 0, 1, 2, 4, multiples of 8); use a --space-* token`);
      }
    }

    for (const declaration of text.matchAll(/([\w-]+)\s*:\s*([^;{}]*)/g)) {
      checkDeclaration(declaration[1], declaration[2], report);
    }
  });
  return problems;
}

function walk(dir) {
  return readdirSync(dir).flatMap((entry) => {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) return walk(full);
    return full.endsWith('.module.css') ? [full] : [];
  });
}

function selfTest() {
  const bad = [
    'a { color: #fff; }',
    'a { color: rgba(0,0,0,.5); }',
    'a { padding: 10px; }',
    'a { transition: color 200ms; }',
    'a { transition: color var(--duration-base) ease-out; }',
    'a { font-size: 10px; }',
    'a { font-size: 0.5rem; }',
  ];
  const good = [
    'a { padding: var(--space-1) 4px; border: 1px solid var(--color-border); margin: 16px; }',
    'a { transition: color var(--duration-base) var(--ease-standard); font-size: var(--type-body-size); }',
    '/* #fff 10px 200ms */ a { top: 0; }',
  ];
  const failures = [
    ...bad.filter((css) => checkCss(css).length === 0).map((css) => `not flagged: ${css}`),
    ...good.filter((css) => checkCss(css).length > 0).map((css) => `wrongly flagged: ${css}`),
  ];
  if (failures.length > 0) {
    process.stderr.write(`${failures.join('\n')}\n`);
    process.exit(1);
  }
  process.stdout.write('check-tokens self-test passed\n');
}

function main() {
  if (process.argv.includes('--self-test')) return selfTest();
  const files = walk(SRC);
  let count = 0;
  for (const file of files) {
    for (const problem of checkCss(readFileSync(file, 'utf8'))) {
      process.stderr.write(`${relative(ROOT, file)}:${problem.line}: ${problem.message}\n`);
      count += 1;
    }
  }
  if (count > 0) {
    process.stderr.write(`check-tokens: ${count} problem(s) in ${files.length} file(s)\n`);
    process.exit(1);
  }
  process.stdout.write(`check-tokens: ${files.length} file(s) clean\n`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();
