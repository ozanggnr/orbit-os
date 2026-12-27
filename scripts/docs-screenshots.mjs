/* global window, document, Image -- only inside functions that run in the page */
// Generates the curated, fictional README screenshots into docs/screenshots/ (PUB-2).
// Runs headless Chromium against the production build (`dist/`) with deterministic mock IPC:
// fictional app names, original geometric icons + generated planets, fictional events/tasks/track/lyrics,
// zero personal paths, zero real brand logos, zero network access.
//
//   pnpm docs:screenshots
import { Buffer } from 'node:buffer';
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { get } from 'node:http';
import { dirname, join } from 'node:path';
import process from 'node:process';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { chromium } from '@playwright/test';
import { installMockBackend } from '../src/dev/mockBackend.ts';

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = join(HERE, '..');
const OUT = join(REPO, 'docs', 'screenshots');
const PORT = 4179;
const BASE_URL = `http://127.0.0.1:${PORT}`;
const WEBP_QUALITY = 0.92;

// Fixed deterministic local timestamp: Tuesday, 18 August 2026 at 10:20 (August 2026 is a 6-week month).
const FIXED_NOW_ISO = '2026-08-18T10:20:00';
const FIXED_NOW_MS = new Date(FIXED_NOW_ISO).getTime();

function localTime(dayOfMonth, hour, minute) {
  return new Date(2026, 7, dayOfMonth, hour, minute, 0, 0).getTime();
}

