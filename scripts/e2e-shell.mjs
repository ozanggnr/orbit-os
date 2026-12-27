// End-to-end run of the release exe on the real desktop: window modes (spike of docs/adr/0001) and the
// safe-mode gate of milestone M6.
//
//   pnpm tauri build --no-bundle
//   node scripts/e2e-shell.mjs [bottom] [workerw] [floating] [gate]      (default: all)
//
// It presses keys, opens its own test window and shows the desktop (Win+D) and back. Do not use the
// computer while it runs. It uses temporary data directories, never registers autostart, and ends only
// the processes that it started.
/* global window -- only inside functions that run in the page */
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import process from 'node:process';
import { setTimeout as sleep } from 'node:timers/promises';
import { App, EXE, Probe, hasRunEntry, removeDirectory, runningCopies, until } from './lib/desktop-app.mjs';

const KEY = { enter: 13, shift: 16, ctrl: 17, alt: 18, esc: 27, up: 38, tab: 9, d: 68, win: 91, f11: 122 };
/** The default may belong to another program on this machine, which would then get the key press. */
const TEST_HOTKEY = 'Ctrl+Alt+Shift+F11';
const TEST_HOTKEY_PRESS = `keys ${KEY.ctrl},${KEY.alt},${KEY.shift},${KEY.f11}`;
const SAFE_HOTKEY_PRESS = `keys ${KEY.ctrl},${KEY.alt},${KEY.shift},${KEY.esc}`;
const SETTLE_MS = 1200;
const EX_TOOLWINDOW = 0x80;
const EX_NOACTIVATE = 0x08000000;

const results = [];

function assert(condition, message, detail) {
  if (!condition) throw new Error(detail === undefined ? message : `${message}: ${JSON.stringify(detail)}`);
}

async function check(section, name, run) {
  let result;
  try {
    const note = await run();
    result = { section, name, ok: true, note: note === undefined ? '' : JSON.stringify(note) };
  } catch (error) {
    result = { section, name, ok: false, note: error.message.slice(0, 400) };
  }
  results.push(result);
  process.stdout.write(`${result.ok ? 'PASS' : 'FAIL'}  [${section}] ${name}${result.note ? `  ${result.note}` : ''}\n`);
}

/** Starts the app past the first-run screen, with the test hotkey. */
async function startReady(args) {
  const app = await App.start(App.dataDirectory(), args);
  await until('the ready marker', () => app.log().includes('ready'));
  await app.invoke('settings_set', { change: { key: 'hotkey', value: TEST_HOTKEY } });
  await app.invoke('settings_set', { change: { key: 'onboardingCompleted', value: true } });
  await (await app.page()).reload();
  await (await app.page()).locator('[data-orbit-host]').waitFor();
  return app;
}

async function withApp(section, start, run) {
  let app;
  try {
    app = await start();
    await run(app);
  } catch (error) {
    await check(section, 'setup', () => Promise.reject(error));
  } finally {
    if (app !== undefined) {
      await app.kill();
      await removeDirectory(app.dataDir).catch(() => undefined);
    }
  }
}

async function toggleAndBack(probe, app, closedState) {
  await probe.ask('other normal');
  await app.waitForStatus({ state: closedState });
  // Synthetic SendInput from desktop-probe does not carry OS foreground-grant unless allowed explicitly.
  await probe.ask(`allow ${app.pid}`);
  await probe.ask(TEST_HOTKEY_PRESS);
  await app.waitForStatus({ state: 'overlay' });
  const front = await probe.ask('front');
  assert(front.pid === app.pid, 'the overlay has no focus', front);
  await sleep(SETTLE_MS);
  await probe.ask(TEST_HOTKEY_PRESS);
  await app.waitForStatus({ state: closedState });
  const after = await until('the focus went back', () => probe.ask('front'), (window) => window?.isOther);
  await sleep(SETTLE_MS);
  return { focusBackTo: after.class };
}

/** Win+D, then `run`, then Win+D again, so that the windows of the owner always come back. */
async function onShownDesktop(probe, run) {
  await probe.ask(`keys ${KEY.win},${KEY.d}`);
  try {
    await sleep(SETTLE_MS * 2);
    return await run();
  } finally {
    await probe.ask(`keys ${KEY.win},${KEY.d}`);
    await sleep(SETTLE_MS);
  }
}

