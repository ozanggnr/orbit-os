// The real check of the window watchdog (M10c-1b, ADR-0031): ends only the renderer process of the island, in a
// release exe that this script started, and watches what the app does. Three times inside a minute the island must
// be turned off for the session, with one notice in the main window and without safe mode.
//
//   node scripts/check-watchdog.mjs [--exe path] [--out dir]
//
// Needs `pnpm tauri build --no-bundle`. Which renderer belongs to the island is found by asking: a renderer is ended
// and the log says which window failed ("island" or "main"). A renderer of the main window that was ended on the way
// is reloaded by the app and counts once toward its crash loop. Nothing here reads a title or a name, and only
// process ids that are children of the app that this script started are ended. Do not touch the mouse.
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
/* global fetch, document -- fetch is Node's own; `document` only inside the function that runs in the page */
import process from 'node:process';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { App, removeDirectory, runningCopies, until } from './lib/desktop-app.mjs';
import { invoke, seed, surfacePage, withMainPage } from './measure-release.mjs';
import { Sampler } from './sample-cpu.mjs';

const REPO = join(dirname(fileURLToPath(import.meta.url)), '..');
const FAILURE_LINE = /webview process failed[^\n]*/g;
const OFF_LINE = /off for the rest of the session/g;

function parseArguments(argv) {
  const options = { exe: join(REPO, 'src-tauri', 'target', 'release', 'orbit-os.exe'), out: '' };
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i]?.replace(/^--/, '');
    const value = argv[i + 1];
    if (key === undefined || value === undefined) throw new Error(`missing value for ${argv[i]}`);
    if (key === 'exe') options.exe = resolve(value);
    else if (key === 'out') options.out = value;
    else throw new Error(`unknown option ${argv[i]}`);
  }
  if (options.out === '') options.out = join(REPO, 'test-results', 'check-watchdog', new Date().toISOString().replaceAll(/[:.]/g, '-'));
  return options;
}

const failures = (app) => [...app.log().matchAll(FAILURE_LINE)].map((m) => m[0]);
const windowOf = (line) => (line.includes('island') ? 'island' : line.includes('dock') ? 'dock' : 'main');

async function renderers(sampler, app) {
  return (await sampler.ask(`tree ${app.pid}`)).filter((item) => item.kind === 'renderer').map((item) => item.id);
}

/** False if the process was gone already (the app may have replaced it between the list and the kill). */
function endProcess(id) {
  try {
    execFileSync('taskkill', ['/PID', String(id), '/F'], { stdio: 'ignore' });
    return true;
  } catch {
    return false;
  }
}

/** Ends `id` and waits for the app to log the failure. Returns the window that failed, or null if none did. */
async function endAndWatch(app, id) {
  const before = failures(app).length;
  if (!endProcess(id)) return null;
  try {
    const lines = await until('a logged failure', () => failures(app), (list) => list.length > before, 6000);
    return windowOf(lines[before] ?? '');
  } catch {
    return null;
  }
}

