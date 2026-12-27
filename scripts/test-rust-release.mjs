// Runs the Rust tests in release mode without touching the release exe. A plain `cargo test --release` rebuilds
// src-tauri/target/release/orbit-os.exe as a test binary that is flagged as a dev build, which would then be measured
// by mistake. This puts the test build in its own target directory (inside the ignored src-tauri/target).
import { spawnSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const result = spawnSync('cargo', ['test', '--release', '--manifest-path', join(root, 'src-tauri', 'Cargo.toml'), ...process.argv.slice(2)], {
  stdio: 'inherit',
  env: { ...process.env, CARGO_TARGET_DIR: join(root, 'src-tauri', 'target', 'test-release') },
});
process.exitCode = result.status ?? 1;