function buildFixtures() {
  const planets = [
    // Favorites (inner ring — mix of custom fictional icons and generated planets)
    { id: 'apps:kestrel', providerId: 'apps', orbit: 'favorites', title: 'Kestrel Code', subtitle: 'Code editor', weight: 0.95 },
    { id: 'apps:meridian', providerId: 'apps', orbit: 'favorites', title: 'Meridian', subtitle: 'Web browser', weight: 0.92 },
    { id: 'apps:vesper', providerId: 'apps', orbit: 'favorites', title: 'Vesper Term', subtitle: 'Terminal', weight: 0.88 },
    { id: 'apps:atlas', providerId: 'apps', orbit: 'favorites', title: 'Atlas Notes', subtitle: 'Notebook', weight: 0.82 },
    { id: 'apps:boreal', providerId: 'apps', orbit: 'favorites', title: 'Boreal Audio', subtitle: 'Music player', weight: 0.78 },
    { id: 'apps:lumen', providerId: 'apps', orbit: 'favorites', title: 'Lumen Draw', subtitle: 'Vector canvas', weight: 0.74 },
    // Frequent (outer ring)
    { id: 'apps:solstice', providerId: 'apps', orbit: 'frequent', title: 'Solstice Mail', subtitle: 'Mail client', weight: 0.65 },
    { id: 'apps:trellis', providerId: 'apps', orbit: 'frequent', title: 'Trellis Files', subtitle: 'File manager', weight: 0.61 },
    { id: 'apps:beacon', providerId: 'apps', orbit: 'frequent', title: 'Beacon Chat', subtitle: 'Team chat', weight: 0.56 },
    { id: 'apps:cinder', providerId: 'apps', orbit: 'frequent', title: 'Cinder Studio', subtitle: 'Audio mixer', weight: 0.52 },
    { id: 'apps:drift', providerId: 'apps', orbit: 'frequent', title: 'Drift Reader', subtitle: 'Feed reader', weight: 0.48 },
    { id: 'apps:quarry', providerId: 'apps', orbit: 'frequent', title: 'Quarry DB', subtitle: 'Query tool', weight: 0.44 },
    // Non-app planets for hub & Workbench tab
    { id: 'git:nova-engine', providerId: 'git', orbit: 'projects', title: 'nova-engine', subtitle: 'main · 3 modified', weight: 0.9, urgency: 'soon', badge: 'dirty' },
    { id: 'git:helios-ui', providerId: 'git', orbit: 'projects', title: 'helios-ui', subtitle: 'feat/month-grid · clean', weight: 0.75 },
    { id: 'git:drift-cli', providerId: 'git', orbit: 'projects', title: 'drift-cli', subtitle: 'release/0.4 · 1 ahead', weight: 0.6 },
    { id: 'sessions:s1', providerId: 'claude_sessions', orbit: 'now', title: 'nova-engine · scheduler-pass', subtitle: 'workspace/nova-engine', weight: 0.85, urgency: 'soon' },
    { id: 'sessions:s2', providerId: 'claude_sessions', orbit: 'now', title: 'helios-ui · token-audit', subtitle: 'workspace/helios-ui', weight: 0.7 },
    { id: 'folders:f1', providerId: 'folders', orbit: 'tools', title: 'Workspace', subtitle: 'projects', weight: 0.65 },
    { id: 'folders:f2', providerId: 'folders', orbit: 'tools', title: 'Design Specs', subtitle: 'docs', weight: 0.55 },
    // Timed calendar planets for the Day clock ring
    { id: 'calendar:ev1', providerId: 'calendar', orbit: 'day', title: 'Morning standup', subtitle: 'Team calendar', startsAt: localTime(18, 9, 0), endsAt: localTime(18, 9, 45) },
    { id: 'calendar:ev2', providerId: 'calendar', orbit: 'day', title: 'Design review', subtitle: 'Team calendar', urgency: 'soon', startsAt: localTime(18, 11, 0), endsAt: localTime(18, 11, 45) },
    { id: 'calendar:ev3', providerId: 'calendar', orbit: 'day', title: 'Architecture sync', subtitle: 'Team calendar', startsAt: localTime(18, 14, 0), endsAt: localTime(18, 15, 0) },
    { id: 'calendar:ev4', providerId: 'calendar', orbit: 'day', title: 'Demo walkthrough', subtitle: 'Team calendar', startsAt: localTime(18, 16, 30), endsAt: localTime(18, 17, 0) },
  ];

  const ev = (id, title, day, startH, startM, endH, endM, joinable = false) => ({
    id,
    planetId: `calendar:${id}`,
    calendarId: 'primary',
    calendarName: 'Team calendar',
    title,
    location: joinable ? 'Room North' : null,
    allDay: false,
    startDate: null,
    startsAt: localTime(day, startH, startM),
    endsAt: localTime(day, endH, endM),
    declined: false,
    joinable,
  });

  const googleData = {
    events: [
      ev('ev1', 'Morning standup', 18, 9, 0, 9, 45, true),
      ev('ev2', 'Design review', 18, 11, 0, 11, 45, true),
      ev('ev3', 'Architecture sync', 18, 14, 0, 15, 0, true),
      ev('ev4', 'Demo walkthrough', 18, 16, 30, 17, 0, false),
      ev('ev5', 'Sprint planning', 6, 10, 0, 11, 0),
      ev('ev6', 'Field study', 11, 13, 0, 14, 30),
      ev('ev7', 'Release rehearsal', 14, 15, 0, 16, 0),
      ev('ev8', 'Retrospective', 21, 14, 0, 15, 0),
      ev('ev9', 'Docs review', 25, 11, 0, 11, 45),
      ev('ev10', 'Monthly showcase', 28, 16, 0, 17, 0),
    ],
    tasks: [],
    lastUpdatedMs: FIXED_NOW_MS - 300_000,
    stale: false,
  };

  const todos = [
    { id: 'todo-1', text: 'Review release checklist', done: false, createdAt: FIXED_NOW_MS - 7_200_000, source: 'local', due: '2026-08-18', remindAt: localTime(18, 11, 30), notifiedAt: null },
    { id: 'todo-2', text: 'Draft changelog summary', done: false, createdAt: FIXED_NOW_MS - 5_400_000, source: 'local', due: '2026-08-20', remindAt: localTime(18, 16, 0), notifiedAt: null },
    { id: 'todo-3', text: 'Archive older mockups', done: false, createdAt: FIXED_NOW_MS - 3_600_000, source: 'local', due: '2026-08-24', remindAt: null, notifiedAt: null },
    { id: 'todo-4', text: 'Verify keyboard focus order', done: true, createdAt: FIXED_NOW_MS - 9_000_000, source: 'local', due: null, remindAt: null, notifiedAt: null },
  ];

  const media = {
    available: true,
    sessions: [
      {
        id: 'session-boreal',
        source: 'Boreal Audio',
        title: 'Northern Drift',
        artist: 'Kora Meridian',
        album: 'Quiet Telemetry',
        durationMs: 224_000,
        positionMs: 42_000,
        ratePermille: 1000,
        state: 'playing',
        canPlayPause: true,
        canNext: true,
        canPrevious: true,
        thumbnail: null,
      },
    ],
    current: 'session-boreal',
  };

  const lyrics = {
    kind: 'synced',
    lines: [
      { timeMs: 22_000, text: 'Lantern light along the ridge' },
      { timeMs: 39_000, text: 'Silver rings across the quiet glass' },
      { timeMs: 52_000, text: 'Every orbit keeps its steady pace' },
      { timeMs: 66_000, text: 'Far above the harbour glow' },
    ],
  };

  const dockSnapshot = {
    items: [
      { key: 'apps:kestrel', planetId: 'apps:kestrel', label: 'Kestrel Code', iconKey: 'apps:kestrel', pinned: true, running: true, active: true, windows: [{ id: 'w1', title: 'nova-engine — Kestrel Code', active: true, minimized: false }] },
      { key: 'apps:meridian', planetId: 'apps:meridian', label: 'Meridian', iconKey: 'apps:meridian', pinned: true, running: true, active: false, windows: [{ id: 'w2', title: 'Local docs — Meridian', active: false, minimized: false }] },
      { key: 'apps:vesper', planetId: 'apps:vesper', label: 'Vesper Term', iconKey: 'apps:vesper', pinned: true, running: true, active: false, windows: [{ id: 'w3', title: 'Vesper Term', active: false, minimized: false }] },
      { key: 'apps:atlas', planetId: 'apps:atlas', label: 'Atlas Notes', iconKey: 'apps:atlas', pinned: true, running: false, active: false, windows: [] },
      { key: 'apps:boreal', planetId: 'apps:boreal', label: 'Boreal Audio', iconKey: 'apps:boreal', pinned: true, running: false, active: false, windows: [] },
      { key: 'apps:lumen', planetId: 'apps:lumen', label: 'Lumen Draw', iconKey: 'apps:lumen', pinned: false, running: true, active: false, windows: [{ id: 'w4', title: 'Orbit grid — Lumen Draw', active: false, minimized: false }] },
    ],
    separatorIndex: 5,
    battery: { percent: 92, charging: false },
  };

  return {
    planets,
    orbitApps: {
      favorites: ['apps:kestrel', 'apps:meridian', 'apps:vesper', 'apps:atlas', 'apps:boreal', 'apps:lumen'],
      frequent: ['apps:solstice', 'apps:trellis', 'apps:beacon', 'apps:cinder', 'apps:drift', 'apps:quarry'],
    },
    googleData,
    todos,
    media,
    lyrics,
    lyricsEnabled: true,
    controls: { power: 'available', volume: { level: 64, muted: false }, launchers: true },
    dockEnabled: true,
    dockVisibility: 'always',
    dockSnapshot,
    islandEnabled: true,
    onboardingCompleted: true,
  };
}

