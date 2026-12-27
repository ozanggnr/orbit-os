// Real-binary checks that no browser test can make (M10b-2): wake parity after the memory trim, cold start and
// the frame tiers. Needs a release exe from `pnpm tauri build --no-bundle`; a dev-flagged build is refused.
//
//   node scripts/measure-wake.mjs --mode wake  --count 10     parity and wake latency after the trim
//   node scripts/measure-wake.mjs --mode gaps  --count 10     frames and longest gap after a wake, with no capture
//   node scripts/measure-wake.mjs --mode cold  --count 10     process start to first window (existing data dir), and fresh
//   node scripts/measure-wake.mjs --mode tiers                frame tier and fps per second from ORBIT_DIAG=1
//   node scripts/measure-wake.mjs --mode static               the same with the motion setting on "reduced" (the static tier)
//
// Do not touch the mouse while it runs. It ends only the processes that it started. Results go to
// test-results/measure-wake/<time>/<mode>.json. Nothing logged here is a title, a name or content.
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import process from 'node:process';
import { performance } from 'node:perf_hooks';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { App, Probe, removeDirectory, runningCopies, until } from './lib/desktop-app.mjs';
import { compareImages, contentFraction, decodePng } from './lib/png.mjs';
import { invoke, parkingSpot, screenGeometry, seed, surfacePage, withMainPage } from './measure-release.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = join(HERE, '..');
const TRIM_AFTER_S = 15;
/** The first correct frame after a wake may differ from the trimmed frame by this share of pixels (a frame of drift). */
const PARITY_MAX_FRACTION = 0.01;
const WAKE_TARGET_MS = 150;
const WAKE_SETTLE_MS = 2500;
const WIGGLE_HOLD_MS = 3000;
const FRAME_GAP_LIMIT_MS = 100;

function parseArguments(argv) {
  const options = { mode: 'wake', exe: join(REPO, 'src-tauri', 'target', 'release', 'orbit-os.exe'), count: 10, favorites: 12, out: '' };
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i]?.replace(/^--/, '');
    const value = argv[i + 1];
    if (key === undefined || value === undefined) throw new Error(`missing value for ${argv[i]}`);
    if (key === 'mode' || key === 'out') options[key] = value;
    else if (key === 'exe') options.exe = resolve(value);
    else if (key === 'count' || key === 'favorites') options[key] = Number(value);
    else throw new Error(`unknown option ${argv[i]}`);
  }
  if (options.out === '') options.out = join(REPO, 'test-results', 'measure-wake', new Date().toISOString().replaceAll(/[:.]/g, '-'));
  return options;
}

const median = (values) => {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted.length === 0 ? 0 : sorted[Math.floor(sorted.length / 2)];
};
const round = (value) => Math.round(value * 10) / 10;

/** The `frame stats` lines that ORBIT_DIAG=1 writes, in order. Numbers and a tier name only. */
export function diagLines(logText) {
  const pattern = /tier=(\w+) frames=(\d+) frame_p95_ms=([\d.]+) frame_max_ms=([\d.]+) render_p95_ms=([\d.]+) step_max_ms=([\d.]+)(?: wake_ms=(-?[\d.]+) first_frame_epoch_ms=(-?[\d.]+))?/g;
  return [...logText.matchAll(pattern)].map((m) => ({
    tier: m[1], frames: Number(m[2]), frameP95Ms: Number(m[3]), frameMaxMs: Number(m[4]), renderP95Ms: Number(m[5]), stepMaxMs: Number(m[6]),
    wakeMs: m[7] === undefined || Number(m[7]) < 0 ? null : Number(m[7]),
    firstFrameEpochMs: m[8] === undefined || Number(m[8]) < 0 ? null : Number(m[8]),
  }));
}

async function startMeasured(options, dataDir, probe) {
  process.env.ORBIT_DIAG = '1';
  const app = await App.start(dataDir, ['--window-mode', 'floating'], options.exe);
  delete process.env.ORBIT_DIAG;
  await until('the ready marker', () => app.log().includes('ready'), Boolean, 60_000);
  const main = await until('the window', () => app.window(probe), (found) => found?.visible);
  await probe.ask(`top ${main.hwnd}`);
  await probe.ask('other normal'); // takes the focus away: a focused window does not rest
  return { app, main };
}

async function shotOf(page) {
  return decodePng(await page.screenshot({ type: 'png' }));
}

const trimCount = (app) => (app.log().match(/main webview memory level low=true/g) ?? []).length;

/** Pointer out of every Orbit window, then wait for the trim to engage (it logs once). */
async function restUntilTrimmed(app, probe, spot) {
  const before = trimCount(app);
  await probe.ask(`move ${spot.x} ${spot.y}`);
  await until('the trim', () => trimCount(app), (count) => count > before, (TRIM_AFTER_S + 20) * 1000);
}