async function desktopMode(probe, mode) {
  const isEmbedded = mode === 'desktop-workerw';
  await withApp(mode, () => startReady(['--window-mode', mode]), async (app) => {
    const first = await app.window(probe);
    await check(mode, 'covers the primary monitor, no taskbar button, not activatable', async () => {
      const status = await app.waitForStatus({ windowMode: mode, state: 'resting', safeMode: null });
      if (isEmbedded) {
        assert(first === null, 'the window is still a top-level window', first);
        return { visibility: status.visibility };
      }
      assert(first.visible && first.x === 0 && first.y === 0, 'wrong place', first);
      assert((first.exStyle & EX_TOOLWINDOW) !== 0 && (first.exStyle & EX_NOACTIVATE) !== 0, 'wrong style', first);
      return { width: first.width, height: first.height };
    });
    if (!isEmbedded) {
      await check(mode, 'is below every other window and not in front', async () => {
        await probe.ask('other normal');
        const order = await probe.ask(`above ${first.hwnd}`);
        assert(order.below === 0 && order.above > 0, 'not at the bottom', order);
        assert((await probe.ask('front')).pid !== app.pid, 'has the focus');
        return order;
      });
    }
    await check(mode, 'hotkey opens the overlay, and closing it gives the focus back', () =>
      toggleAndBack(probe, app, 'resting'));
    await check(mode, 'Esc closes the overlay', async () => {
      await probe.ask(TEST_HOTKEY_PRESS);
      await app.waitForStatus({ state: 'overlay' });
      await sleep(SETTLE_MS);
      await probe.ask(`keys ${KEY.esc} ${app.pid}`);
      await app.waitForStatus({ state: 'resting' });
    });
    await check(mode, 'activating another window closes the overlay', async () => {
      await probe.ask(TEST_HOTKEY_PRESS);
      await app.waitForStatus({ state: 'overlay' });
      await sleep(SETTLE_MS);
      await probe.ask('other normal');
      await app.waitForStatus({ state: 'resting' });
    });
    await check(mode, 'Alt+Tab does not reach the resting window', async () => {
      for (let press = 0; press < 2; press += 1) {
        await probe.ask(`keys ${KEY.alt},${KEY.tab}`);
        await sleep(SETTLE_MS);
        const front = await probe.ask('front');
        assert(front?.pid !== app.pid, 'Alt+Tab activated it', front);
      }
    });
    await check(mode, 'a fullscreen app puts it into the Hidden tier, and back', async () => {
      await probe.ask('other full');
      const notification = await until('QUNS', () => probe.ask('notification'), (state) => [2, 3, 4].includes(state));
      await app.waitForStatus({ visibility: 'fullscreenApp' });
      await probe.ask('other close');
      await until('not fullscreen', () => app.status(), (status) => status.visibility !== 'fullscreenApp');
      return { notification };
    });
    await check(mode, 'Win+D leaves it visible on the desktop, and it gets the mouse', () =>
      onShownDesktop(probe, async () => {
        await app.waitForStatus({ state: 'resting', visibility: 'visible' });
        const page = await app.page();
        await page.evaluate(() => {
          window.__moves = 0;
          window.addEventListener('pointermove', () => (window.__moves += 1));
        });
        for (let x = 900; x < 1000; x += 10) await probe.ask(`move ${x} 300`);
        const under = await probe.ask('at 950 300');
        const moves = await until('a mouse move in the page', () => page.evaluate(() => window.__moves), Boolean, 3000);
        await probe.ask('click 950 300');
        await app.waitForStatus({ state: 'overlay' });
        await sleep(SETTLE_MS);
        await probe.ask(`keys ${KEY.esc} ${app.pid}`);
        await app.waitForStatus({ state: 'resting' });
        return { moves, under: under.class, isOrbit: under.pid === app.pid };
      }));
    await check(mode, 'is at the bottom again after Win+D', async () => {
      await probe.ask('other normal');
      await sleep(SETTLE_MS * 2);
      const window = await app.window(probe);
      if (isEmbedded) return;
      const order = await probe.ask(`above ${window.hwnd}`);
      assert(order.below === 0 && order.above > 0, 'not at the bottom', order);
      return order;
    });
    await probe.ask('other close');
  });
}

