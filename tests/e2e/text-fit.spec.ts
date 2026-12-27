// UI-6 text-fit regression guard. Opens every surface with hostile text (very long titles, unbroken words,
// Turkish and CJK text, large numbers, +40% label expansion) and asserts that no text is clipped without a
// visible ellipsis plus an accessible full text, that the page never overflows horizontally, that no text is
// cut by the viewport edge, and that sibling text or text and controls never overlap.
//
// Default matrix: 9 viewports at their natural scale (the two 200% zoom cases are 960x540 and 1280x720 at
// scale 2), dark = real strings, light = strings expanded by 40% with reduced motion. Island and dock windows
// run at their fixed window size across scales. TEXTFIT_FULL=1 crosses every viewport with scales 1, 1.25,
// 1.5 and 2. TEXTFIT_JSON=<dir> writes the findings of each run as JSON. TEXTFIT_SHOTS=<dir> saves
// screenshots (failing surfaces always, key surfaces at three viewports). TEXTFIT_LIKE=<dir> adds every screenshot already present in <dir>. TEXTFIT_ONLY=<text> filters surfaces.
import { createRequire } from 'node:module';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import type { Browser, Page } from '@playwright/test';
import { DOCK_SURFACES, ISLAND_SURFACES, MAIN_SURFACES, settle } from './support/surfaces';
import type { Surface, Theme } from './support/surfaces';

const BASE = 'http://localhost:4173';
const JSON_DIR = process.env['TEXTFIT_JSON'];
const SHOTS_DIR = process.env['TEXTFIT_SHOTS'];
// TEXTFIT_LIKE=<dir>: also save every screenshot whose name already exists there (before/after pairs).
const LIKE_DIR = process.env['TEXTFIT_LIKE'];
// TEXTFIT_AXE=1: also run axe-core (contrast included) on every surface; violations become `axe:<rule>` findings.
const AXE = process.env['TEXTFIT_AXE'] === '1';
const requireFromHere = createRequire(import.meta.url);
const FULL = process.env['TEXTFIT_FULL'] === '1';
const ONLY = process.env['TEXTFIT_ONLY'];

interface Combo { readonly w: number; readonly h: number; readonly dpr: number }

const NATURAL: readonly Combo[] = [
  { w: 1024, h: 640, dpr: 1 },
  { w: 1280, h: 720, dpr: 1 },
  { w: 1366, h: 768, dpr: 1 },
  { w: 1440, h: 900, dpr: 1 },
  { w: 1536, h: 864, dpr: 1.25 },
  { w: 1920, h: 1080, dpr: 1 },
  { w: 2560, h: 1440, dpr: 1 },
  { w: 960, h: 540, dpr: 2 },
  { w: 1280, h: 720, dpr: 2 },
  // Browser zoom of the smallest window (1024x640): 150% leaves 683x427 CSS px, 200% leaves 512x320 (WCAG 1.4.4, 1.4.10).
  { w: 683, h: 427, dpr: 1.5 },
  { w: 512, h: 320, dpr: 2 },
];
const SCALES = [1, 1.25, 1.5, 2] as const;
const FULL_COMBOS: readonly Combo[] = [
  { w: 1024, h: 640 }, { w: 1280, h: 720 }, { w: 1366, h: 768 },
  { w: 1440, h: 900 }, { w: 1920, h: 1080 }, { w: 2560, h: 1440 },
].flatMap((v) => SCALES.map((dpr) => ({ ...v, dpr })));
/** Zoomed-in windows are narrower than the orbit's centre composition supports; the hub surfaces are a known gap (ADR-0032). */
const isZoomCombo = (c: Combo): boolean => c.w === 683 || c.w === 512;
const comboKey = (c: Combo): string => `${c.w}x${c.h}@${c.dpr}`;
const MAIN_COMBOS = FULL ? [...NATURAL, ...FULL_COMBOS.filter((c) => !NATURAL.some((n) => comboKey(n) === comboKey(c)))] : NATURAL;
const WINDOW_SCALES: readonly Combo[] = SCALES.map((dpr) => ({ w: 0, h: 0, dpr }));
const THEMES: readonly Theme[] = ['dark', 'light'];

