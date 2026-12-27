// M1 prerequisites check. Fails fast with install steps when a toolchain piece is missing.
// Run: node scripts/check-prereqs.mjs
import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import process from 'node:process';

const MIN_NODE_MAJOR = 22;
const MIN_RUST = [1, 95, 0];
const WEBVIEW2_CLIENT_KEY =
  'HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
const VSWHERE = join(
  process.env['ProgramFiles(x86)'] ?? 'C:\\Program Files (x86)',
  'Microsoft Visual Studio',
  'Installer',
  'vswhere.exe',
);

const INSTALL_HINTS = {
  rust: 'Install Rust: https://rustup.rs (run rustup-init.exe, then open a new terminal).',
  msvc:
    'Add the C++ workload: open "Visual Studio Installer", click Modify on Visual Studio (2026 Community or Build Tools), tick "Desktop development with C++", then Install. Or install Build Tools: https://visualstudio.microsoft.com/visual-cpp-build-tools/',
  node: `Install Node.js ${MIN_NODE_MAJOR} LTS: https://nodejs.org`,
  pnpm: 'Install pnpm: corepack enable && corepack prepare pnpm@latest --activate (or: npm i -g pnpm).',
  webview2:
    'Install the Microsoft Edge WebView2 Runtime (Evergreen): https://developer.microsoft.com/microsoft-edge/webview2/',
};

/** Runs a command and returns trimmed stdout, or null when it is missing or fails. */
function tryRun(file, args, { useShell = false } = {}) {
  try {
    return execFileSync(file, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], shell: useShell }).trim();
  } catch {
    return null;
  }
}

function parseVersion(text) {
  const match = /(\d+)\.(\d+)\.(\d+)/.exec(text ?? '');
  return match ? [Number(match[1]), Number(match[2]), Number(match[3])] : null;
}

function isAtLeast(version, minimum) {
  for (let index = 0; index < minimum.length; index += 1) {
    if (version[index] !== minimum[index]) return version[index] > minimum[index];
  }
  return true;
}

function checkNode() {
  const raw = process.version;
  const version = parseVersion(raw);
  if (!version || version[0] < MIN_NODE_MAJOR) {
    return { ok: false, detail: `found ${raw}, need >= ${MIN_NODE_MAJOR}`, hint: INSTALL_HINTS.node };
  }
  return { ok: true, detail: raw };
}

function checkTool(name, args, minimum, hint) {
  const output = tryRun(name, args);
  if (output === null) return { ok: false, detail: 'not found on PATH', hint };
  const version = parseVersion(output);
  if (minimum && (!version || !isAtLeast(version, minimum))) {
    return { ok: false, detail: `found ${output}, need >= ${minimum.join('.')}`, hint };
  }
  return { ok: true, detail: output };
}

function checkPnpm() {
  // On Windows the pnpm shim is pnpm.CMD, which Node only runs through a shell.
  const output = process.platform === 'win32'
    ? tryRun('pnpm --version', [], { useShell: true })
    : tryRun('pnpm', ['--version']);
  if (output === null) return { ok: false, detail: 'not found on PATH', hint: INSTALL_HINTS.pnpm };
  return { ok: true, detail: `pnpm ${output}` };
}

function checkMsvc() {
  if (!existsSync(VSWHERE)) {
    return { ok: false, detail: 'vswhere.exe not found (Visual Studio installer missing)', hint: INSTALL_HINTS.msvc };
  }
  const installPath = tryRun(VSWHERE, [
    '-latest',
    '-products', '*',
    '-requires', 'Microsoft.VisualStudio.Component.VC.Tools.x86.x64',
    '-property', 'installationPath',
  ]);
  if (!installPath) {
    return { ok: false, detail: 'C++ build tools component not found', hint: INSTALL_HINTS.msvc };
  }
  return { ok: true, detail: installPath };
}

function checkWebView2() {
  const output = tryRun('reg', ['query', WEBVIEW2_CLIENT_KEY, '/v', 'pv']);
  const version = parseVersion(output);
  if (!version) return { ok: false, detail: 'WebView2 Runtime not registered', hint: INSTALL_HINTS.webview2 };
  return { ok: true, detail: `WebView2 ${version.join('.')}` };
}

function runChecks() {
  return [
    ['node', checkNode()],
    ['pnpm', checkPnpm()],
    ['rustc', checkTool('rustc', ['--version'], MIN_RUST, INSTALL_HINTS.rust)],
    ['cargo', checkTool('cargo', ['--version'], MIN_RUST, INSTALL_HINTS.rust)],
    ['msvc', checkMsvc()],
    ['webview2', checkWebView2()],
  ];
}

function report(results) {
  const failures = results.filter(([, result]) => !result.ok);
  for (const [name, result] of results) {
    const mark = result.ok ? 'OK  ' : 'FAIL';
    process.stdout.write(`${mark} ${name.padEnd(9)} ${result.detail}\n`);
  }
  if (failures.length === 0) {
    process.stdout.write('\nAll prerequisites found.\n');
    return 0;
  }
  process.stdout.write('\nMissing prerequisites. Install, then re-run: node scripts/check-prereqs.mjs\n');
  for (const [name, result] of failures) {
    process.stdout.write(`- ${name}: ${result.hint}\n`);
  }
  return 1;
}

process.exitCode = report(runChecks());
