// Generates the IPC bindings and the wire fixture from Rust.
// `pnpm generate:ipc` writes them. `pnpm check:ipc` writes nothing and fails if a committed file differs.
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative } from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const TARGETS = [
  { file: 'generated.ts', committed: join(ROOT, 'src', 'ipc', 'generated.ts') },
  { file: 'planets-snapshot.json', committed: join(ROOT, 'tests', 'fixtures', 'ipc', 'planets-snapshot.json') },
];

/** Git may check files out with CRLF, so line endings do not count as a difference. */
function readNormalized(path) {
  return existsSync(path) ? readFileSync(path, 'utf8').replaceAll('\r\n', '\n') : null;
}

function exportTo(directory) {
  // tauri::generate_context!() reads dist/ at compile time.
  if (!existsSync(join(ROOT, 'dist'))) {
    throw new Error('dist/ is missing. Run `pnpm build` first.');
  }
  const manifest = join(ROOT, 'src-tauri', 'Cargo.toml');
  const args = ['run', '--quiet', '--locked', '--manifest-path', manifest, '--example', 'export_ipc', '--', directory];
  execFileSync('cargo', args, { stdio: 'inherit' });
}

function check(directory) {
  const stale = TARGETS.filter(
    ({ file, committed }) => readNormalized(join(directory, file)) !== readNormalized(committed),
  );
  for (const { committed } of stale) {
    process.stderr.write(`Out of date: ${relative(ROOT, committed)}\n`);
  }
  if (stale.length > 0) {
    process.stderr.write('Run `pnpm generate:ipc` and commit the result.\n');
    return 1;
  }
  process.stdout.write('IPC bindings are up to date.\n');
  return 0;
}

function write(directory) {
  for (const { file, committed } of TARGETS) {
    mkdirSync(dirname(committed), { recursive: true });
    copyFileSync(join(directory, file), committed);
    process.stdout.write(`Wrote ${relative(ROOT, committed)}\n`);
  }
  return 0;
}

const directory = mkdtempSync(join(tmpdir(), 'orbit-ipc-'));
try {
  exportTo(directory);
  process.exitCode = process.argv.includes('--check') ? check(directory) : write(directory);
} catch (error) {
  process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
  process.exitCode = 1;
} finally {
  rmSync(directory, { recursive: true, force: true, maxRetries: 3 });
}