interface Finding { readonly type: string; readonly el: string; readonly text: string; readonly detail: string }
interface Row extends Finding { readonly surface: string; readonly run: string; readonly shot: string }

// ---------------------------------------------------------------- measuring (runs in the page)
function measure(): Finding[] {
  const out: Finding[] = [];
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const describe = (e: Element): string => {
    const t = e.getAttribute('data-testid');
    const cls = typeof e.className === 'string' ? e.className.split(' ')[0] ?? '' : '';
    return `${e.tagName.toLowerCase()}${t ? `[${t}]` : ''}${cls ? `.${cls}` : ''}`;
  };
  const isVisible = (e: Element): boolean => {
    const probe = e as Element & { checkVisibility?: (o: object) => boolean };
    return probe.checkVisibility ? probe.checkVisibility({ opacityProperty: true, visibilityProperty: true }) : true;
  };
  interface Item { el: Element; text: string; r: DOMRect }
  const srOnly = (e: Element): boolean => {
    for (let a: Element | null = e; a && a !== document.body; a = a.parentElement) {
      const r = a.getBoundingClientRect();
      if (r.width <= 2 && r.height <= 2 && getComputedStyle(a).overflow !== 'visible') return true;
    }
    return false;
  };
  const items: Item[] = [];
  const byEl = new Map<Element, { text: string; l: number; t: number; rt: number; b: number }>();
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const text = (n.nodeValue ?? '').trim();
    const el = n.parentElement;
    if (!el || text.length === 0 || ['SCRIPT', 'STYLE', 'CANVAS', 'NOSCRIPT'].includes(el.tagName) || !isVisible(el) || srOnly(el)) continue;
    const range = document.createRange();
    range.selectNodeContents(n);
    const rects = Array.from(range.getClientRects()).filter((q) => q.width > 0 && q.height > 0);
    if (rects.length === 0) continue;
    const acc = byEl.get(el) ?? { text: '', l: Infinity, t: Infinity, rt: -Infinity, b: -Infinity };
    acc.text += `${acc.text ? ' ' : ''}${text}`;
    for (const q of rects) { acc.l = Math.min(acc.l, q.left); acc.t = Math.min(acc.t, q.top); acc.rt = Math.max(acc.rt, q.right); acc.b = Math.max(acc.b, q.bottom); }
    byEl.set(el, acc);
  }
  byEl.forEach((a, el) => {
    // Text that overflows its own clipping box is only visible inside that box.
    const own = getComputedStyle(el);
    const box = el.getBoundingClientRect();
    if (own.overflowX !== 'visible') { a.l = Math.max(a.l, box.left); a.rt = Math.min(a.rt, box.right); }
    if (own.overflowY !== 'visible') { a.t = Math.max(a.t, box.top); a.b = Math.min(a.b, box.bottom); }
    if (a.rt - a.l >= 3 && a.b - a.t >= 3) items.push({ el, text: a.text, r: new DOMRect(a.l, a.t, a.rt - a.l, a.b - a.t) });
  });
  document.querySelectorAll('[data-label]').forEach((el) => {
    const r = el.getBoundingClientRect();
    if (r.width >= 3 && r.height >= 3 && isVisible(el)) items.push({ el, text: el.getAttribute('data-label') ?? '', r });
  });

  // Favorites labels are aria-hidden copies of a planet name; hover shows the full name in the tooltip and the
  // DOM mirror announces it, so a title on the label would never be reachable (pointer-events: none).
  const isDecorativeLabel = (el: Element): boolean => el.hasAttribute('data-label') && el.closest('[aria-hidden="true"]') !== null;
  const hasFull = (el: Element, text: string): boolean => {
    // A middle-ellipsis text (branch chip) matches its full text by the part before the ellipsis.
    const head = (text.split('\u2026')[0] ?? text).slice(0, 10).toLowerCase();
    for (let a: Element | null = el, i = 0; a && i < 5; a = a.parentElement, i += 1) {
      const full = `${a.getAttribute('title') ?? ''} ${a.getAttribute('aria-label') ?? ''}`.toLowerCase();
      if (full.includes(head)) return true;
    }
    return false;
  };
  const push = (type: string, it: Item, detail: string): void => {
    out.push({ type, el: describe(it.el), text: it.text.slice(0, 60), detail });
  };
  const clippers = (el: Element): Array<{ a: Element; r: DOMRect; cs: CSSStyleDeclaration }> => {
    const list: Array<{ a: Element; r: DOMRect; cs: CSSStyleDeclaration }> = [];
    for (let a = el.parentElement; a && a !== document.documentElement; a = a.parentElement) {
      const cs = getComputedStyle(a);
      if (cs.overflowX !== 'visible' || cs.overflowY !== 'visible') list.push({ a, r: a.getBoundingClientRect(), cs });
    }
    return list;
  };
  const scrollsY = document.scrollingElement ? document.scrollingElement.scrollHeight > vh + 1 : false;
  const effective = new Map<Item, DOMRect | null>();

  for (const it of items) {
    const cs = getComputedStyle(it.el);
    const el = it.el as HTMLElement;
    if (el.scrollWidth > el.clientWidth + 1 && cs.overflowX !== 'visible') {
      if (cs.textOverflow === 'ellipsis') {
        if (!hasFull(it.el, it.text) && !isDecorativeLabel(it.el)) push('truncated-no-full-text', it, `scrollWidth ${el.scrollWidth} > clientWidth ${el.clientWidth}`);
        else if (it.el.closest('[data-testid="hub-overlay"]')) push('info-truncated', it, 'ellipsis with full text in title');
      } else push('clipped-x', it, `scrollWidth ${el.scrollWidth} > clientWidth ${el.clientWidth}, overflow ${cs.overflowX}`);
    }
    const clamp = (cs as CSSStyleDeclaration & { webkitLineClamp?: string }).webkitLineClamp;
    if ((cs.overflowY === 'hidden' || cs.overflowY === 'clip') && el.scrollHeight > el.clientHeight + 1) {
      if (clamp && clamp !== 'none') {
        if (!hasFull(it.el, it.text)) push('truncated-no-full-text', it, `line-clamp ${clamp}, scrollHeight ${el.scrollHeight} > ${el.clientHeight}`);
      } else push('clipped-y', it, `scrollHeight ${el.scrollHeight} > clientHeight ${el.clientHeight}`);
    }
    let vis: DOMRect | null = it.r;
    let scrolled = false;
    let scrolledX = false;
    for (const c of clippers(it.el)) {
      const hidden = c.cs.overflowX === 'hidden' || c.cs.overflowX === 'clip';
      const hiddenY = c.cs.overflowY === 'hidden' || c.cs.overflowY === 'clip';
      if (hidden && !scrolledX && (it.r.left < c.r.left - 1.5 || it.r.right > c.r.right + 1.5)) push('clipped-by-ancestor-x', it, `text ${Math.round(it.r.left)}-${Math.round(it.r.right)} outside ${describe(c.a)} ${Math.round(c.r.left)}-${Math.round(c.r.right)}`);
      if (hiddenY && !scrolled && (it.r.top < c.r.top - 1.5 || it.r.bottom > c.r.bottom + 1.5)) push('clipped-by-ancestor-y', it, `text ${Math.round(it.r.top)}-${Math.round(it.r.bottom)} outside ${describe(c.a)} ${Math.round(c.r.top)}-${Math.round(c.r.bottom)}`);
      if (c.cs.overflowY === 'auto' || c.cs.overflowY === 'scroll') scrolled = true;
      if (c.cs.overflowX === 'auto' || c.cs.overflowX === 'scroll') scrolledX = true;
      if (vis) {
        const l = Math.max(vis.left, c.r.left); const t = Math.max(vis.top, c.r.top);
        const rr = Math.min(vis.right, c.r.right); const b = Math.min(vis.bottom, c.r.bottom);
        vis = rr - l > 1 && b - t > 1 ? new DOMRect(l, t, rr - l, b - t) : null;
      }
    }
    effective.set(it, vis);
    if (vis) {
      if (vis.left < -1 || vis.right > vw + 1) push('edge-x', it, `x ${Math.round(vis.left)}-${Math.round(vis.right)} of ${vw}`);
      if ((vis.top < -1 || vis.bottom > vh + 1) && !scrollsY) push('edge-y', it, `y ${Math.round(vis.top)}-${Math.round(vis.bottom)} of ${vh}`);
    }
  }
  if (document.documentElement.scrollWidth > vw + 1) {
    const wide = Array.from(document.body.querySelectorAll('*'))
      .filter((n) => n.getBoundingClientRect().right > vw + 1 && n.getBoundingClientRect().width > 0)
      .slice(0, 3)
      .map((n) => describe(n) + ' right=' + Math.round(n.getBoundingClientRect().right))
      .join('; ');
    out.push({ type: 'page-overflow-x', el: 'html', text: '', detail: `scrollWidth ${document.documentElement.scrollWidth} > ${vw}: ${wide}` });
  }

  const shrink = (r: DOMRect): DOMRect => new DOMRect(r.left + 1, r.top + 1, Math.max(0, r.width - 2), Math.max(0, r.height - 2));
  const hit = (a: DOMRect, b: DOMRect): boolean => Math.min(a.right, b.right) - Math.max(a.left, b.left) > 1.5 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 1.5;
  // A control scrolled out of its list is not on screen where its raw rectangle says, so clip it like text.
  const clipToAncestors = (el: Element): DOMRect | null => {
    let vis: DOMRect | null = el.getBoundingClientRect();
    for (const c of clippers(el)) {
      if (!vis) break;
      const l = Math.max(vis.left, c.r.left); const t = Math.max(vis.top, c.r.top);
      const rr = Math.min(vis.right, c.r.right); const b = Math.min(vis.bottom, c.r.bottom);
      vis = rr - l > 1 && b - t > 1 ? new DOMRect(l, t, rr - l, b - t) : null;
    }
    return vis;
  };
  const live = items.filter((it) => effective.get(it));
  for (let i = 0; i < live.length; i += 1) {
    for (let j = i + 1; j < live.length; j += 1) {
      const a = live[i]!; const b = live[j]!;
      if (a.el.contains(b.el) || b.el.contains(a.el)) continue;
      if (hit(shrink(effective.get(a)!), shrink(effective.get(b)!))) push('text-overlap', a, `with "${b.text.slice(0, 30)}" (${describe(b.el)})`);
    }
  }
  const controls = Array.from(document.querySelectorAll('button, a[href], input, select, textarea, [role="button"], [role="tab"], [role="switch"], [role="checkbox"], [role="menuitem"]'))
    .filter((c) => isVisible(c) && c.getBoundingClientRect().width > 0);
  for (const it of live) {
    for (const c of controls) {
      if (c.contains(it.el) || it.el.contains(c)) continue;
      const shown = clipToAncestors(c);
      if (shown && hit(shrink(effective.get(it)!), shrink(shown))) push('text-control-overlap', it, `with ${describe(c)} "${(c.textContent ?? '').trim().slice(0, 24)}"`);
    }
  }
  for (const c of controls) {
    const r = c.getBoundingClientRect();
    if ((r.width < 24 || r.height < 24) && !(c instanceof HTMLInputElement && c.closest('label') && (c.closest('label')?.getBoundingClientRect().height ?? 0) >= 24)) {
      const inline = getComputedStyle(c).display === 'inline';
      if (!inline) out.push({ type: 'target-small', el: describe(c), text: (c.getAttribute('aria-label') ?? c.textContent ?? '').trim().slice(0, 40), detail: `${Math.round(r.width)}x${Math.round(r.height)}` });
    }
  }
  // Island lists scrolled to the end: the last row must sit above the bottom fade, not under it.
  for (const body of document.querySelectorAll('[class*="panelBody"]')) {
    const panel = body.closest('[data-scrollable="true"]');
    if (!panel || body.scrollHeight <= body.clientHeight + 1 || body.scrollTop + body.clientHeight < body.scrollHeight - 1) continue;
    const rows = body.querySelectorAll('li');
    const last = rows[rows.length - 1];
    if (!last) continue;
    const fadeTop = panel.getBoundingClientRect().bottom - parseFloat(getComputedStyle(panel, '::after').height);
    const bottom = last.getBoundingClientRect().bottom;
    if (bottom > fadeTop + 0.5) out.push({ type: 'last-row-under-fade', el: describe(last), text: (last.textContent ?? '').trim().slice(0, 40), detail: `row bottom ${Math.round(bottom)} > fade top ${Math.round(fadeTop)}` });
  }
  const seen = new Set<string>();
  return out.filter((f) => { const k = `${f.type}|${f.el}|${f.text}|${f.detail.slice(0, 20)}`; if (seen.has(k)) return false; seen.add(k); return true; });
}

