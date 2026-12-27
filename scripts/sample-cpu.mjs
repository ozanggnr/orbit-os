// One long resting run with the CPU of every process of the app sampled once a second (M10c-1b, step 4f).
// It answers one question: does a CPU spike show up between 115 and 200 s of rest, and in which process?
// It reports only a process kind ("app", "renderer", "gpu-process", ...), a second and a percentage.
//
//   node scripts/sample-cpu.mjs [--seconds 600] [--spike 8] [--exe path] [--out dir]
//
// Needs a release exe from `pnpm tauri build --no-bundle`. Do not touch the mouse while it runs. It ends only the
// processes that it started. Results go to test-results/sample-cpu/<time>/cpu.json.
import { spawn } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import process from 'node:process';
import { createInterface } from 'node:readline';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { App, Probe, removeDirectory, runningCopies, until } from './lib/desktop-app.mjs';
import { parkingSpot, screenGeometry, seed } from './measure-release.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = join(HERE, '..');
const TREE_EVERY_S = 5;

function parseArguments(argv) {
  const options = { seconds: 600, spike: 8, exe: join(REPO, 'src-tauri', 'target', 'release', 'orbit-os.exe'), out: '' };
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i]?.replace(/^--/, '');
    const value = argv[i + 1];
    if (key === undefined || value === undefined) throw new Error(`missing value for ${argv[i]}`);
    if (key === 'seconds' || key === 'spike') options[key] = Number(value);
    else if (key === 'exe') options.exe = resolve(value);
    else if (key === 'out') options.out = value;
    else throw new Error(`unknown option ${argv[i]}`);
  }
  if (options.out === '') options.out = join(REPO, 'test-results', 'sample-cpu', new Date().toISOString().replaceAll(/[:.]/g, '-'));
  return options;
}

/** The helper script, spoken to line by line. */
export class Sampler {
  #process = spawn('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(HERE, 'sample-cpu.ps1')], { stdio: ['pipe', 'pipe', 'inherit'] });
  #lines = createInterface({ input: this.#process.stdout })[Symbol.asyncIterator]();

  async ask(command) {
    this.#process.stdin.write(`${command}\n`);
    const { value, done } = await this.#lines.next();
    if (done) throw new Error('the sampler ended');
    return [JSON.parse(value)].flat();
  }

  close() {
    this.#process.stdin.end();
  }
}

const round = (value) => Math.round(value * 10) / 10;

/** Per second and per process: the share of one core, from the difference of the CPU time. */
export function spikesOf(series, thresholdPercent) {
  return series.filter((entry) => entry.percent >= thresholdPercent).sort((a, b) => a.second - b.second);
}

async function run(options, probe) {
  const dataDir = App.dataDirectory();
  const sampler = new Sampler();
  try {
    await seed({ exe: options.exe, favorites: 12, dock: 'on' }, dataDir);
    process.env.ORBIT_DIAG = '0';
    const app = await App.start(dataDir, ['--window-mode', 'floating'], options.exe);
    delete process.env.ORBIT_DIAG;
    try {
      await until('the ready marker', () => app.log().includes('ready'), Boolean, 60_000);
      const main = await until('the window', () => app.window(probe), (found) => found?.visible);
      await probe.ask(`top ${main.hwnd}`);
      await probe.ask('other normal'); // a focused window does not rest
      const spot = parkingSpot(screenGeometry(), (await probe.ask(`windows ${app.pid}`)).filter((w) => w.class === 'Tauri Window'));
      await probe.ask(`move ${spot.x} ${spot.y}`);

      let kinds = new Map();
      let previous = new Map();
      const series = [];
      const startedAt = Date.now();
      for (let second = 0; second <= options.seconds; second += 1) {
        const due = startedAt + second * 1000;
        await sleep(Math.max(0, due - Date.now()));
        if (second % TREE_EVERY_S === 0) kinds = new Map((await sampler.ask(`tree ${app.pid}`)).map((item) => [item.id, item.kind]));
        const now = Date.now();
        const samples = await sampler.ask(`cpu ${[...kinds.keys()].join(',')}`);
        const current = new Map(samples.map((item) => [item.id, { ms: item.ms, at: now }]));
        for (const [id, sample] of current) {
          const before = previous.get(id);
          if (before === undefined || sample.at <= before.at) continue;
          series.push({ second, id, kind: kinds.get(id) ?? 'unknown', percent: round(((sample.ms - before.ms) / (sample.at - before.at)) * 100) });
        }
        previous = current;
      }
      const byKind = {};
      for (const entry of series) {
        const item = (byKind[entry.kind] ??= { samples: 0, sum: 0, max: 0, maxAtSecond: 0 });
        item.samples += 1;
        item.sum += entry.percent;
        if (entry.percent > item.max) Object.assign(item, { max: entry.percent, maxAtSecond: entry.second });
      }
      const summary = Object.fromEntries(Object.entries(byKind).map(([kind, item]) => [kind, { meanPercent: round(item.sum / item.samples), maxPercent: item.max, maxAtSecond: item.maxAtSecond }]));
      const spikes = spikesOf(series, options.spike);
      const windowSpikes = spikes.filter((entry) => entry.second >= 115 && entry.second <= 200);
      await probe.ask(`move ${spot.x} ${spot.y}`);
      return {
        mode: 'sample-cpu', seconds: options.seconds, spikeThresholdPercentOfOneCore: options.spike,
        summaryByKind: summary, spikes, spikesBetween115And200s: windowSpikes,
        reproduced: windowSpikes.length > 0,
      };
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
  const probe = new Probe();
  try {
    const result = await run(options, probe);
    writeFileSync(join(options.out, 'cpu.json'), JSON.stringify(result, null, 2));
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