/**
 * Installs procedural fictional 64x64 geometric icons for selected mock app IDs so screenshots show
 * a realistic mix of crisp icons and deterministic generated planets without any real brand logos.
 */
function installFictionalIcons() {
  const internals = window.__TAURI_INTERNALS__;
  if (!internals || typeof internals.invoke !== 'function') return;
  const origInvoke = internals.invoke.bind(internals);
  const cache = new Map();

  async function renderIcon(id) {
    const paint = {
      'apps:kestrel': (c) => {
        const g = c.createLinearGradient(8, 8, 56, 56);
        g.addColorStop(0, '#0ea5e9'); g.addColorStop(1, '#2563eb');
        c.fillStyle = g; c.beginPath(); c.roundRect(6, 6, 52, 52, 14); c.fill();
        c.strokeStyle = '#ffffff'; c.lineWidth = 4.5; c.lineCap = 'round'; c.lineJoin = 'round';
        c.beginPath(); c.moveTo(26, 22); c.lineTo(17, 32); c.lineTo(26, 42); c.stroke();
        c.beginPath(); c.moveTo(38, 22); c.lineTo(47, 32); c.lineTo(38, 42); c.stroke();
      },
      'apps:meridian': (c) => {
        const g = c.createLinearGradient(8, 8, 56, 56);
        g.addColorStop(0, '#6366f1'); g.addColorStop(1, '#14b8a6');
        c.fillStyle = g; c.beginPath(); c.arc(32, 32, 26, 0, Math.PI * 2); c.fill();
        c.fillStyle = '#ffffff';
        c.beginPath(); c.moveTo(32, 14); c.lineTo(39, 32); c.lineTo(32, 50); c.lineTo(25, 32); c.closePath(); c.fill();
        c.fillStyle = '#312e81'; c.beginPath(); c.arc(32, 32, 4, 0, Math.PI * 2); c.fill();
      },
      'apps:vesper': (c) => {
        c.fillStyle = '#1e293b'; c.beginPath(); c.roundRect(6, 6, 52, 52, 14); c.fill();
        c.strokeStyle = '#38bdf8'; c.lineWidth = 4.5; c.lineCap = 'round'; c.lineJoin = 'round';
        c.beginPath(); c.moveTo(18, 23); c.lineTo(28, 32); c.lineTo(18, 41); c.stroke();
        c.strokeStyle = '#e2e8f0';
        c.beginPath(); c.moveTo(33, 41); c.lineTo(46, 41); c.stroke();
      },
      'apps:atlas': (c) => {
        const g = c.createLinearGradient(8, 8, 56, 56);
        g.addColorStop(0, '#f59e0b'); g.addColorStop(1, '#ea580c');
        c.fillStyle = g; c.beginPath(); c.roundRect(8, 6, 48, 52, 11); c.fill();
        c.fillStyle = '#fffbeb';
        c.fillRect(19, 19, 26, 4); c.fillRect(19, 29, 22, 4); c.fillRect(19, 39, 17, 4);
      },
      'apps:solstice': (c) => {
        const g = c.createLinearGradient(8, 12, 56, 52);
        g.addColorStop(0, '#f43f5e'); g.addColorStop(1, '#fb923c');
        c.fillStyle = g; c.beginPath(); c.roundRect(6, 12, 52, 40, 10); c.fill();
        c.strokeStyle = '#ffffff'; c.lineWidth = 4; c.lineJoin = 'round';
        c.beginPath(); c.moveTo(12, 18); c.lineTo(32, 34); c.lineTo(52, 18); c.stroke();
      },
      'apps:trellis': (c) => {
        c.fillStyle = '#10b981'; c.beginPath(); c.roundRect(6, 16, 52, 38, 10); c.fill();
        c.fillStyle = '#059669'; c.beginPath(); c.roundRect(6, 11, 24, 14, 6); c.fill();
        c.fillStyle = '#d1fae5'; c.fillRect(16, 28, 32, 4); c.fillRect(16, 37, 22, 4);
      },
      'apps:drift': (c) => {
        const g = c.createLinearGradient(8, 8, 56, 56);
        g.addColorStop(0, '#8b5cf6'); g.addColorStop(1, '#ec4899');
        c.fillStyle = g; c.beginPath(); c.arc(32, 32, 26, 0, Math.PI * 2); c.fill();
        c.strokeStyle = '#ffffff'; c.lineWidth = 4; c.lineCap = 'round';
        c.beginPath(); c.arc(20, 44, 14, -Math.PI / 2, 0); c.stroke();
        c.beginPath(); c.arc(20, 44, 24, -Math.PI / 2, 0); c.stroke();
        c.fillStyle = '#ffffff'; c.beginPath(); c.arc(22, 42, 4, 0, Math.PI * 2); c.fill();
      },
    }[id];
    if (!paint) return [];
    const canvas = document.createElement('canvas');
    canvas.width = 64; canvas.height = 64;
    const ctx = canvas.getContext('2d');
    if (!ctx) return [];
    paint(ctx);
    const blob = await new Promise((resolve) => canvas.toBlob(resolve, 'image/png'));
    if (!blob) return [];
    return [...new Uint8Array(await blob.arrayBuffer())];
  }

  internals.invoke = async (cmd, args) => {
    if (cmd === 'icon_get') {
      const key = String(args?.planetId ?? args?.key ?? args?.id ?? '');
      if (!cache.has(key)) cache.set(key, await renderIcon(key));
      return cache.get(key);
    }
    const res = await origInvoke(cmd, args);
    if (cmd === 'planets_list' && res && Array.isArray(res.planets)) {
      return {
        ...res,
        planets: res.planets.map((p) => (p.providerId === 'apps' ? { ...p, icon: { kind: 'app', id: p.id } } : p)),
      };
    }
    return res;
  };
}

