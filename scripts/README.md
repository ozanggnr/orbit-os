# Scripts

Everything here runs from the repository root. Windows is the main target; the measurement scripts are Windows only.

| Script | What it does |
|---|---|
| `check-prereqs.mjs` | Fails fast when rustc, cargo, node, pnpm, MSVC or WebView2 is missing. |
| `check-tokens.mjs` | Rejects raw hex colors and off-grid pixel values in CSS Modules (part of `pnpm lint`). |
| `check-codemap.mjs` | Fails when a path named in `docs/CODEMAP.md` does not exist, or the map grows past 150 lines (part of `pnpm lint`). |
| `check-rust-tests.mjs` | `pnpm test:rust`: runs `cargo test` and fails when a test binary ran zero tests (cargo itself exits 0 for an empty test file). CI uses it instead of plain `cargo test`. |
| `generate-ipc.mjs` | Regenerates `src/ipc/generated.ts` and the wire fixture from Rust (`pnpm generate:ipc`, `pnpm check:ipc`). |
| `perf-orbit.mjs` | Frame, render, engine and texture budgets in a browser (`pnpm perf:orbit`). |
| `e2e-shell.mjs` | Real release exe on the real desktop: window modes and the safe-mode gate. |
| `measure-idle.mjs`, `measure-idle.ps1` | CPU and memory per frame-rate tier (one total per state). |
| `measure-release.ps1`, `measure-release.mjs` | The memory and CPU gate (ADR-0030). See below. |
| `test-rust-release.mjs` | `pnpm test:rust:release`: Rust tests in release mode in a separate target directory. |
| `desktop-probe.ps1` | Looks at and acts on the real desktop for the scripts above. |
| `linux-x11-env.sh` | Linux only. Runs one command on a private X server (Xvfb) with a real window manager (openbox), then stops both. See the next section. |
| `linux-x11-suite.sh` | Linux only. `pnpm test:linux-x11`: the release app on that X server, checked through the probe. |

## Linux: a real window manager without a desktop (M12a-2)

