/* global window, document -- only inside functions that run in the page */
// Release memory and CPU measurement, orchestration (ADR-0030). Start it through scripts/measure-release.ps1.
//
//   node scripts/measure-release.mjs --exe <path> --favorites 12 --dock on --runs 3 --label ui6b [--feeds 2]
//     [--tabs calendar --hold island]   keeps the island expanded on the last tab, pointer resting on it
//
// One run: a fresh data directory, a first launch that seeds the settings and the favorites, a second launch
// that is measured (all five island tabs opened once, the window pinned on top, the pointer parked outside the
// app), the settle time, then scripts/measure-release.ps1 samples the whole process tree. A run in which the pointer
// moved, a window was covered by another program, or the exe turned out to be a dev build is thrown away and
// repeated. The program ends only the processes that it started and leaves no Run-key entry behind.
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import process from 'node:process';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { chromium } from '@playwright/test';
import { removeFeedCredentials, seedFeeds } from './lib/seed-feeds.mjs';
import { App, Probe, hasRunEntry, removeDirectory, runningCopies, until } from './lib/desktop-app.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = join(HERE, '..');
const SAMPLER = join(HERE, 'measure-release.ps1');
const DEFAULT_EXE = join(REPO, 'src-tauri', 'target', 'release', 'orbit-os.exe');
// `five` is the island before UI-3b, kept so the memory cost of the new tabs can be measured against it.
// `all` ends on Music, so a scenario that keeps the island open has the Music tab active.
const TAB_SETS = {
  five: ['workbench', 'agenda', 'search', 'notes', 'todo'],
  all: ['workbench', 'agenda', 'search', 'notes', 'todo', 'controls', 'widgets', 'music'],
  // UI-7b: ends on the Calendar tab, so the island stays open on the month grid (the heaviest new view).
  calendar: ['workbench', 'search', 'notes', 'todo', 'controls', 'widgets', 'music', 'agenda'],
};
const MAX_ATTEMPTS = 4;
// WebView2 reports the dev server for a build that was not made with the custom-protocol feature.
const DEV_URL = /^https?:\/\/localhost:1420/;

function parseArguments(argv) {
  const options = { exe: DEFAULT_EXE, favorites: 12, dock: 'on', windowSize: '', park: '', mainTrim: 'on', tabs: 'all', runs: 1, settle: 60, samples: 36, interval: 5, out: '', label: 'run', feeds: 0, events: 300, hold: '' };
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i]?.replace(/^--/, '');
    const value = argv[i + 1];
    if (key === undefined || value === undefined) throw new Error(`missing value for ${argv[i]}`);
    if (key === 'window-size') options.windowSize = value;
    else if (key === 'main-trim') options.mainTrim = value;
    else if (key === 'park') options.park = value;
    else if (key === 'tabs') options.tabs = value;
    else if (key === 'hold') options.hold = value;
    else if (['exe', 'dock', 'out', 'label'].includes(key)) options[key] = value;
    else if (['favorites', 'runs', 'settle', 'samples', 'interval', 'feeds', 'events'].includes(key)) options[key] = Number(value);
    else throw new Error(`unknown option ${argv[i]}`);
  }
  options.exe = resolve(options.exe);
  if (options.out === '') options.out = join(REPO, 'test-results', 'measure-release', new Date().toISOString().replaceAll(/[:.]/g, '-'));
  return options;
}

function powershell(script) {
  return execFileSync('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-Command', script], { encoding: 'utf8' }).trim();
}

/** Primary screen size in physical pixels and the system scale, as the sampler sees them. */
export function screenGeometry() {
  const script = `
Add-Type -TypeDefinition 'using System.Runtime.InteropServices; public static class S { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i); [DllImport("user32.dll")] public static extern uint GetDpiForSystem(); }'
[void][S]::SetProcessDPIAware()
@{ width = [S]::GetSystemMetrics(0); height = [S]::GetSystemMetrics(1); scale = [S]::GetDpiForSystem() / 96 } | ConvertTo-Json -Compress`;
  return JSON.parse(powershell(script));
}

