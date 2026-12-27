// Accessibility probes shared by tests/e2e/a11y.spec.ts. Three kinds of check run on every surface:
//  - axe-core with the WCAG 2.x A and AA tag sets plus the 2.2 target-size rule,
//  - a keyboard walk: press Tab through the page and judge every stop (name, visible indicator, indicator contrast),
//  - the accessibility tree (an ARIA snapshot of the body), saved for reading when A11Y_JSON is set.
// Nothing here reads real data; the page runs against the mocked IPC.
import { createRequire } from 'node:module';
import type { Page } from '@playwright/test';

const requireFromHere = createRequire(import.meta.url);

export interface A11yFinding {
  readonly type: string;
  readonly el: string;
  readonly detail: string;
}

interface AxeNode { readonly target: readonly string[] }
interface AxeViolation { readonly id: string; readonly help: string; readonly impact: string | null; readonly nodes: readonly AxeNode[] }
interface AxeResult { readonly violations: readonly AxeViolation[] }

/** Rules that describe a web page, not a panel of a desktop app (same list as text-fit). */
const PAGE_LEVEL_RULES = new Set(['landmark-one-main', 'page-has-heading-one', 'region']);

export interface AxeOptions {
  /** Forced colors replace every author color, so axe's contrast arithmetic does not apply. */
  readonly skipContrast?: boolean;
}

export async function axeFindings(page: Page, options: AxeOptions = {}): Promise<A11yFinding[]> {
  await page.addScriptTag({ path: requireFromHere.resolve('axe-core/axe.min.js') });
  const result = await page.evaluate(async (skipContrast) => {
    const axe = (window as unknown as { axe: { run: (context: Document, options: object) => Promise<AxeResult> } }).axe;
    return axe.run(document, {
      runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice'] },
      rules: skipContrast ? { 'color-contrast': { enabled: false }, 'color-contrast-enhanced': { enabled: false } } : {},
    });
  }, options.skipContrast === true);
  return result.violations
    .filter((violation) => !PAGE_LEVEL_RULES.has(violation.id))
    .map((violation) => ({
      type: `axe:${violation.id}`,
      el: violation.nodes.map((node) => node.target.join(' ')).join(' | ').slice(0, 140),
      detail: violation.help,
    }));
}

interface FocusStop {
  readonly tag: string;
  readonly describe: string;
  readonly indicator: 'none' | 'outline' | 'shadow' | 'border';
  readonly ratio: number;
  readonly inViewport: boolean;
  /** Where the element is and how big the viewport is, for the report of an element that is out of view. */
  readonly box: string;
  readonly tabIndex: number;
  /** The focus indicator is drawn elsewhere (the orbit canvas draws it for the planet mirror). */
  readonly drawn: boolean;
  readonly key: string;
}

/** Runs in the page: describes the focused element and measures its focus indicator against its background. */
function describeFocus(): FocusStop | null {
  const el = document.activeElement;
  if (!el || el === document.body || el === document.documentElement) return null;
  const canvas = document.createElement('canvas');
  canvas.width = 1;
  canvas.height = 1;
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  const rgba = (css: string): [number, number, number, number] => {
    if (!ctx) return [0, 0, 0, 0];
    ctx.clearRect(0, 0, 1, 1);
    ctx.fillStyle = '#000';
    ctx.fillStyle = css;
    ctx.fillRect(0, 0, 1, 1);
    const d = ctx.getImageData(0, 0, 1, 1).data;
    return [d[0] ?? 0, d[1] ?? 0, d[2] ?? 0, (d[3] ?? 0) / 255];
  };
  const lum = (c: [number, number, number, number]): number => {
    const f = (v: number): number => { const s = v / 255; return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4; };
    return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]);
  };
  const ratioOf = (a: [number, number, number, number], b: [number, number, number, number]): number => {
    const la = lum(a); const lb = lum(b);
    return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
  };
  const inside = parseFloat(getComputedStyle(el).outlineOffset) <= 0;
  const backdrop = (): [number, number, number, number] => {
    // A ring drawn inside the element sits on the element's own surface; one drawn outside sits on its parents'.
    for (let a: Element | null = inside ? el : el.parentElement; a; a = a.parentElement) {
      const c = rgba(getComputedStyle(a).backgroundColor);
      if (c[3] > 0.5) return c;
    }
    return [255, 255, 255, 1];
  };
  const cs = getComputedStyle(el);
  const COLOR = /(rgba?\([^)]*\)|color\([^)]*\)|oklch\([^)]*\)|oklab\([^)]*\)|#[0-9a-f]{3,8})/i;
  let indicator: FocusStop['indicator'] = 'none';
  let color: [number, number, number, number] = [0, 0, 0, 0];
  if (cs.outlineStyle !== 'none' && parseFloat(cs.outlineWidth) >= 1) {
    indicator = 'outline';
    color = rgba(cs.outlineColor);
  } else if (cs.boxShadow !== 'none' && COLOR.test(cs.boxShadow)) {
    indicator = 'shadow';
    color = rgba(COLOR.exec(cs.boxShadow)?.[0] ?? '#000');
  } else if (parseFloat(cs.borderTopWidth) >= 1 && cs.borderTopStyle !== 'none') {
    indicator = 'border';
    color = rgba(cs.borderTopColor);
  }
  const r = el.getBoundingClientRect();
  const cls = typeof el.className === 'string' ? (el.className.split(' ')[0] ?? '') : '';
  const testId = el.getAttribute('data-testid');
  const text = (el.getAttribute('aria-label') ?? el.textContent ?? '').trim().slice(0, 30);
  const key = `${el.tagName}|${el.id}|${cls}|${text}|${Math.round(r.left)}|${Math.round(r.top)}`;
  return {
    tag: el.tagName.toLowerCase(),
    describe: `${el.tagName.toLowerCase()}${testId ? `[${testId}]` : ''}${cls ? `.${cls}` : ''} "${text}"`,
    indicator,
    ratio: indicator === 'none' ? 0 : ratioOf(color, backdrop()),
    box: `x ${Math.round(r.left)}..${Math.round(r.right)}, y ${Math.round(r.top)}..${Math.round(r.bottom)} in ${window.innerWidth}x${window.innerHeight}`,
    inViewport: r.bottom > 0 && r.right > 0 && r.top < window.innerHeight && r.left < window.innerWidth,
    tabIndex: (el as HTMLElement).tabIndex,
    drawn: el.closest('[data-drawn-focus]') !== null,
    key,
  };
}