async function floatingMode(probe) {
  const mode = 'floating';
  await withApp(mode, () => startReady(['--window-mode', mode]), async (app) => {
    await check(mode, 'is a normal window with a taskbar button', async () => {
      const window = await app.window(probe);
      assert(window.visible && (window.exStyle & (EX_TOOLWINDOW | EX_NOACTIVATE)) === 0, 'wrong style', window);
      return { width: window.width, height: window.height };
    });
    await check(mode, 'hotkey activates it and gives the focus back', () => toggleAndBack(probe, app, 'resting'));
    await check(mode, 'minimizing it is the Hidden tier', async () => {
      await probe.ask(`minimize ${(await app.window(probe)).hwnd}`);
      await app.waitForStatus({ visibility: 'minimized' });
    });
    await probe.ask('other close');
  });
}

/** Right click on the tray icon, then the last entry: Quit. */
async function quitFromTray(probe, app) {
  await probe.ask('other normal');
  await probe.ask(`allow ${app.pid}`);
  assert(await probe.ask(`tray ${app.pid}`), 'no tray icon window');
  await until('the tray menu', () => probe.ask(`windows ${app.pid}`), (all) => all.some((w) => w.class === '#32768'));
  await probe.ask(`keys ${KEY.up} ${app.pid}`);
  await sleep(200);
  await probe.ask(`keys ${KEY.enter} ${app.pid}`);
  await app.waitForExit();
  await probe.ask('other close');
  return { exitCode: app.process.exitCode };
}

async function assertSafe(probe, app, reason) {
  const status = await app.waitForStatus({ windowMode: 'floating', visibility: 'visible', safeMode: reason });
  await (await app.page()).getByRole('region', { name: 'Safe mode' }).waitFor();
  const window = await app.window(probe);
  assert(window.visible && (window.exStyle & EX_TOOLWINDOW) === 0, 'not a normal window', window);
  assert(app.log().includes('safe mode on'), 'not in the log');
  return status;
}

async function gate(probe) {
  const section = 'gate';
  const start = (args) => () => App.start(App.dataDirectory(), args);
  await withApp(section, start(['--safe', '--window-mode', 'desktop-bottom']), async (app) => {
    await check(section, '--safe: floating window, banner, log; it wins over --window-mode', () => assertSafe(probe, app, 'flag'));
    await check(section, 'safe mode: both banner actions work', async () => {
      await app.invoke('settings_set', { change: { key: 'windowMode', value: 'desktop-workerw' } });
      const page = await app.page();
      await page.getByRole('button', { name: 'Reset layout' }).click();
      await page.getByText('The layout was reset').waitFor();
      await page.getByRole('button', { name: 'Disable autostart' }).click();
      await page.getByText('Autostart is off').waitFor();
      const { values } = await app.invoke('settings_get');
      assert(values.windowMode === 'auto' && values.autostart === false, 'not stored', values);
    });
    await check(section, 'Quit in the tray menu ends the app', () => quitFromTray(probe, app));
  });

  const shiftStart = async () => {
    const held = probe.ask(`hold ${KEY.shift} 1500`);
    const app = await App.start(App.dataDirectory());
    await held;
    return app;
  };
  await withApp(section, shiftStart, (app) =>
    check(section, 'Shift held at launch: safe mode', () => assertSafe(probe, app, 'shiftKey')));

  await withApp(section, start([]), async (app) => {
    await check(section, 'the ready marker clears the crash counter', async () => {
      await until('the ready marker', () => app.log().includes('ready'));
      const boot = JSON.parse(readFileSync(join(app.dataDir, 'boot.json'), 'utf8'));
      assert(boot.starts.length === 0, 'starts are left', boot);
      return boot;
    });
    await check(section, 'a second launch raises the running copy', async () => {
      await probe.ask('other normal');
      await probe.ask(`allow ${app.pid}`);
      const exitCode = await app.startSecond();
      await app.waitForStatus({ state: 'overlay' });
      const front = await probe.ask('front');
      assert(front.pid === app.pid, 'not in front', front);
      return { exitCode };
    });
    await check(section, 'a second launch with --safe switches the running copy to safe mode', async () => {
      await app.startSecond(['--safe']);
      await assertSafe(probe, app, 'flag');
      assert(runningCopies() === 1, 'more than one copy runs');
    });
    await probe.ask('other close');
  });

  await withApp(section, start([]), async (app) => {
    await until('the ready marker', () => app.log().includes('ready'));
    await app.disconnect();
    await check(section, 'webview killed: the safe-mode hotkey still works', async () => {
      const [browser] = app.webviewPids();
      process.kill(browser);
      await sleep(SETTLE_MS);
      // M10c watchdog restarts the main process on WebView2 browser exit; track the live PID.
      await app.reattachAfterRestart();
      await probe.ask(`allow ${app.pid}`);
      await probe.ask(SAFE_HOTKEY_PRESS);
      await until('safe mode in the log', () => app.log().includes('safe mode on reason=Hotkey'));
      const window = await until('a floating window', () => app.window(probe), (w) => w?.visible && (w.exStyle & EX_TOOLWINDOW) === 0 && w.width < 1920);
      return { width: window.width, pid: app.pid };
    });
    await check(section, 'webview killed: Quit in the tray menu ends the app', () => quitFromTray(probe, app));
  });
  await crashLoop(probe, section);
}

