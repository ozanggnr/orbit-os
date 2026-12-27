// CPU and memory of the release exe in each state (the project plan §1.7). Prints Markdown tables.
//
//   VITE_ORBIT_DEMO=200 pnpm tauri build --no-bundle     (there are no providers until M7)
//   node scripts/measure-idle.mjs [seconds per state, default 60]
//
// Do not use the computer while it runs. It uses a temporary data directory and ends only the processes
// that it started. The sampling itself is in scripts/measure-idle.ps1.
import { execFileSync } from 'node:child_process';
import process from 'node:process';
import { setTimeout as sleep } from 'node:timers/promises';
import { URL, fileURLToPath } from 'node:url';
import { App, Probe, assertUncovered, removeDirectory, runningCopies, until } from './lib/desktop-app.mjs';

const SAMPLER = fileURLToPath(new URL('measure-idle.ps1', import.meta.url));
const SECONDS = Number(process.argv[2] ?? 60);
const DOWN_KEY = 40;
const ENTER_KEY = 13;
const SETTLE_MS = 2000;

function sample(pid, { x, y, width, height }, extra = []) {
  const place = ['-Left', x, '-Top', y, '-Width', width, '-Height', height];
  const args = ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', SAMPLER, '-ProcessId', pid, '-Seconds', SECONDS, ...place, ...extra];
  return JSON.parse(execFileSync('powershell.exe', args.map(String), { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }));
}

/** Somebody may use the mouse in the meantime. Such a sample is thrown away and repeated. */
async function sampleUndisturbed(probe, app, window) {
  for (let attempt = 1; ; attempt += 1) {
    await probe.ask('move 5 5');
    await probe.ask('other normal'); // takes the focus; without it the floating window rests
    try {
      const result = sample(app.pid, window);
      if (window.visible) await assertUncovered(probe, window);
      return result;
    } catch (error) {
      if (attempt === 10) throw error;
      process.stderr.write('disturbed, again\n');
    }
  }
}

/** A run before the measured one: finish onboarding and set the motion. No DevTools connection later. */
async function prepare(dataDir, motion) {
  const app = await App.start(dataDir, ['--window-mode', 'floating']);
  try {
    await until('the ready marker', () => app.log().includes('ready'));
    await app.invoke('settings_set', { change: { key: 'onboardingCompleted', value: true } });
    await app.invoke('settings_set', { change: { key: 'motion', value: motion } });
  } finally {
    await app.kill();
  }
  await sleep(SETTLE_MS);
}

/** The first entry of the tray menu: Hide. */
async function hideFromTray(probe, app) {
  await probe.ask(`allow ${app.pid}`);
  await probe.ask(`tray ${app.pid}`);
  await until('the tray menu', () => probe.ask(`windows ${app.pid}`), (all) => all.some((window) => window.class === '#32768'));
  await probe.ask(`keys ${DOWN_KEY} ${app.pid}`);
  await sleep(200);
  await probe.ask(`keys ${ENTER_KEY} ${app.pid}`);
  await until('hidden', () => app.window(probe), (window) => window?.visible === false, SETTLE_MS);
}

/** The menu closes when another program takes the focus, so this tries a few times. */
async function hide(probe, app) {
  for (let attempt = 1; ; attempt += 1) {
    try {
      await probe.ask('other normal'); // the probe must be in front to pass the focus on
      return await hideFromTray(probe, app);
    } catch (error) {
      if (attempt === 5) throw error;
    }
  }
}

/** Starts the app and pins its window on top: covered windows draw nothing. Runs `work`, ends the app. */
async function withPinnedApp(probe, motion, work) {
  const dataDir = App.dataDirectory();
  let app;
  try {
    await prepare(dataDir, motion);
    app = await App.start(dataDir, ['--window-mode', 'floating']);
    const window = await until('the window', () => app.window(probe), (found) => found?.visible);
    await probe.ask(`top ${window.hwnd}`);
    await work(app, window);
    if (!app.log().includes('is_suspended=true') && motion === 'full') throw new Error('the webview was not suspended');
  } finally {
    await probe.ask('other close');
    await app?.kill();
    await removeDirectory(dataDir).catch(() => undefined);
  }
}

async function measure(probe) {
  const results = {};
  let size;
  await withPinnedApp(probe, 'reduced', async (app, window) => {
    results['Static (reduced motion)'] = await sampleUndisturbed(probe, app, window);
  });
  await withPinnedApp(probe, 'full', async (app, window) => {
    size = window;
    results['Resting drift'] = await sampleUndisturbed(probe, app, window);
    results['Interacting (pointer circling)'] = sample(app.pid, window, ['-Circle']);
    await hide(probe, app);
    results['Hidden (webview suspended)'] = await sampleUndisturbed(probe, app, { ...window, visible: false });
  });
  return { results, window: size };
}

function print({ results, window }) {
  const lines = [`Window ${window.width}x${window.height}, ${SECONDS}s per state, one run.`, ''];
  lines.push('| State | CPU % of one core | CPU % of machine | Working set, summed MB | Private working set, summed MB |', '|---|---|---|---|---|');
  for (const [state, r] of Object.entries(results)) {
    lines.push(`| ${state} | ${r.cpuPercentOfOneCore} | ${r.cpuPercentOfMachine} | ${r.workingSetMB} | ${r.privateMB} |`);
  }
  for (const [state, r] of Object.entries(results)) {
    lines.push('', `${state}:`, '', '| Process | Working set MB | Private MB |', '|---|---|---|');
    for (const item of r.processes) lines.push(`| ${item.type} | ${item.workingSetMB} | ${item.privateMB} |`);
  }
  process.stdout.write(`${lines.join('\n')}\n`);
}

if (runningCopies() !== 0) throw new Error('Orbit OS is running. Quit it first.');
const probe = new Probe();
try {
  print(await measure(probe));
} finally {
  probe.close();
}
