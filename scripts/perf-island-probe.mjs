// Renderer-side probe for the held-open island (PERF-1). It starts the release exe with a fresh data folder, opens the
// island on the given tab, rests the pointer on it, and then reads Chromium's own counters through the DevTools
// protocol for a few windows of ten seconds: layouts, style recalculations, script and task time, JS heap and DOM nodes.
// It prints counts only; no titles, no addresses, no file contents.
//
//   node scripts/perf-island-probe.mjs --tabs calendar --feeds 1 --events 300 [--windows 3]
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import process from 'node:process';
import { setTimeout as sleep } from 'node:timers/promises';
import { removeFeedCredentials, seedFeeds } from './lib/seed-feeds.mjs';
import { App, Probe, removeDirectory, runningCopies, until } from './lib/desktop-app.mjs';
import { islandSpot, openIslandTabs, screenGeometry, seed, surfacePage } from './measure-release.mjs';

const WINDOW_SECONDS = 10;

function parse(argv) {
  const options = { exe: resolve('src-tauri/target/release/orbit-os.exe'), tabs: 'calendar', feeds: 1, events: 300, windows: 3, favorites: 12, dock: 'on', settle: 45, logs: 'off', out: '' };
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i].replace(/^--/, '');
    if (!(key in options)) throw new Error(`unknown option ${argv[i]}`);
    options[key] = typeof options[key] === 'number' ? Number(argv[i + 1]) : argv[i + 1];
  }
  return options;
}

const COUNTERS = ['LayoutCount', 'RecalcStyleCount', 'LayoutDuration', 'RecalcStyleDuration', 'ScriptDuration', 'TaskDuration', 'JSHeapUsedSize', 'Nodes', 'Documents'];
const LEVELS = new Set(['JSHeapUsedSize', 'Nodes', 'Documents']);

async function readMetrics(session) {
  const { metrics } = await session.send('Performance.getMetrics');
  return Object.fromEntries(metrics.filter((m) => COUNTERS.includes(m.name)).map((m) => [m.name, m.value]));
}

/** Which surface a page is: the query string of the app's own URL, never a title. */
function surfaceOf(page) {
  const match = /surface=(\w+)/.exec(page.url());
  return match === null ? 'main' : match[1];
}

async function processCpu(browserSession) {
  const { processInfo } = await browserSession.send('SystemInfo.getProcessInfo');
  return new Map(processInfo.map((p) => [p.id, { type: p.type, cpu: p.cpuTime }]));
}

async function collect(browser, options) {
  const pages = browser.contexts()[0].pages();
  const sessions = [];
  for (const page of pages) {
    const session = await page.context().newCDPSession(page);
    await session.send('Performance.enable');
    sessions.push({ surface: surfaceOf(page), session });
  }
  const browserSession = await browser.newBrowserCDPSession();
  const rows = [];
  for (let w = 0; w < options.windows; w += 1) {
    const before = await Promise.all(sessions.map((s) => readMetrics(s.session)));
    const cpuBefore = await processCpu(browserSession);
    await sleep(WINDOW_SECONDS * 1000);
    const after = await Promise.all(sessions.map((s) => readMetrics(s.session)));
    const cpuAfter = await processCpu(browserSession);
    const row = { pages: {}, processes: [] };
    sessions.forEach((s, i) => {
      const entry = {};
      for (const name of COUNTERS) entry[name] = LEVELS.has(name) ? after[i][name] : Number(((after[i][name] - before[i][name]) / WINDOW_SECONDS).toFixed(4));
      row.pages[s.surface] = entry;
    });
    for (const [id, now] of cpuAfter) {
      const was = cpuBefore.get(id);
      if (was !== undefined) row.processes.push({ type: now.type, cpuPercent: Number((((now.cpu - was.cpu) / WINDOW_SECONDS) * 100).toFixed(1)) });
    }
    rows.push(row);
  }
  return rows;
}

async function run(options) {
  const probe = new Probe();
  const screen = screenGeometry();
  await probe.ask('move 5 5');
  const dataDir = App.dataDirectory();
  let app;
  let feedIds = [];
  try {
    await seed(options, dataDir);
    await sleep(2000);
    if (options.feeds > 0) feedIds = seedFeeds(dataDir, options.feeds, options.events);
    app = await App.start(dataDir, ['--window-mode', 'floating'], options.exe);
    await until('the ready marker', () => app.log().includes('ready'), Boolean, 60_000);
    await until('the window', () => app.window(probe), (found) => found?.visible);
    const visible = (await probe.ask(`windows ${app.pid}`)).filter((w) => w.class === 'Tauri Window' && w.visible);
    const main = visible.sort((p, q) => q.width * q.height - p.width * p.height)[0];
    await probe.ask(`top ${main.hwnd}`);
    const spot = islandSpot(screen, await probe.ask(`windows ${app.pid}`));
    await probe.ask(`move ${spot.x} ${spot.y}`);
    await openIslandTabs(app, options.tabs, true);
    await probe.ask(`move ${spot.x} ${spot.y}`);
    await probe.ask('other normal');
    await probe.ask(`move ${spot.x} ${spot.y}`);
    await sleep(options.settle * 1000);
    const { browser } = await surfacePage(app, 'island');
    try {
      const rows = await collect(browser, options);
      const lines = app.log().split('\n').filter((line) => /state|tier|focus|window mode|overlay|resting/i.test(line)).slice(-30);
      return { rows, lines };
    } finally {
      await browser.close().catch(() => undefined);
    }
  } finally {
    await probe.ask('other close').catch(() => undefined);
    await app?.kill();
    removeFeedCredentials(feedIds);
    await removeDirectory(dataDir).catch(() => undefined);
    probe.close();
  }
}

const options = parse(process.argv.slice(2));
if (runningCopies() !== 0) throw new Error('Orbit OS is running. Quit it first.');
const { rows, lines } = await run(options);
if (options.logs === 'on') process.stderr.write(`${lines.join('\n')}\n`);
process.stdout.write(`${JSON.stringify({ tabs: options.tabs, feeds: options.feeds, events: options.events, windowSeconds: WINDOW_SECONDS, rows }, null, 1)}\n`);
if (options.out !== '') {
  mkdirSync(options.out, { recursive: true });
  writeFileSync(join(options.out, 'probe.json'), JSON.stringify(rows, null, 1));
}