/** Pseudo-translation: grows every short UI label by 40% so longer languages are covered. */
async function expandLabels(page: Page): Promise<void> {
  await page.evaluate(() => {
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      const v = n.nodeValue ?? '';
      const t = v.trim();
      const tag = n.parentElement?.tagName ?? '';
      if (t.length >= 4 && t.length < 40 && !['SCRIPT', 'STYLE', 'TEXTAREA'].includes(tag)) n.nodeValue = `${v} ${t.slice(0, Math.ceil(t.length * 0.4))}`;
    }
  });
}

// ---------------------------------------------------------------- runner
const shotName = (surface: string, theme: Theme, c: Combo, w: number, h: number): string => `${surface}-${theme}-${w}x${h}@${c.dpr}.png`;
const KEY_COMBOS = new Set(['1024x640@1', '1536x864@1.25', '1920x1080@1']);

interface AxeResult { readonly violations: ReadonlyArray<{ readonly id: string; readonly help: string; readonly nodes: ReadonlyArray<{ readonly target: readonly string[] }> }> }

// Document-level rules describe a web page; the island, dock and hub are windows or panels of one app, so they are skipped.
// label-content-name-mismatch is skipped on expanded (pseudo-translated) text, whose visible words no longer match aria-labels.
const AXE_PAGE_RULES = new Set(['landmark-one-main', 'page-has-heading-one', 'region']);