/** Where the pointer is, in physical pixels. */
export function cursorPosition() {
  const script = `
Add-Type -TypeDefinition 'using System.Runtime.InteropServices; public static class C { [StructLayout(LayoutKind.Sequential)] public struct P { public int X, Y; } [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern bool GetCursorPos(out P p); }'
[void][C]::SetProcessDPIAware(); $p = New-Object C+P; [void][C]::GetCursorPos([ref]$p); @{ x = $p.X; y = $p.Y } | ConvertTo-Json -Compress`;
  return JSON.parse(powershell(script));
}

/** A point on the desktop that is no part of the island or dock approach bands and under none of the app windows. */
export function parkingSpot(screen, windows) {
  const top = 320 * screen.scale + 40;
  const bottom = screen.height - 280 * screen.scale - 40;
  for (let x = 24; x < screen.width; x += 40) {
    for (let y = Math.round(top); y < bottom; y += 40) {
      const inside = windows.some((w) => w.visible && x >= w.x - 8 && x < w.x + w.width + 8 && y >= w.y - 8 && y < w.y + w.height + 8);
      if (!inside) return { x, y };
    }
  }
  throw new Error('no free place on the desktop to park the pointer; use a larger display or a smaller window size');
}

/**
 * On the pill: the top middle of the island window (560 x 256 logical pixels). The pointer has to be there before the
 * island is opened and stay there; the island collapses when the pointer is not inside its current hit rectangle, and
 * a pointer in the middle of the window is outside the rectangle of the collapsed pill.
 */
export function islandSpot(screen, windows) {
  const near = (value, logical) => Math.abs(value - logical * screen.scale) <= logical * screen.scale * 0.12;
  const island = windows.find((w) => w.class === 'Tauri Window' && w.visible && w.y <= 4 && near(w.width, 560) && near(w.height, 256));
  if (island === undefined) throw new Error('the island window is not open; cannot rest the pointer on it');
  return { x: Math.round(island.x + island.width / 2), y: Math.round(island.y + 6 * screen.scale) };
}

export async function surfacePage(app, surface) {
  const url = `http://127.0.0.1:${app.port}`;
  const browser = await chromium.connectOverCDP(url);
  const pages = browser.contexts()[0].pages();
  const page = await until(`the ${surface} page`, () => pages.concat(browser.contexts()[0].pages()).find((p) => (surface === 'main' ? p.url().startsWith('http') && !p.url().includes('surface=') : p.url().includes(`surface=${surface}`))), Boolean, 30_000);
  return { browser, page };
}

export async function withMainPage(app, work) {
  const { browser, page } = await surfacePage(app, 'main');
  try {
    await page.waitForFunction(() => window.__TAURI_INTERNALS__?.invoke !== undefined);
    return await work(page);
  } finally {
    await browser.close().catch(() => undefined);
  }
}

export function invoke(page, command, args) {
  return page.evaluate(([name, input]) => window.__TAURI_INTERNALS__.invoke(name, input), [command, args]);
}

/** First launch: onboarding done, motion full, island and dock settings, the favorites. Also proves a release build. */
export async function seed(options, dataDir) {
  const app = await App.start(dataDir, ['--window-mode', 'floating'], options.exe);
  try {
    await until('the ready marker', () => app.log().includes('ready'), Boolean, 60_000);
    const dock = options.dock === 'on';
    return await withMainPage(app, async (page) => {
      const url = page.url();
      if (DEV_URL.test(url)) throw new Error(`${options.exe} is a dev-flagged build (it loads ${url}); build it with pnpm tauri build --no-bundle`);
      const set = (key, value) => invoke(page, 'settings_set', { change: { key, value } });
      await set('onboardingCompleted', true);
      await set('motion', 'full');
      await set('islandEnabled', true);
      if (dock) {
        await set('dockEnabled', true);
        await set('dockVisibility', 'autohide');
      }
      let apps = [];
      for (let i = 0; options.favorites > 0 && i < 40 && apps.length < options.favorites; i += 1) {
        const snapshot = await invoke(page, 'planets_list', undefined);
        apps = snapshot.planets.filter((planet) => planet.providerId === 'apps');
        if (apps.length < options.favorites) await sleep(1000);
      }
      if (apps.length < options.favorites) throw new Error(`only ${apps.length} apps found for ${options.favorites} favorites`);
      if (options.favorites > 0) await invoke(page, 'orbit_set_favorites', { planetIds: apps.slice(0, options.favorites).map((planet) => planet.id) });
      return url;
    });
  } finally {
    await app.kill();
  }
}