async function oneWake(app, probe, page, spot, centre) {
  await restUntilTrimmed(app, probe, spot);
  await sleep(1500);
  const trimmed = await shotOf(page);
  const started = performance.now();
  await probe.ask(`move ${centre.x} ${centre.y}`);
  let isFound = false;
  let firstFraction = null;
  let blankSeen = contentFraction(trimmed) <= 0.01;
  while (performance.now() - started < 4000 && !isFound) {
    const frame = await shotOf(page);
    const isBlank = contentFraction(frame) <= 0.01;
    blankSeen = blankSeen || isBlank;
    const fraction = compareImages(trimmed, frame, { tolerance: 24 }).fraction;
    if (!isBlank && fraction <= PARITY_MAX_FRACTION) {
      isFound = true;
      firstFraction = fraction;
    }
  }
  await sleep(800);
  const settled = compareImages(trimmed, await shotOf(page), { tolerance: 24 }).fraction;
  return { parityFraction: firstFraction ?? 1, settledDriftFraction: settled, isBlank: blankSeen };
}

async function wakeMode(options, probe) {
  const dataDir = App.dataDirectory();
  try {
    await seed({ ...options, dock: 'on' }, dataDir);
    const { app, main } = await startMeasured(options, dataDir, probe);
    const screen = screenGeometry();
    const windows = await probe.ask(`windows ${app.pid}`);
    const spot = parkingSpot(screen, windows.filter((w) => w.class === 'Tauri Window'));
    const centre = { x: Math.round(main.x + main.width / 2), y: Math.round(main.y + main.height / 2) };
    const { browser, page } = await surfacePage(app, 'main');
    try {
      await probe.ask(`move ${spot.x} ${spot.y}`);
      await sleep(2000);
      const early = await shotOf(page); // before the trim, while the orbit still drifts
      const runs = [];
      for (let i = 0; i < options.count; i += 1) runs.push(await oneWake(app, probe, page, spot, centre));
      const late = await shotOf(page);
      await probe.ask(`move ${spot.x} ${spot.y}`);
      return {
        mode: 'wake', scale: screen.scale, wakes: runs.length,
        firstFrameFoundInWindow: runs.filter((r) => r.parityFraction < 1).length,
        parityFractionMax: Math.max(...runs.map((r) => r.parityFraction)), maxAllowedFraction: PARITY_MAX_FRACTION,
        settledDriftFractionMax: Math.max(...runs.map((r) => r.settledDriftFraction)), wakesWithABlankFrame: runs.filter((r) => r.isBlank).length,
        earlyVersusLateFraction: compareImages(early, late, { tolerance: 24 }).fraction,
        note: 'wake latency is not measured here: a CDP screenshot costs 300 ms or more, longer than the 150 ms target; see mode gaps',
      };
    } finally {
      await browser.close().catch(() => undefined);
      await app.kill();
    }
  } finally {
    await removeDirectory(dataDir).catch(() => undefined);
  }
}

/** Wake without any capture, so that nothing disturbs the page: frames and the longest gap in the seconds after a wake. */
async function gapsMode(options, probe) {
  const dataDir = App.dataDirectory();
  try {
    await seed({ ...options, dock: 'on' }, dataDir);
    const { app, main } = await startMeasured(options, dataDir, probe);
    const spot = parkingSpot(screenGeometry(), (await probe.ask(`windows ${app.pid}`)).filter((w) => w.class === 'Tauri Window'));
    const centre = { x: Math.round(main.x + main.width / 2), y: Math.round(main.y + main.height / 2) };
    try {
      const wakes = [];
      for (let i = 0; i < options.count; i += 1) {
        await restUntilTrimmed(app, probe, spot);
        await sleep(1500);
        const mark = diagLines(app.log()).length;
        await probe.ask(`move ${centre.x} ${centre.y}`);
        await sleep(WAKE_SETTLE_MS);
        const seconds = diagLines(app.log()).slice(mark).filter((l) => l.tier === 'Interacting' && l.frames > 0);
        const marks = seconds.map((l) => l.wakeMs).filter((v) => v !== null);
        wakes.push({ seconds: seconds.length, firstSecondFrames: seconds[0]?.frames ?? 0, maxGapMs: Math.max(0, ...seconds.map((l) => l.frameMaxMs)), wakeMs: marks.length === 0 ? null : Math.max(...marks) });
      }
      await probe.ask(`move ${spot.x} ${spot.y}`);
      return {
        mode: 'gaps', wakes: wakes.length, frameGapLimitMs: FRAME_GAP_LIMIT_MS, wakeTargetMs: WAKE_TARGET_MS,
        wakesWithoutFrames: wakes.filter((w) => w.seconds === 0).length,
        maxGapMs: { median: round(median(wakes.map((w) => w.maxGapMs))), max: Math.max(...wakes.map((w) => w.maxGapMs)) },
        firstSecondFramesMedian: median(wakes.map((w) => w.firstSecondFrames)),
        // The page's own marks: first pointer move after the rest to the end of the first frame drawn after it.
        wakeMs: {
          measured: wakes.filter((w) => w.wakeMs !== null).length,
          median: round(median(wakes.filter((w) => w.wakeMs !== null).map((w) => w.wakeMs))),
          max: Math.max(0, ...wakes.map((w) => w.wakeMs ?? 0)),
          targetMs: WAKE_TARGET_MS,
        },
        series: wakes,
      };
    } finally {
      await app.kill();
    }
  } finally {
    await removeDirectory(dataDir).catch(() => undefined);
  }
}