async function axeFindings(page: Page, expanded: boolean): Promise<Finding[]> {
  await page.addScriptTag({ path: requireFromHere.resolve('axe-core/axe.min.js') });
  const result = await page.evaluate(() => (window as unknown as { axe: { run: () => Promise<AxeResult> } }).axe.run());
  return result.violations
    .filter((v) => !AXE_PAGE_RULES.has(v.id) && !(expanded && v.id === 'label-content-name-mismatch'))
    .map((v) => ({ type: `axe:${v.id}`, el: v.nodes.map((n) => n.target.join(' ')).join(' | ').slice(0, 120), text: '', detail: v.help }));
}

async function runSurfaces(browser: Browser, label: string, theme: Theme, c: Combo, size: { w: number; h: number }, surfaces: readonly Surface[]): Promise<Row[]> {
  const rows: Row[] = [];
  const expand = theme === 'light';
  const filtered = ONLY ? surfaces.filter((s) => s.name.includes(ONLY)) : surfaces;
  for (const s of filtered) {
    const context = await browser.newContext({
      baseURL: BASE,
      viewport: { width: size.w, height: size.h },
      deviceScaleFactor: c.dpr,
      colorScheme: theme,
      reducedMotion: expand ? 'reduce' : 'no-preference',
    });
    const page = await context.newPage();
    try {
      await s.run(page, theme);
      if (expand) { await expandLabels(page); await settle(page, 150); }
      const found = await page.evaluate(measure);
      if (AXE) found.push(...(await axeFindings(page, expand)));
      const failing = found.filter((f) => !f.type.startsWith('info-'));
      const shot = shotName(s.name, theme, c, size.w, size.h);
      const inLikeDir = LIKE_DIR !== undefined && existsSync(`${LIKE_DIR}/${shot}`);
      const wantShot = SHOTS_DIR !== undefined && (inLikeDir || failing.length > 0 || (s.key === true && theme === 'dark' && KEY_COMBOS.has(`${size.w}x${size.h}@${c.dpr}`)));
      if (wantShot && SHOTS_DIR) {
        mkdirSync(SHOTS_DIR, { recursive: true });
        await page.screenshot({ path: `${SHOTS_DIR}/${shot}` });
      }
      for (const f of found) rows.push({ ...f, surface: s.name, run: label, shot: wantShot ? shot : '' });
    } catch (e) {
      rows.push({ type: 'setup-error', el: '', text: '', detail: String(e).slice(0, 200), surface: s.name, run: label, shot: '' });
    } finally {
      await context.close();
    }
  }
  return rows;
}