export async function openIslandTabs(app, tabs = 'all', hold = false) {
  const { browser, page } = await surfacePage(app, 'island');
  try {
    // With the pointer already on the pill the pill is still moving into its hover state, so a pointer click would wait
    // for it to be stable; the DOM click does not.
    if (hold) await page.waitForSelector('[data-testid="island-pill"]');
    if (hold) await page.evaluate(() => document.querySelector('[data-testid="island-pill"]')?.click());
    else await page.getByTestId('island-pill').click();
    await page.waitForTimeout(1500);
    for (const name of TAB_SETS[tabs] ?? TAB_SETS.all) {
      await page.evaluate((id) => document.getElementById(`island-tab-${id}`)?.click(), name);
      await page.waitForTimeout(800);
    }
    if (!hold) await page.keyboard.press('Escape');
    await page.waitForTimeout(1500);
  } finally {
    await browser.close().catch(() => undefined);
  }
}

function resizeWindow(hwnd, size) {
  const [width, height] = size.split('x').map(Number);
  powershell(`
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class R { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int h2, uint flags); }'
[void][R]::SetProcessDPIAware(); [void][R]::SetWindowPos([IntPtr]${hwnd}, [IntPtr]::Zero, 0, 0, ${width}, ${height}, 0x0006 -bor 0x0010)`);
}

async function oneAttempt(options, probe, screen, csvPath) {
  // A pointer left on the island or the dock by the previous run would open the new app expanded.
  await probe.ask('move 5 5');
  const dataDir = App.dataDirectory();
  let app;
  let feedIds = [];
  try {
    const url = await seed(options, dataDir);
    await sleep(2000);
    // --feeds N: N fake calendar feeds with cached events, so the resting cost of configured feeds is measured with no network.
    if (options.feeds > 0) feedIds = seedFeeds(dataDir, options.feeds, options.events);
    if (options.mainTrim === 'off') process.env.ORBIT_MAIN_TRIM = 'off';
    app = await App.start(dataDir, ['--window-mode', 'floating'], options.exe);
    delete process.env.ORBIT_MAIN_TRIM;
    await until('the ready marker', () => app.log().includes('ready'), Boolean, 60_000);
    await until('the window', () => app.window(probe), (found) => found?.visible);
    const visible = (await probe.ask(`windows ${app.pid}`)).filter((w) => w.class === 'Tauri Window' && w.visible);
    const main = visible.sort((p, q) => q.width * q.height - p.width * p.height)[0];
    await probe.ask(`top ${main.hwnd}`);
    if (options.windowSize !== '') resizeWindow(main.hwnd, options.windowSize);
    const holdIsland = options.hold === 'island';
    if (holdIsland) {
      const early = islandSpot(screen, await probe.ask(`windows ${app.pid}`));
      await probe.ask(`move ${early.x} ${early.y}`);
    }
    await openIslandTabs(app, options.tabs, holdIsland);
    const windows = await probe.ask(`windows ${app.pid}`);
    const spot = holdIsland ? islandSpot(screen, windows) : options.park === '' ? parkingSpot(screen, windows.filter((w) => w.class === 'Tauri Window')) : Object.fromEntries(['x', 'y'].map((key, i) => [key, Number(options.park.split(',')[i])]));
    await probe.ask(`move ${spot.x} ${spot.y}`);
    await probe.ask('other normal'); // takes the focus: a focused floating window does not rest
    await probe.ask(`move ${spot.x} ${spot.y}`);
    const parked = cursorPosition();
    process.stdout.write(`  parked the pointer at ${parked.x},${parked.y}; settling ${options.settle} s\n`);
    await sleep(options.settle * 1000);
    const args = ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', SAMPLER, '-ProcessId', String(app.pid), '-Samples', String(options.samples), '-IntervalSeconds', String(options.interval), '-Csv', csvPath, '-LogDirectory', join(dataDir, 'logs'), '-ParkX', String(parked.x), '-ParkY', String(parked.y)];
    const summary = JSON.parse(execFileSync('powershell.exe', args, { encoding: 'utf8', maxBuffer: 1 << 24 }));
    const buildLog = app.log();
    return { summary, url, release: !DEV_URL.test(url), buildFlag: /is_dev_build=(\w+)/.exec(buildLog)?.[1] ?? 'not logged', spot };
  } finally {
    await probe.ask('other close').catch(() => undefined);
    await app?.kill();
    removeFeedCredentials(feedIds);
    await removeDirectory(dataDir).catch(() => undefined);
  }
}

