// Starts the release exe against a temporary data directory and talks to it: through the DevTools port
// of its webview, through its log file, and through the desktop probe (scripts/desktop-probe.ps1).
/* global document, fetch, window -- `window` and `document` only inside functions that run in the page */
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import process from 'node:process';
import { createInterface } from 'node:readline';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath, URL } from 'node:url';
import { chromium } from '@playwright/test';

const SCRIPTS = join(dirname(fileURLToPath(import.meta.url)), '..');
export const EXE = join(SCRIPTS, '..', 'src-tauri', 'target', 'release', 'orbit-os.exe');
const RUN_KEY = String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`;
const WAIT_MS = 15_000;
const POLL_MS = 100;

/** Repeats `read` until `accept` likes the answer. Throws with the last answer after the time limit. */
export async function until(what, read, accept = Boolean, limitMs = WAIT_MS) {
  const end = Date.now() + limitMs;
  let last;
  do {
    last = await read();
    if (accept(last)) return last;
    await sleep(POLL_MS);
  } while (Date.now() < end);
  throw new Error(`timed out: ${what}; last: ${JSON.stringify(last)}`);
}

export function hasRunEntry() {
  return execFileSync('reg', ['query', RUN_KEY], { encoding: 'utf8' }).includes('Orbit OS');
}

export function runningCopies() {
  const list = execFileSync('tasklist', ['/FI', 'IMAGENAME eq orbit-os.exe', '/FO', 'CSV', '/NH'], { encoding: 'utf8' });
  return list.split('\n').filter((line) => line.includes('orbit-os.exe')).length;
}

async function freePort() {
  const server = createServer();
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const { port } = server.address();
  await new Promise((resolve) => server.close(resolve));
  return port;
}

export class Probe {
  #process = spawn('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(SCRIPTS, 'desktop-probe.ps1')], {
    stdio: ['pipe', 'pipe', 'inherit'],
  });
  #lines = createInterface({ input: this.#process.stdout })[Symbol.asyncIterator]();

  async ask(command) {
    this.#process.stdin.write(`${command}\n`);
    const { value, done } = await this.#lines.next();
    if (done) throw new Error('the desktop probe ended');
    const answer = JSON.parse(value);
    if (answer?.error) throw new Error(`${command}: ${answer.error}`);
    return answer;
  }

  close() {
    this.#process.stdin.end();
  }
}

const EX_TOPMOST = 0x8;

function isMainPageUrl(url) {
  if (!url || url === 'about:blank') return false;
  try {
    const parsed = new URL(url);
    return (parsed.protocol === 'http:' || parsed.protocol === 'https:') && !parsed.searchParams.has('surface');
  } catch {
    return false;
  }
}

export class App {
  #browser;

  static dataDirectory() {
    return mkdtempSync(join(tmpdir(), 'orbit-e2e-'));
  }

  /** `exe` lets the measurement scripts start another build than the one in src-tauri/target/release. */
  static async start(dataDir, args = [], exe = EXE) {
    const app = new App();
    app.dataDir = dataDir;
    app.port = await freePort();
    app.process = spawn(exe, ['--data-dir', dataDir, ...args], {
      stdio: 'ignore',
      env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${app.port}` },
    });
    app.pid = app.process.pid;
    app.exited = new Promise((resolve) => app.process.once('exit', resolve));
    return app;
  }

  /** A second copy with the same data directory. Resolves with its exit code. */
  async startSecond(args = []) {
    const second = spawn(EXE, ['--data-dir', this.dataDir, ...args], { stdio: 'ignore' });
    return new Promise((resolve) => second.once('exit', resolve));
  }

  /** Deterministically selects the main webview (never island or dock), throwing with seen URLs on timeout. */
  async page() {
    if (this.#browser === undefined) {
      const url = `http://127.0.0.1:${this.port}`;
      await until('the DevTools port', () => fetch(`${url}/json/version`).then((r) => r.ok, () => false));
      this.#browser = await chromium.connectOverCDP(url);
    }
    const end = Date.now() + WAIT_MS;
    let seen = [];
    while (Date.now() < end) {
      const pages = this.#browser.contexts().flatMap((ctx) => ctx.pages());
      seen = pages.map((p) => p.url());
      const main = pages.find((p) => isMainPageUrl(p.url()));
      if (main !== undefined) {
        const isAux = await main
          .evaluate(() => document.documentElement?.dataset?.surface !== undefined)
          .catch(() => false);
        if (!isAux) return main;
      }
      await sleep(POLL_MS);
    }
    throw new Error(`timed out: main webview page not found; seen URLs: ${JSON.stringify(seen)}`);
  }

  async invoke(command, args = {}) {
    const page = await this.page();
    await page.waitForFunction(() => window.__TAURI_INTERNALS__?.invoke !== undefined);
    return page.evaluate(([name, input]) => window.__TAURI_INTERNALS__.invoke(name, input), [command, args]);
  }

  status() {
    return this.invoke('shell_status');
  }

  waitForStatus(expected) {
    const matches = (status) => Object.entries(expected).every(([key, value]) => status[key] === value);
    return until(`status ${JSON.stringify(expected)}`, () => this.status(), matches);
  }

  log() {
    const directory = join(this.dataDir, 'logs');
    if (!existsSync(directory)) return '';
    return readdirSync(directory).map((name) => readFileSync(join(directory, name), 'utf8')).join('');
  }

  /** The main window (excluding always-on-top island/dock overlays), or null. Works without the webview. */
  async window(probe) {
    const windows = await probe.ask(`windows ${this.pid}`);
    return windows.find((window) => window.class === 'Tauri Window' && (window.exStyle & EX_TOPMOST) === 0) ?? null;
  }

  /** Process ids of the webview processes, the browser process first. */
  webviewPids() {
    const script = `Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Select-Object ProcessId,ParentProcessId | ConvertTo-Json -Compress`;
    const text = execFileSync('powershell.exe', ['-NoProfile', '-Command', script], { encoding: 'utf8' }).trim();
    const all = text === '' ? [] : [JSON.parse(text)].flat();
    const browser = all.filter((item) => item.ParentProcessId === this.pid).map((item) => item.ProcessId);
    return [...browser, ...all.filter((item) => browser.includes(item.ParentProcessId)).map((item) => item.ProcessId)];
  }

  async disconnect() {
    await this.#browser?.close().catch(() => undefined);
    this.#browser = undefined;
  }

  /** Finds any live `orbit-os.exe` processes started with this `dataDir` (e.g. after M10c watchdog restart). */
  livePidsForDataDir() {
    const escaped = this.dataDir.replaceAll("'", "''");
    const script = `Get-CimInstance Win32_Process -Filter "Name='orbit-os.exe'" | Where-Object { $_.CommandLine -and $_.CommandLine.Contains('${escaped}') } | Select-Object -ExpandProperty ProcessId`;
    const text = execFileSync('powershell.exe', ['-NoProfile', '-Command', script], { encoding: 'utf8' }).trim();
    return text === '' ? [] : text.split(/\r?\n/).map((line) => Number(line.trim())).filter(Number.isFinite);
  }

  /** After a watchdog `handle.restart()`, tracks the live replacement PID so window/tray/kill act on it. */
  async reattachAfterRestart(limitMs = WAIT_MS) {
    const pid = await until(
      'the live orbit-os pid',
      () => {
        const live = this.livePidsForDataDir();
        return live.find((id) => id !== this.pid) ?? live[0] ?? null;
      },
      Boolean,
      limitMs,
    );
    this.pid = pid;
    return pid;
  }

  waitForExit(limitMs = WAIT_MS) {
    return until(
      'the app ended',
      () => this.livePidsForDataDir().length === 0 && (this.process.exitCode !== null || this.pid !== this.process.pid),
      Boolean,
      limitMs,
    );
  }

  /** Ends only the process tree(s) that `start` (or a watchdog restart for the same `dataDir`) created. */
  async kill() {
    await this.disconnect();
    // Kill the primary PID immediately (no PowerShell startup latency, so crashLoop kills before `ready`).
    if (this.process.exitCode === null) {
      try {
        execFileSync('taskkill', ['/PID', String(this.pid), '/T', '/F'], { stdio: 'ignore' });
      } catch {
        // it ended by itself in the meantime
      }
      await this.exited;
    }
    for (const pid of this.livePidsForDataDir()) {
      try {
        execFileSync('taskkill', ['/PID', String(pid), '/T', '/F'], { stdio: 'ignore' });
      } catch {
        // already ended
      }
    }
  }
}

/** A covered window draws nothing, so its numbers would look too good. */
export async function assertUncovered(probe, window) {
  const right = window.x + window.width - 100;
  const bottom = window.y + window.height - 100;
  const under = await probe.ask(`at ${right} ${bottom}`);
  if (under.hwnd !== window.hwnd) throw new Error(`the window is covered by ${under.class}`);
}

export async function removeDirectory(directory) {
  await sleep(500); // the webview processes close their files shortly after the app
  rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
}