/** `expectFrame`: false for a fresh data directory, which shows the first-run screen and no orbit to draw. */
async function oneColdStart(options, dataDir, probe, expectFrame) {
  const started = performance.now();
  const spawnedAtEpochMs = Date.now();
  process.env.ORBIT_DIAG = '1'; // the page then reports when it drew its first frame
  const app = await App.start(dataDir, ['--window-mode', 'floating'], options.exe);
  delete process.env.ORBIT_DIAG;
  try {
    // With an existing data directory the log still holds the marker of earlier runs, so readyMs is only valid for a fresh one.
    const readyMs = await until('the ready marker', () => (app.log().includes('ready') ? performance.now() - started : null), (v) => v !== null, 60_000);
    const windowMs = await until('the window', async () => ((await app.window(probe))?.visible ? performance.now() - started : null), (v) => v !== null, 60_000);
    // The page reports once a second, so the report with the first frame comes within about two seconds.
    if (!expectFrame) return { readyMs: round(readyMs), windowMs: round(windowMs) };
    const firstFrameEpochMs = await until('the first frame report', () => diagLines(app.log()).find((l) => l.firstFrameEpochMs !== null && l.firstFrameEpochMs >= spawnedAtEpochMs)?.firstFrameEpochMs ?? null, (v) => v !== null, 30_000);
    return { readyMs: round(readyMs), windowMs: round(windowMs), firstFrameMs: round(firstFrameEpochMs - spawnedAtEpochMs) };
  } finally {
    await app.kill();
  }
}

function summarize(list) {
  const pick = (key) => {
    const values = list.map((r) => r[key]).filter((v) => v !== undefined);
    return values.length === 0 ? null : { median: median(values), max: Math.max(...values), n: values.length };
  };
  return { n: list.length, windowMs: pick('windowMs'), readyMs: pick('readyMs'), firstFrameMs: pick('firstFrameMs') };
}

async function coldMode(options, probe) {
  const existing = App.dataDirectory();
  try {
    await seed({ ...options, dock: 'on' }, existing);
    const withData = [];
    for (let i = 0; i < options.count; i += 1) withData.push(await oneColdStart(options, existing, probe, true));
    const fresh = [];
    for (let i = 0; i < Math.min(5, options.count); i += 1) {
      const directory = App.dataDirectory();
      try {
        fresh.push(await oneColdStart(options, directory, probe, false));
      } finally {
        await removeDirectory(directory).catch(() => undefined);
      }
    }
    return { mode: 'cold', existingDataDir: summarize(withData), freshDataDir: summarize(fresh), gateMs: 1500, series: { withData, fresh } };
  } finally {
    await removeDirectory(existing).catch(() => undefined);
  }
}

const pickMedian = (list, key) => round(median(list.map((l) => l[key])));

async function wiggle(probe, a, b, times) {
  for (let i = 0; i < times; i += 1) {
    const point = i % 2 === 0 ? a : b;
    await probe.ask(`move ${point.x} ${point.y}`);
    await sleep(WIGGLE_HOLD_MS);
  }
}