function fmt(range) {
  return `${range.median} (${range.min} to ${range.max})`;
}

async function main() {
  const options = parseArguments(process.argv.slice(2));
  if (runningCopies() !== 0) throw new Error('Orbit OS is running. Quit it first.');
  mkdirSync(options.out, { recursive: true });
  const screen = screenGeometry();
  const probe = new Probe();
  const results = [];
  try {
    for (let run = 1; run <= options.runs; run += 1) {
      for (let attempt = 1; ; attempt += 1) {
        process.stdout.write(`${options.label} run ${run} attempt ${attempt}\n`);
        const csvPath = join(options.out, `${options.label}-run${run}-series.csv`);
        const result = await oneAttempt(options, probe, screen, csvPath);
        const { summary } = result;
        const problems = [
          summary.pointerMoved ? 'the pointer moved' : '',
          summary.coveredSamples > 0 ? `${summary.coveredSamples} samples with a covered window` : '',
          summary.unexpectedProcessTree ? `unexpected process tree (procs=${summary.maxTreeProcesses}, renderers=${summary.maxRenderers})` : '',
          result.release ? '' : 'dev build',
        ].filter(Boolean);
        if (problems.length === 0) {
          results.push({ run, ...result });
          writeFileSync(join(options.out, `${options.label}-run${run}.json`), JSON.stringify({ options, run, ...result }, null, 2));
          process.stdout.write(`  private MB median ${fmt(summary.private)}; gpu ${fmt(summary.gpu)}; cpu median ${summary.cpuMedianPercentOfOneCore}% max30s ${summary.cpuMax30sPercentOfOneCore}%\n`);
          break;
        }
        process.stdout.write(`  discarded: ${problems.join(', ')}\n`);
        if (attempt === MAX_ATTEMPTS) throw new Error(`run ${run} failed ${MAX_ATTEMPTS} times: ${problems.join(', ')}`);
      }
    }
  } finally {
    probe.close();
  }
  if (hasRunEntry()) throw new Error('a Run-key entry for Orbit OS exists');
  if (runningCopies() !== 0) throw new Error('an Orbit OS process is still running');
  const medians = results.map((r) => r.summary.private.median);
  const all = results.flatMap((r) => r.summary.privateSeries.slice(-Math.ceil(90 / options.interval)));
  const total = {
    label: options.label, exe: options.exe, favorites: options.favorites, dock: options.dock, runs: results.length,
    runMedians: medians, medianOfMedians: medians.slice().sort((a, b) => a - b)[Math.floor(medians.length / 2)],
    minSample: Math.min(...all), maxSample: Math.max(...all),
    cpuMedianPerRun: results.map((r) => r.summary.cpuMedianPercentOfOneCore),
    cpuMax30sPerRun: results.map((r) => r.summary.cpuMax30sPercentOfOneCore),
    gpuMedianPerRun: results.map((r) => r.summary.gpu.median),
  };
  writeFileSync(join(options.out, `${options.label}-summary.json`), JSON.stringify(total, null, 2));
  process.stdout.write(`SUMMARY ${JSON.stringify(total)}\n`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((error) => {
    process.stderr.write(`${error.stack ?? error}\n`);
    process.exitCode = 1;
  });
}