`linux-x11-env.sh [--size WxH] [--no-wm] -- <command...>` starts Xvfb on the first free display number from 90 up (the
server's own `-displayfd` fails where `/tmp/.X11-unix` is read-only, as under WSLg), starts openbox on it, exports
`DISPLAY`, runs the command and stops exactly those two processes on the way out, also on Ctrl+C or an error. `HOME`,
the config folder and the runtime folder are temporary; `X11_ENV_REAL_HOME` keeps the real home for scripts that need a
binary from it. It needs `Xvfb`, `xdpyinfo` and `openbox`; the suite also needs `xdotool`, `wmctrl`, `xterm`,
`xrandr` and `xprop` (Ubuntu: `sudo apt install -y openbox xdotool wmctrl xterm x11-apps`).

| Command | What it runs |
|---|---|
| `pnpm test:linux-x11:unit` | The `#[ignore]` Rust tests that need a display with a window manager: overlay hints, focus, input shape, strut and maximize, RandR change, window list and stale or recycled ids. |
| `pnpm test:linux-x11` | The release app: window type, flags, place, input shape against the pointer, strut per dock mode, a maximized window, forwarded `--toggle-*` commands, a screen size change, safe mode. Build first with `pnpm tauri build --no-bundle` and `cargo build --release --example x11_probe`. |

`src-tauri/examples/x11_probe.rs` prints what the server says about a window (`describe <title>`, `wait <title> <seconds>`,
`workarea`). Neither script reads the real settings of the machine: the app gets `--data-dir` pointing at a temporary
folder, and update checks are off.

## Robustness tests

`pnpm test:rust` runs `cargo test` and fails on a test binary with zero tests. The database, watchdog, session and log policies are plain Rust unit tests; none needs a display.

## CI time budget

Keep the whole CI run (both jobs, from a warm cache) under 5 minutes. New coverage goes into fast unit tests: Vitest files, Rust `#[test]` functions over pure logic with an injected clock, and the capability and guard tests. Do not add a heavy job (a second Playwright run, a release build, a real-desktop test) to CI. Playwright, the release-mode tests and the measurement scripts are run by hand before a milestone closes and the result goes into the maintainers' handoff notes.

## measure-release (the memory and CPU gate)

```powershell
pnpm tauri build --no-bundle          # always build right before measuring
pnpm measure:release -- -Favorites 12 -Dock on -Runs 5 -Label ui6b
powershell -File scripts\measure-release.ps1 -Exe C:\path\to\orbit-os.exe -Favorites 0 -Dock off
```

Parameters: `-Exe` (default the release exe in `src-tauri\target\release`), `-Favorites` (default 12), `-Dock on|off`,
`-WindowSize 1200x285` (default: keep the window as it is), `-Runs`, `-SettleSeconds` (default 60), `-Samples` (default
36) and `-Label`. Results go to `test-results\measure-release\<time>\` (ignored by git): one CSV per run with one row per
sample, one JSON per run, and one summary per label.

What one run does:

1. A fresh `--data-dir`. A first launch finishes onboarding, sets the motion, enables the island and (with `-Dock on`)
   the autohide dock, and marks the favorites (`orbit_set_favorites`). It also stops with an error when the exe is a
   dev-flagged build (the webview loads `localhost:1420` instead of the embedded files).
2. A second launch with `--window-mode floating` is the one that is measured. The largest window is pinned on top, all five
   island tabs are opened once, the pointer is parked on a desktop spot that is outside every app window and outside the
   island and dock approach bands, and the program waits for the settle time.
3. Every 5 seconds for 3 minutes the sampler records the private working set and CPU per process type (`gpu`, each
   `renderer`, `browser`, `app` (Rust), `utility`, `crashpad`) and the total. Each row also records whether a window of the
   app is covered by another program, whether the pointer moved, and the island, dock and main-webview state and memory
   level from the app log (only enumerations and booleans are logged, never titles or content).
4. The summary has the median, minimum and maximum over the last 90 seconds, the median CPU, and the worst 30-second CPU
   window.

Discard rules: a run in which the pointer moved, a window was covered, or the exe was a dev build is thrown away and run
again (up to four attempts). Do not touch the mouse or keyboard while it runs. The scripts end only the processes that they
started and check at the end that no `orbit-os.exe` and no Run-key entry is left.

The memory gate compares the median of the run medians with 234.6 MB, and requires every sample under 250 MB.

## Rust tests and the release exe

`cargo test --release` rebuilds `src-tauri\target\release\orbit-os.exe` as a test binary without the embedded web files.
Use `pnpm test:rust:release` (it sets another `CARGO_TARGET_DIR`, `src-tauri\target\test-release`) so that the release exe stays a
true release build. The measurement scripts refuse a dev-flagged exe either way.

The ignored Windows desktop tests need a release build too. Run them in the same separate target directory: `CARGO_TARGET_DIR=src-tauri\target\test-release cargo test --release --manifest-path src-tauri/Cargo.toml --test windows_desktop -- --ignored --test-threads=1`.

## M10b notes

- `--park x,y` (`-Park` in the .ps1) chooses the pointer spot. A spot over the main window is an interacting run, not a resting one: the pointer over the orbit is interaction by design.
- Samples above 3% CPU are listed in the summary as `spikes` (seconds into sampling, total CPU, the process group that caused it). The harness settles for 60 s before sampling, so sampling time zero is already a minute after launch; the spikes seen so far are not startup cost. Their cause is open (ADR-0030).
- Each run starts by moving the pointer to 5,5, so that a pointer left on the island or dock by the previous run cannot open the new app expanded.
- Security tooling (developer tools, not project dependencies): `cargo install --locked cargo-audit cargo-deny`, then `cargo audit` and `cargo deny check` in `src-tauri` (policy in `deny.toml`).

## M10b-2: wake, tiers and cold start (`scripts/measure-wake.mjs`, `pnpm measure:wake`)

Needs the release exe. Do not touch the mouse while it runs. It starts its own app with a temporary data directory, ends only that process, and refuses a dev-flagged exe.

- `--mode wake --count 10`: screenshots the main window trimmed, moves the pointer in, and compares the first non-blank frame with the trimmed one (limit 1% of pixels). It cannot measure latency; CDP screenshots cost 300 ms or more.
- `--mode gaps --count 10`: the same wakes with no capture, reading frames and the longest frame gap per second from the diagnostic log lines.
- `--mode tiers`: fps, frame p95, render p95 and engine step per frame tier.
- `--mode cold --count 10`: process start to main window visible, with an existing and a fresh data directory.

`ORBIT_DIAG=1` makes the page report one line per second (tier, frames, frame p95 and max, render p95, engine step max) through the `diag_report` command; the numbers go to the normal log and nothing else is logged. `scripts/lib/png.mjs` is a small PNG reader and pixel comparison. Playwright runs with 2 workers (`playwright.config.ts`): more workers caused random 30 s timeouts on canvas screenshots.

## M10c-1b: watchdog check, CPU sampling and new measure-wake modes

All three need the release exe (`pnpm tauri build --no-bundle`), start their own app with a temporary data directory, end only that app, and must run on an idle machine without the mouse being touched.

- `node scripts/check-watchdog.mjs`: ends the island's renderer process three times inside a minute and checks that the island comes back after the first two, is off after the third with one notice in the main window, that safe mode stays off and that no island page exists afterwards. Prints `"pass":true`. Which renderer is the island's is found from the log (it names the failed window, nothing else). It ends only children of the app it started.
- `node scripts/sample-cpu.mjs [--seconds 600] [--spike 8]`: one resting run, CPU of every process of the app once a second (`sample-cpu.ps1` keeps one PowerShell open and reports only process id, kind and CPU time). It lists the seconds above the threshold and says whether any fell between 115 and 200 s.
- `node scripts/measure-wake.mjs --mode static`: the same tier numbers with the motion setting on "reduced".
- `--mode gaps` now also reports `wakeMs`, the page's own mark from the first pointer move after a rest to the end of the next drawn frame. `--mode cold` now reports `firstFrameMs`, process start to the first orbit frame (existing data directory only; a fresh one shows the first-run screen).
- Both marks are sent only when `ORBIT_DIAG=1` and are numbers only.
