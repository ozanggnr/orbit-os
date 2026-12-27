// Runs `cargo test` and fails when a test binary ran zero tests.
// cargo reports "running 0 tests" and exits 0 for an empty test file, so a deleted or
// mistyped #[test] would pass silently. The main binary has no tests by design.
import process from 'node:process';
import { spawnSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const MAY_BE_EMPTY = [/src[\\/]main\.rs$/];

/**
 * cargo prints the "Running <binary>" headers on stderr and the "running N tests" lines on
 * stdout, so the two lists are matched by position.
 * @param {string} stdout
 * @param {string} stderr
 * @returns {string[]} the binaries that ran no test
 */
export function emptyBinaries(stdout, stderr) {
  const headers = [];
  for (const line of stderr.split(/\r?\n/)) {
    const running = /^\s*Running (.+?)(?: \(.*\))?$/.exec(line);
    if (running) headers.push(running[1] ?? '');
    else if (/^\s*Doc-tests /.test(line)) headers.push('Doc-tests');
  }
  const counts = [];
  for (const line of stdout.split(/\r?\n/)) {
    const count = /^running (\d+) tests?$/.exec(line.trim());
    if (count) counts.push(Number(count[1]));
  }
  const empty = [];
  headers.forEach((header, index) => {
    const isDocTests = header === 'Doc-tests';
    const allowed = isDocTests || MAY_BE_EMPTY.some((pattern) => pattern.test(header));
    if (counts[index] === 0 && !allowed) empty.push(header);
  });
  return empty;
}

function main() {
  const result = spawnSync(
    'cargo',
    ['test', '--manifest-path', 'src-tauri/Cargo.toml', '--locked', ...process.argv.slice(2)],
    { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 },
  );
  process.stdout.write(result.stdout ?? '');
  process.stderr.write(result.stderr ?? '');
  if (result.status !== 0) {
    process.exit(result.status ?? 1);
  }
  const empty = emptyBinaries(result.stdout ?? '', result.stderr ?? '');
  if (empty.length > 0) {
    process.stderr.write(`check-rust-tests: these test binaries ran zero tests:\n${empty.map((b) => `  ${b}`).join('\n')}\n`);
    process.exit(1);
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main();
}