export interface WalkResult {
  readonly stops: number;
  readonly findings: A11yFinding[];
  /** Roles and names of the stops in order, for the audit document. */
  readonly order: string[];
}

const WALK_LIMIT = 40;
const FOCUS_RATIO = 3;

/** Presses Tab until focus cycles or leaves the page, and judges each stop. */
export async function keyboardWalk(page: Page, forced: boolean): Promise<WalkResult> {
  const findings: A11yFinding[] = [];
  const order: string[] = [];
  const seen = new Set<string>();
  let stops = 0;
  // A blurred element still marks where the next Tab starts. A sentinel focused at the very top and then removed
  // sends the walk to the first tab stop of the page.
  await page.evaluate(() => {
    const sentinel = document.createElement('span');
    sentinel.tabIndex = -1;
    document.body.prepend(sentinel);
    sentinel.focus();
    sentinel.remove();
  });
  for (let i = 0; i < WALK_LIMIT; i += 1) {
    await page.keyboard.press('Tab');
    const stop = await page.evaluate(describeFocus);
    if (stop === null) break;
    if (seen.has(stop.key)) break;
    seen.add(stop.key);
    stops += 1;
    let named: string;
    try {
      named = (await page.locator(':focus').first().ariaSnapshot({ timeout: 1500 })).split('\n')[0] ?? '';
    } catch {
      named = '(no snapshot)';
    }
    order.push(named.trim());
    if (stop.tabIndex > 0) findings.push({ type: 'tabindex-positive', el: stop.describe, detail: `tabindex ${stop.tabIndex}` });
    if (stop.drawn) continue;
    if (!stop.inViewport) findings.push({ type: 'focus-offscreen', el: stop.describe, detail: `focused element is outside the viewport (${stop.box})` });
    // In forced colors the browser draws its own indicator when an outline is set; judge presence only.
    if (stop.indicator === 'none') findings.push({ type: 'focus-no-indicator', el: stop.describe, detail: 'no outline, shadow or border on focus' });
    else if (!forced && stop.ratio < FOCUS_RATIO) findings.push({ type: 'focus-indicator-contrast', el: stop.describe, detail: `${stop.indicator} ${stop.ratio.toFixed(2)}:1 against its background (needs 3:1)` });
    // An accessible name is a quoted string after the role: `- button "Save"`.
    if (!/"[^"]+"/.test(named) && /^- (button|link|tab|menuitem|switch|checkbox|radio|combobox|textbox|option|slider)/.test(named.trim())) {
      findings.push({ type: 'focus-unnamed', el: stop.describe, detail: named.trim() });
    }
  }
  return { stops, findings, order };
}

/** The accessibility tree of the whole body as YAML. */
export async function ariaTree(page: Page): Promise<string> {
  try {
    return await page.locator('body').ariaSnapshot({ timeout: 3000 });
  } catch {
    return '(snapshot failed)';
  }
}