async function run(options, result) {
  const dataDir = App.dataDirectory();
  const sampler = new Sampler();
  try {
    await seed({ exe: options.exe, favorites: 0, dock: 'off' }, dataDir);
    const app = await App.start(dataDir, ['--window-mode', 'floating'], options.exe);
    try {
      await until('the ready marker', () => app.log().includes('ready'), Boolean, 60_000);
      await app.page(); // waits for the DevTools port
      await app.disconnect();
      const island = await surfacePage(app, 'island');
      await island.browser.close().catch(() => undefined);
      await sleep(2000);

      // Find the island renderer by ending the renderers one at a time.
      const seen = new Set();
      let islandFailures = 0;
      let mainFailures = 0;
      let windowFound = false;
      const initial = await renderers(sampler, app);
      for (const id of initial) seen.add(id); // every renderer of the start: only new ones are the island's new one
      for (const id of initial) {
        const which = await endAndWatch(app, id);
        result.steps.push({ ended: 'renderer', failedWindow: which });
        if (which === 'island') {
          islandFailures += 1;
          windowFound = true;
          break;
        }
        if (which === 'main') mainFailures += 1;
        await sleep(1500);
      }
      result.checks.islandRendererFound = windowFound;
      const firstFailureAt = Date.now();

      // The island must come back: a new renderer appears and its page can be reached again.
      try {
        await until('the island again', async () => {
          const page = await surfacePage(app, 'island').catch(() => null);
          if (page === null) return false;
          await page.browser.close().catch(() => undefined);
          return true;
        }, Boolean, 20_000);
        result.checks.islandCameBack = true;
      } catch {
        result.checks.islandCameBack = false;
        result.logAfterFailure = app.log().split('\n').filter((line) => /island|watchdog|webview|window/i.test(line)).slice(-12).map((line) => line.replace(/^\S+\s+/, ''));
        result.pass = false;
        return result;
      }

      // Two more failures of the island, quickly.
      while (islandFailures < 3 && Date.now() - firstFailureAt < 55_000) {
        const fresh = (await renderers(sampler, app)).filter((id) => !seen.has(id));
        let ended = false;
        for (const id of fresh) {
          seen.add(id);
          const which = await endAndWatch(app, id);
          result.steps.push({ ended: 'renderer', failedWindow: which, secondsSinceFirst: Math.round((Date.now() - firstFailureAt) / 100) / 10 });
          if (which === 'island') {
            islandFailures += 1;
            ended = true;
            break;
          }
          if (which === 'main') mainFailures += 1;
        }
        if (!ended) await sleep(500);
        if (islandFailures < 3) await sleep(700);
      }
      result.islandFailures = islandFailures;
      result.mainFailuresOnTheWay = mainFailures;
      result.secondsForThreeFailures = Math.round((Date.now() - firstFailureAt) / 100) / 10;
      await sleep(3000);

      const text = app.log();
      result.checks.islandOffForTheSession = [...text.matchAll(OFF_LINE)].length === 1;
      result.decisions = app.log().split('\n').filter((line) => /watchdog_runtime|startup|safe|quit|restart/i.test(line)).map((line) => line.replace(/^\S+\s+/, '').slice(0, 160));
      const main = await withMainPage(app, async (page) => ({
        status: await invoke(page, 'shell_status', undefined),
        toasts: await page.evaluate(() => document.body.innerText.split('The island is off for now').length - 1),
      }));
      result.checks.oneNoticeInTheMainWindow = main.toasts === 1;
      result.checks.noSafeMode = main.status.safeMode === null;
      result.checks.mainWindowStillAnswers = true;
      result.checks.threeIslandFailures = islandFailures === 3;
      // The island stays off: no new island renderer appears after the third failure.
      await sleep(3000);
      const afterwards = failures(app).filter((line) => windowOf(line) === 'island').length;
      const targets = await fetch(`http://127.0.0.1:${app.port}/json/list`).then((r) => r.json(), () => []);
      result.checks.islandStaysOff = afterwards === 3 && !targets.some((target) => String(target.url).includes('surface=island'));
      result.pass = Object.values(result.checks).every(Boolean);
      return result;
    } finally {
      await app.kill();
    }
  } finally {
    sampler.close();
    await removeDirectory(dataDir).catch(() => undefined);
  }
}

async function main() {
  const options = parseArguments(process.argv.slice(2));
  if (runningCopies() !== 0) throw new Error('Orbit OS is running. Quit it first.');
  mkdirSync(options.out, { recursive: true });
  const result = { checks: {}, steps: [] };
  await run(options, result).catch((error) => Object.assign(result, { pass: false, error: String(error.message).slice(0, 300) }));
  writeFileSync(join(options.out, 'watchdog.json'), JSON.stringify(result, null, 2));
  process.stdout.write(`RESULT ${JSON.stringify(result)}\n`);
  if (!result.pass) process.exitCode = 1;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((error) => {
    process.stderr.write(`${error.stack ?? error}\n`);
    process.exitCode = 1;
  });
}