function listening() {
  return new Promise((resolve) => {
    const req = get({ host: '127.0.0.1', port: PORT, path: '/' }, (res) => {
      res.resume();
      resolve(true);
    });
    req.on('error', () => resolve(false));
  });
}

async function saveWebp(page, filePath, clip) {
  const png = await page.screenshot({ type: 'png', clip });
  const dataUrl = await page.evaluate(
    async ({ b64, quality }) => {
      const img = new Image();
      await new Promise((resolve, reject) => {
        img.onload = resolve;
        img.onerror = reject;
        img.src = `data:image/png;base64,${b64}`;
      });
      const canvas = document.createElement('canvas');
      canvas.width = img.naturalWidth;
      canvas.height = img.naturalHeight;
      const ctx = canvas.getContext('2d');
      ctx.drawImage(img, 0, 0);
      return canvas.toDataURL('image/webp', quality);
    },
    { b64: png.toString('base64'), quality: WEBP_QUALITY },
  );
  const raw = Buffer.from(dataUrl.split(',')[1], 'base64');
  writeFileSync(filePath, raw);
  return raw.length;
}

async function createPage(browser, options, viewport) {
  const context = await browser.newContext({ viewport, deviceScaleFactor: 2 });
  const page = await context.newPage();
  await page.clock.install({ time: new Date(FIXED_NOW_ISO) });
  await page.addInitScript(installMockBackend, options);
  await page.addInitScript(installFictionalIcons);
  return { context, page };
}