/** Two starts that die before the first frame, then a third one. All in one data directory. */
async function crashLoop(probe, section) {
  const dataDir = App.dataDirectory();
  const bootFile = join(dataDir, 'boot.json');
  for (let start = 1; start <= 2; start += 1) {
    const app = await App.start(dataDir);
    const deadline = Date.now() + 15_000;
    let counted = false;
    while (Date.now() < deadline) {
      if (existsSync(bootFile)) {
        try {
          if (JSON.parse(readFileSync(bootFile, 'utf8')).starts.length === start) {
            counted = true;
            break;
          }
        } catch {
          // mid-write; retry next tick
        }
      }
      await sleep(20);
    }
    assert(counted, 'the start was counted', { start, exists: existsSync(bootFile) });
    await app.kill();
    await sleep(SETTLE_MS);
  }
  await withApp(section, () => App.start(dataDir), async (app) => {
    await check(section, 'third start without a ready marker: safe mode', async () => {
      const status = await assertSafe(probe, app, 'crashLoop');
      const starts = app.log().split('\n').filter((line) => line.includes('startup: start ')).length;
      assert(starts === 3, 'the log does not show three starts', starts);
      return status;
    });
  });
  const corrupt = App.dataDirectory();
  writeFileSync(join(corrupt, 'boot.json'), '{ broken');
  writeFileSync(join(corrupt, 'orbit.db'), 'this is not a database');
  await withApp(section, () => App.start(corrupt), async (app) => {
    await check(section, 'corrupt boot file is reset; broken database: recovered with backup', async () => {
      const status = await app.waitForStatus({
        windowMode: 'floating',
        visibility: 'visible',
        safeMode: null,
        startupNotice: 'databaseRecovered',
      });
      assert(app.log().includes('the boot file was not readable and was reset'), 'the reset is not in the log');
      const backup = readdirSync(corrupt).find((name) => name.startsWith('orbit.db.corrupt-'));
      assert(backup !== undefined, 'corrupt database backup missing');
      assert(readFileSync(join(corrupt, backup), 'utf8') === 'this is not a database', 'backup content mismatch');
      return status;
    });
  });
}

async function main() {
  if (!existsSync(EXE)) throw new Error('No release exe. Run `pnpm tauri build --no-bundle` first.');
  if (runningCopies() !== 0) throw new Error('Orbit OS is running. Quit it first; this script stops only its own processes.');
  const hadRunEntry = hasRunEntry();
  const wanted = process.argv.slice(2);
  const isWanted = (name) => wanted.length === 0 || wanted.includes(name);
  const probe = new Probe();
  try {
    // Move pointer away from the top island pill / dock bands so an idle cursor cannot expand overlays during shell checks.
    await probe.ask('move 50 50');
    if (isWanted('bottom')) await desktopMode(probe, 'desktop-bottom');
    if (isWanted('workerw')) await desktopMode(probe, 'desktop-workerw');
    if (isWanted('floating')) await floatingMode(probe);
    if (isWanted('gate')) await gate(probe);
  } finally {
    probe.close();
  }
  await check('end', 'no Run entry was written, and no copy is left', () => {
    assert(hasRunEntry() === hadRunEntry, 'the Run key changed');
    assert(runningCopies() === 0, 'a copy is still running');
    return Promise.resolve({ runEntry: hadRunEntry });
  });
  const failed = results.filter((result) => !result.ok).length;
  process.stdout.write(`\n${results.length - failed} passed, ${failed} failed\n`);
  process.exitCode = failed === 0 ? 0 : 1;
}

await main();