async function tiersMode(options, probe) {
  const dataDir = App.dataDirectory();
  try {
    await seed({ ...options, dock: 'on' }, dataDir);
    const { app, main } = await startMeasured(options, dataDir, probe);
    const spot = parkingSpot(screenGeometry(), (await probe.ask(`windows ${app.pid}`)).filter((w) => w.class === 'Tauri Window'));
    const a = { x: Math.round(main.x + main.width * 0.4), y: Math.round(main.y + main.height * 0.4) };
    const b = { x: Math.round(main.x + main.width * 0.6), y: Math.round(main.y + main.height * 0.6) };
    try {
      const start = diagLines(app.log()).length;
      await wiggle(probe, a, b, 8);
      const interacting = diagLines(app.log()).slice(start).filter((l) => l.tier === 'Interacting' && l.frames > 0);
      const afterMove = diagLines(app.log()).length;
      await probe.ask(`move ${spot.x} ${spot.y}`);
      await sleep(24_000);
      const resting = diagLines(app.log()).slice(afterMove).filter((l) => l.tier === 'Resting');
      const drifting = resting.filter((l) => l.frames > 0);
      const frozen = resting.slice(-5);
      const beforeHide = diagLines(app.log()).length;
      await probe.ask(`minimize ${main.hwnd}`);
      await sleep(6000);
      const hidden = diagLines(app.log()).slice(beforeHide);
      return {
        mode: 'tiers',
        interacting: { seconds: interacting.length, fps: pickMedian(interacting, 'frames'), frameP95Ms: pickMedian(interacting, 'frameP95Ms'), renderP95Ms: pickMedian(interacting, 'renderP95Ms'), stepMaxMs: Math.max(0, ...interacting.map((l) => l.stepMaxMs)), expectedFps: 60 },
        restingDrift: { seconds: drifting.length, fps: pickMedian(drifting, 'frames'), frameP95Ms: pickMedian(drifting, 'frameP95Ms'), expectedFps: 20 },
        frozenAfterIdle: { seconds: frozen.length, maxFramesInASecond: Math.max(0, ...frozen.map((l) => l.frames)), expectedFps: 0 },
        hiddenOrMinimized: { reports: hidden.length, maxFramesInASecond: Math.max(0, ...hidden.map((l) => l.frames)), tiers: [...new Set(hidden.map((l) => l.tier))], expectedFps: 0 },
        notVerifiedOnTheRealBinary: ['static tier (needs the OS reduced-motion setting; covered by the Playwright specs)'],
      };
    } finally {
      await app.kill();
    }
  } finally {
    await removeDirectory(dataDir).catch(() => undefined);
  }
}

/** Frame numbers per tier, from the reports of a stretch of the log. */
function byTier(lines) {
  const tiers = {};
  for (const line of lines) (tiers[line.tier] ??= []).push(line);
  return Object.fromEntries(Object.entries(tiers).map(([tier, list]) => [tier, {
    reports: list.length, framesMedian: pickMedian(list, 'frames'), framesMax: Math.max(...list.map((l) => l.frames)),
    frameP95Ms: pickMedian(list, 'frameP95Ms'), renderP95Ms: pickMedian(list, 'renderP95Ms'), stepMaxMs: Math.max(...list.map((l) => l.stepMaxMs)),
  }]));
}

/** The motion setting on "reduced" is what the OS setting maps to: the page then runs the static tier. */
async function staticMode(options, probe) {
  const dataDir = App.dataDirectory();
  try {
    await seed({ ...options, dock: 'on' }, dataDir);
    const { app, main } = await startMeasured(options, dataDir, probe);
    const spot = parkingSpot(screenGeometry(), (await probe.ask(`windows ${app.pid}`)).filter((w) => w.class === 'Tauri Window'));
    const a = { x: Math.round(main.x + main.width * 0.4), y: Math.round(main.y + main.height * 0.4) };
    const b = { x: Math.round(main.x + main.width * 0.6), y: Math.round(main.y + main.height * 0.6) };
    try {
      await withMainPage(app, (page) => invoke(page, 'settings_set', { change: { key: 'motion', value: 'reduced' } }));
      await sleep(3000);
      const start = diagLines(app.log()).length;
      await wiggle(probe, a, b, 6);
      const moving = diagLines(app.log()).slice(start);
      const afterMove = diagLines(app.log()).length;
      await probe.ask(`move ${spot.x} ${spot.y}`);
      await sleep(20_000);
      const resting = diagLines(app.log()).slice(afterMove);
      return { mode: 'static', whileTheMouseMoves: byTier(moving), atRest: byTier(resting), expected: 'tier Static; no frames at rest' };
    } finally {
      await app.kill();
    }
  } finally {
    await removeDirectory(dataDir).catch(() => undefined);
  }
}

async function main() {
  const options = parseArguments(process.argv.slice(2));
  if (runningCopies() !== 0) throw new Error('Orbit OS is running. Quit it first.');
  mkdirSync(options.out, { recursive: true });
  const probe = new Probe();
  try {
    const modes = { wake: wakeMode, gaps: gapsMode, cold: coldMode, tiers: tiersMode, static: staticMode };
    const run = modes[options.mode];
    if (run === undefined) throw new Error(`unknown mode ${options.mode}`);
    const result = await run(options, probe);
    writeFileSync(join(options.out, `${options.mode}.json`), JSON.stringify(result, null, 2));
    process.stdout.write(`RESULT ${JSON.stringify(result)}\n`);
  } finally {
    await probe.ask('other close').catch(() => undefined);
    probe.close();
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((error) => {
    process.stderr.write(`${error.stack ?? error}\n`);
    process.exitCode = 1;
  });
}