async function main() {
  if (!existsSync(join(REPO, 'dist', 'index.html'))) {
    throw new Error('dist/index.html is missing. Run `pnpm build` first.');
  }
  mkdirSync(OUT, { recursive: true });

  let server = null;
  if (!(await listening())) {
    const cmd = process.platform === 'win32' ? 'pnpm.cmd' : 'pnpm';
    server = spawn(cmd, ['exec', 'vite', 'preview', '--host', '127.0.0.1', '--port', String(PORT), '--strictPort'], {
      cwd: REPO,
      stdio: 'ignore',
      shell: process.platform === 'win32',
    });
    for (let i = 0; i < 60 && !(await listening()); i += 1) await sleep(200);
    if (!(await listening())) throw new Error(`vite preview did not start on port ${PORT}`);
  }

  const browser = await chromium.launch({ args: ['--use-gl=angle', '--enable-gpu-rasterization'] });
  const summary = [];

  try {
    const base = buildFixtures();

    // 1 & 2. Orbit dark and light (1440x900 @ 2x)
    for (const theme of ['dark', 'light']) {
      const { context, page } = await createPage(browser, { ...base, theme, motion: 'reduced' }, { width: 1440, height: 900 });
      try {
        await page.goto(`${BASE_URL}/`);
        await page.getByRole('option').first().waitFor({ state: 'visible', timeout: 15_000 });
        await page.waitForTimeout(2200);
        const name = `orbit-${theme}.webp`;
        const bytes = await saveWebp(page, join(OUT, name));
        summary.push({ name, bytes });
      } finally {
        await context.close();
      }
    }

    // 3. First-run consent Step 1 (1440x900 @ 2x, dark)
    {
      const { context, page } = await createPage(
        browser,
        { ...base, theme: 'dark', onboardingCompleted: false, shell: { autostart: 'off' } },
        { width: 1440, height: 900 },
      );
      try {
        await page.goto(`${BASE_URL}/`);
        await page.getByTestId('consent-actions').waitFor({ state: 'visible', timeout: 15_000 });
        await page.waitForTimeout(700);
        const bytes = await saveWebp(page, join(OUT, 'first-run.webp'));
        summary.push({ name: 'first-run.webp', bytes });
      } finally {
        await context.close();
      }
    }

    // 4. Settings > Appearance (1440x900 @ 2x, dark)
    {
      const { context, page } = await createPage(browser, { ...base, theme: 'dark', motion: 'reduced' }, { width: 1440, height: 900 });
      try {
        await page.goto(`${BASE_URL}/`);
        await page.getByRole('option').first().waitFor({ state: 'visible', timeout: 15_000 });
        await page.getByRole('button', { name: 'Settings' }).click();
        await page.getByRole('heading', { level: 1 }).waitFor({ state: 'visible', timeout: 10_000 });
        await page.waitForTimeout(700);
        const bytes = await saveWebp(page, join(OUT, 'settings-appearance.webp'));
        summary.push({ name: 'settings-appearance.webp', bytes });
      } finally {
        await context.close();
      }
    }

    // 5..9. Island tabs (584x280 @ 2x, dark): Calendar, Tasks, Music, Controls, Workbench
    const islandSpecs = [
      { tabId: 'agenda', name: 'island-calendar.webp' },
      { tabId: 'todo', name: 'island-tasks.webp' },
      { tabId: 'music', name: 'island-music.webp' },
      { tabId: 'controls', name: 'island-controls.webp' },
      { tabId: 'workbench', name: 'island-workbench.webp' },
    ];
    {
      const { context, page } = await createPage(browser, { ...base, theme: 'dark', motion: 'reduced' }, { width: 584, height: 280 });
      try {
        await page.goto(`${BASE_URL}/?surface=island`);
        await page.getByTestId('island-pill').click();
        await page.waitForTimeout(600);
        for (const spec of islandSpecs) {
          await page.locator(`#island-tab-${spec.tabId}`).click();
          await page.waitForTimeout(500);
          const bytes = await saveWebp(page, join(OUT, spec.name));
          summary.push({ name: spec.name, bytes });
        }
      } finally {
        await context.close();
      }
    }

    // 10. Dock (cropped tightly around the floating dock bar at 2x, dark)
    {
      const { context, page } = await createPage(browser, { ...base, theme: 'dark', motion: 'reduced' }, { width: 640, height: 140 });
      try {
        await page.goto(`${BASE_URL}/?surface=dock`);
        const bar = page.getByRole('toolbar');
        await bar.waitFor({ state: 'visible', timeout: 15_000 });
        await page.waitForTimeout(900);
        const box = await bar.boundingBox();
        const clip = box
          ? {
              x: Math.max(0, Math.floor(box.x - 24)),
              y: Math.max(0, Math.floor(box.y - 18)),
              width: Math.min(640, Math.ceil(box.width + 48)),
              height: Math.min(140, Math.ceil(box.height + 36)),
            }
          : undefined;
        const bytes = await saveWebp(page, join(OUT, 'dock.webp'), clip);
        summary.push({ name: 'dock.webp', bytes });
      } finally {
        await context.close();
      }
    }
  } finally {
    await browser.close();
    if (server !== null) server.kill();
  }

  let total = 0;
  for (const item of summary) {
    total += item.bytes;
    process.stdout.write(`  ${item.name.padEnd(28)} ${(item.bytes / 1024).toFixed(1).padStart(7)} KB\n`);
  }
  process.stdout.write(`TOTAL ${summary.length} screenshots: ${(total / 1024).toFixed(1)} KB (${(total / 1048576).toFixed(2)} MB)\n`);
}

main().catch((err) => {
  process.stderr.write(`${err.stack ?? err}\n`);
  process.exitCode = 1;
});