function report(label: string, rows: readonly Row[]): string[] {
  if (JSON_DIR) {
    mkdirSync(JSON_DIR, { recursive: true });
    writeFileSync(`${JSON_DIR}/${label.replace(/[^\w@.-]+/g, '_')}.json`, JSON.stringify(rows, null, 1));
  }
  return rows.filter((r) => !r.type.startsWith('info-')).map((r) => `${r.surface} | ${r.type} | ${r.el} | "${r.text}" | ${r.detail}`);
}

test.describe('text fit', () => {
  test.setTimeout(900_000);
  for (const theme of THEMES) {
    for (const c of MAIN_COMBOS) {
      test(`main ${c.w}x${c.h}@${c.dpr} ${theme}`, async ({ browser }) => {
        const label = `main-${c.w}x${c.h}@${c.dpr}-${theme}`;
        const surfaces = isZoomCombo(c) ? MAIN_SURFACES.filter((s) => !s.name.startsWith('orbit-hub')) : MAIN_SURFACES;
        const rows = await runSurfaces(browser, label, theme, c, { w: c.w, h: c.h }, surfaces);
        expect(report(label, rows), label).toEqual([]);
      });
    }
    for (const c of WINDOW_SCALES) {
      test(`island @${c.dpr} ${theme}`, async ({ browser }) => {
        const label = `island-640x320@${c.dpr}-${theme}`;
        const rows = await runSurfaces(browser, label, theme, c, { w: 640, h: 320 }, ISLAND_SURFACES);
        expect(report(label, rows), label).toEqual([]);
      });
      test(`dock @${c.dpr} ${theme}`, async ({ browser }) => {
        const label = `dock-960x228@${c.dpr}-${theme}`;
        const rows = await runSurfaces(browser, label, theme, c, { w: 960, h: 228 }, DOCK_SURFACES);
        expect(report(label, rows), label).toEqual([]);
      });
    }
    for (const zoom of [1, 1.5, 2] as const) {
      test(`calendar six-week month zero clipping @${zoom * 100}% ${theme}`, async ({ browser }) => {
        const context = await browser.newContext({
          baseURL: BASE,
          viewport: { width: 640, height: 320 },
          deviceScaleFactor: zoom,
          colorScheme: theme,
          reducedMotion: 'reduce',
        });
        const page = await context.newPage();
        try {
          const calSurface = ISLAND_SURFACES.find((s) => s.name === 'island-calendar-filled');
          expect(calSurface, 'island-calendar-filled surface must exist').toBeDefined();
          await calSurface!.run(page, theme);
          const check = await page.evaluate(() => {
            const panel = document.querySelector('[role="tabpanel"]');
            const grid = document.querySelector('[role="grid"]');
            const days = Array.from(document.querySelectorAll<HTMLButtonElement>('[role="grid"] button[data-day]'));
            if (!panel || !grid) return { ok: false, reason: 'missing panel or grid', count: 0, clipped: 0, minH: 0 };
            const pr = panel.getBoundingClientRect();
            let clipped = 0;
            let minH = Infinity;
            for (const btn of days) {
              const r = btn.getBoundingClientRect();
              minH = Math.min(minH, r.height);
              if (r.bottom > pr.bottom + 0.5 || r.top < pr.top - 0.5) clipped += 1;
            }
            return { ok: true, reason: '', count: days.length, clipped, minH };
          });
          expect(check.ok, check.reason).toBe(true);
          expect(check.count).toBe(42);
          expect(check.clipped).toBe(0);
          expect(check.minH).toBeGreaterThanOrEqual(24);
          const findings = (await page.evaluate(measure)).filter((f) => !f.type.startsWith('info-'));
          expect(findings).toEqual([]);
        } finally {
          await context.close();
        }
      });
    }
  }
});
