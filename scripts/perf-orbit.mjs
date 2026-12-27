// pnpm perf:orbit — frame-time and CPU-cost benchmark of the orbit with 24 app planets and
// interactive galaxy background effects on vs off at 2560x1440 (ADR-0023).
// Runs headless Chromium against the dev server, so the numbers are a proxy for WebView2.
import { execFileSync, spawn } from 'node:child_process';
import { get } from 'node:http';
import process from 'node:process';
import { setTimeout as sleep } from 'node:timers/promises';
import { chromium } from '@playwright/test';

const PORT = 1420;
const FRAMES = 600;
const VIEWPORT = { width: 2560, height: 1440 };
const URL = `http://localhost:${PORT}/?demo=24#perf`;
const FRAME_BUDGET_MS = 18.33;
const ENGINE_BUDGET_MS = 1;
const RENDER_BUDGET_MS = 6;
const TEXTURE_BUDGET_MB = 24;

function listening() {
  return new Promise((resolve) => {
    const request = get({ host: 'localhost', port: PORT, path: '/' }, (response) => {
      response.resume();
      resolve(true);
    });
    request.on('error', () => resolve(false));
  });
}

function print(text) {
  process.stdout.write(`${text}\n`);
}

/** The process that listens on the dev-server port, found the way `netstat` shows it (Windows). */
function listenerPid() {
  try {
    const lines = execFileSync('netstat', ['-ano'], { encoding: 'utf8' }).split('\n');
    const line = lines.find((text) => text.includes(`:${PORT} `) && text.includes('LISTENING'));
    return line === undefined ? null : Number(line.trim().split(/\s+/).pop());
  } catch {
    return null;
  }
}

let server = null;
let startedServer = false;
if (!(await listening())) {
  server = spawn('pnpm', ['dev'], { shell: true, stdio: 'ignore' });
  startedServer = true;
  for (let i = 0; i < 100 && !(await listening()); i += 1) await sleep(300);
}

const browser = await chromium.launch({ args: ['--use-gl=angle', '--enable-gpu-rasterization'] });

/**
 * A cold dev server optimizes its dependencies on the first page load and then reloads that page, which destroys a
 * script that is already running in it. Load the page once and let that settle before the measured run.
 */
async function warmUp() {
  const page = await browser.newPage({ viewport: VIEWPORT });
  try {
    await page.goto(URL);
    await page.waitForLoadState('networkidle');
    await sleep(2000);
    await page.waitForFunction(() => globalThis.__orbitPerf?.ready === true, undefined, { timeout: 30_000 });
  } catch {
    // The reload may have replaced the page; the measured run below waits for readiness again.
  } finally {
    await page.close();
  }
}

let exitCode = 0;
try {
  await warmUp();
  const page = await browser.newPage({ viewport: VIEWPORT });
  await page.goto(URL);
  await page.waitForFunction(() => globalThis.__orbitPerf?.ready === true, undefined, { timeout: 30_000 });
  // Give requestIdleCallback a moment to finish generating procedural nebula textures before timing.
  await sleep(400);
  const effectsOn = await page.evaluate((frames) => globalThis.__orbitPerf.run(frames, { effects: true }), FRAMES);
  const effectsOff = await page.evaluate((frames) => globalThis.__orbitPerf.run(frames, { effects: false }), FRAMES);
  const fmt = (n) => n.toFixed(2);
  print(JSON.stringify({ effectsOn, effectsOff }, null, 2));
  const checks = [
    ['effectsOn: frame p95 <= 18.33ms', effectsOn.frameMs.p95 <= FRAME_BUDGET_MS],
    ['effectsOn: engine p95 < 1ms', effectsOn.engineMs.p95 < ENGINE_BUDGET_MS],
    ['effectsOn: render (CPU submit) p95 < 6ms', effectsOn.renderMs.p95 < RENDER_BUDGET_MS],
    ['background textures <= 24MB', effectsOn.backgroundTextureMB <= TEXTURE_BUDGET_MB],
  ];
  for (const [label, ok] of checks) print(`${ok ? 'PASS' : 'FAIL'}  ${label}`);
  print(
    `effectsOn:  frame p50 ${fmt(effectsOn.frameMs.p50)}ms  p95 ${fmt(effectsOn.frameMs.p95)}ms  render p95 ${fmt(effectsOn.renderMs.p95)}ms  drawn ${effectsOn.drawnPlanets}/${effectsOn.requestedPlanets}`,
  );
  print(
    `effectsOff: frame p50 ${fmt(effectsOff.frameMs.p50)}ms  p95 ${fmt(effectsOff.frameMs.p95)}ms  render p95 ${fmt(effectsOff.renderMs.p95)}ms  drawn ${effectsOff.drawnPlanets}/${effectsOff.requestedPlanets}`,
  );
  if (checks.some(([, ok]) => !ok)) exitCode = 1;
} finally {
  await browser.close();
  if (startedServer) {
    // Only a server this script started is stopped: the wrapper and whatever listens on the port.
    const listener = listenerPid();
    for (const pid of [server?.pid, listener]) {
      if (pid === undefined || pid === null || pid <= 0) continue;
      try {
        execFileSync('taskkill', ['/PID', String(pid), '/T', '/F'], { stdio: 'ignore' });
      } catch {
        // Already gone with its parent.
      }
    }
  }
}
process.exit(exitCode);
