# ADR-0030: Memory and Resting CPU Regression (M10a)

- **Status:** accepted (proposed by the M10a session; the owner has not yet ratified the gate wording in "Gate semantics")
- **Date:** 2026-12-22
- **Milestone:** M10a
- **Related:** ADR-0020 (250 MB working memory budget, not edited), ADR-0024 (island), ADR-0026 (dock), ADR-0029 (UI-6)

## Context

After UI-6b the release tree measured 251 to 260 MB private working set with 12 favorites (budget 250 MB, M9 was 229.6 MB), and two of five resting samples showed 30 to 50% of one core. The driver that produced those numbers was a scratch script outside the repository.

## Findings

### The CPU regression is a measurement artifact

With the pointer parked outside the island and dock approach bands, every build from M9 to UI-6b rests at a median of 0.62% of one core, and the worst 30 second window is 4.3% or less. The old driver parked the pointer at 5,5, which lies inside the island approach band. A pointer in a band means "approaching": the island and dock poll at 20 Hz and their memory trim is switched off. Re-running UI-6b with the pointer parked at 6,5 reproduces the owner's memory (259.5 MB median) while CPU stays at 0.64%. The 30 to 50% CPU samples did not reproduce in any bisect, attribution or final run.

### Memory: one real step plus a missing trim

Bisect (3 interleaved rounds, 12 favorites, tabs opened, dock on, pointer parked outside the bands, median of run medians): M9 233.0 MB, UI-5 229.0 MB, UI-6 243.2 MB, UI-6b 243.4 MB. So there is a real step of about 10 to 14 MB at UI-6 (GPU +5 to +7, renderer +4 to +5, Rust process +5), and UI-6b adds nothing. The 12 favorites cost about 24 MB (222.4 MB with none and no dock, 246.8 MB with 12 and no dock), almost all of it in the GPU process. The UI-6 step was located per process type but not attributed to a single change.

The larger finding is that the main window had no memory trim at all. The island and the dock already lowered their WebView2 memory target 15 s after they went idle, but the orbit window never did, so a resting orbit held 225 to 245 MB although a trimmed tree is below 100 MB. Run-to-run variance in the old numbers (plus or minus 10 to 20 MB) came from whether the island and dock happened to be trimmed.

## Decision

### 1. Main window trim

`src-tauri/src/shell/resting_trim.rs` holds a pure state machine, `RestingTrim`, with an injected millisecond clock. After 15 s of continuous "resting" it reports once that the level should be low, and it reports normal again at the first sample that is not resting. A short interruption restarts the wait. A clock that runs backwards never trims.

`Shell::observe` (the 1 s observer thread) decides "resting" as: shell state is Resting, the window is not the foreground window, and the pointer is not over the window. It then calls `Platform::set_webview_memory_low`, which sets the WebView2 memory usage target level on the main window. Behavior while the user interacts is unchanged. Returning to normal takes at most one observer tick (measured about 1 s), and the render loop showed no frame gap over 100 ms in that check. Screenshots before the trim and after returning show the same orbit (planets sit at different drift phases only).

The env var `ORBIT_MAIN_TRIM=off` disables the trim. It exists only so memory measurements can compare the two states; nothing in the app sets it.

The trim state is now logged at info level (enums and booleans only): `island state`, `island webview memory level`, `dock state`, `dock webview memory level`, `main webview memory level`. These carry no titles, paths or tokens.

### 2. One minute-boundary clock

Six independent timers (15 s, 30 s and 60 s, different phases) updated the time in the hub, the status strip, the island clock, the agenda, settings and the orbit's day ring. They are replaced by `src/shared/minuteClock.ts`: one timer per page, armed only while somebody listens, firing just after each full minute, and announcing a minute only when it really changed. `useMinuteNow` wraps it for components. Tests cover the boundary maths, the single timer, early timers and unsubscribing.

### 3. Not changed

The UI-6 step (about 10 MB) and the favorites GPU cost are not reduced: with the trim in place the gate is met by a wide margin, and any change to icon textures risks the visual parity the owner asked to keep. Both are recorded as open optimization candidates, not as defects.

## Harness

`scripts/measure-release.ps1` (entry) and `scripts/measure-release.mjs` (orchestrator) are committed; `scripts/README.md` documents them. Parameters: `-Exe`, `-Favorites`, `-Dock on|off`, `-WindowSize`, `-Runs`, `-SettleSeconds` (60), `-MainTrim on|off`, `-Park x,y`, `-OutDir`, `-Label`. A run launches the exe with a fresh `--data-dir`, seeds N favorites on a first launch, restarts, opens all five island tabs, pins the window, parks the pointer outside the window and the approach bands, settles 60 s, then samples every 5 s for 3 minutes. It writes a CSV per run and a JSON summary (median, min and max over the last 90 s, per process type, plus CPU). It reads the app's own island, dock and main trim state from the log. A run is discarded and repeated (up to 4 attempts) if the pointer moved, a window was covered, or the exe is a dev build (the page URL is the dev server). It also checks at the end that no Run-key entry and no orbit-os process remains.

`cargo test --release` used to overwrite the release exe, turning later measurements into dev-flagged runs. `pnpm test:rust:release` now builds into `src-tauri/target/test-release`, and the harness rejects a dev-flagged exe.

## Results

Build times (wall clock, cold target dir): M9 305 s, UI-5 247 s, UI-6 265 s, UI-6b 266 s; the in-repo incremental release build takes about 1.5 minutes.

Bisect and attribution (private working set in MB, medians over the last 90 s; 12 favorites, tabs, dock on unless noted):

| Build | Run medians | Median | Min / max sample | GPU | CPU median | Worst 30 s |
|---|---|---|---|---|---|---|
| M9 | 232.8 / 233.0 / 239.4 | 233.0 | 231.5 / 243.9 | 117.0 | 0.62% | 4.3% |
| UI-5 | 222.8 / 243.2 / 229.0 | 229.0 | 222.1 / 250.2 | 115.4 | 0.63% | 4.0% |
| UI-6 | 241.7 / 243.2 / 255.6 | 243.2 | 241.0 / 257.7 | 121.9 | 0.62% | 3.9% |
| UI-6b | 243.4 / 242.5 / 251.6 | 243.4 | 242.0 / 255.5 | 122.2 | 0.62% | 3.6% |
| UI-6b, pointer parked at 6,5 (old driver) | 259.5 | 259.5 | 257.7 / 260.0 | 122.6 | 0.64% | 3.2% |
| current, main trim off, 0 favorites, dock off | 222.4 | 222.4 | 221.7 / 222.7 | 113.2 | 0.62% | 3.0% |
| current, main trim off, 12 favorites, dock off | 246.8 | 246.8 | 246.5 / 248.4 | 123.0 | 0.63% | 3.6% |
| current, main trim off, 12 favorites, dock on | 232.6 / 244.2 | 238.4 | 229.8 / 244.5 | 119.5 | 0.63% | 6.7% |
| current, trim on, 0 favorites, dock off | 89.0 | 89.0 | 69.8 / 98.5 | 16.1 | 0.63% | 5.0% |
| current, trim on, 12 favorites, dock off | 89.4 | 89.4 | 78.9 / 108.7 | 23.0 | 0.62% | 3.3% |

Final measurement on the fixed tree (true release exe, 12 favorites, tabs, dock on, 5 clean runs): run medians 78.4 / 76.2 / 81.0 / 89.0 / 99.9 MB, **median 81.0 MB**, min sample 75.6, max sample 109.9. GPU median 14.0, renderer 28.8, browser 16.5, Rust 16.0. CPU median 0.62% in four runs and 0.32% in one; worst 30 s window 2.8 / 1.9 / 5.7 / 4.7 / 3.6%. With 0 favorites and dock off: median 86.3 MB, max sample 91.3, CPU median 0.32%.

Each run has two or three 5 s samples above 3% of one core, and the worst 30 s window exceeded 5% once (run 3, 5.7%). The samples sit near the minute boundary or the trim transition; the remaining samples are 0.3 to 0.6%. The harness CSV keeps every sample for inspection.

## Gate semantics (replaces the informal 250 MB check)

1. Measure with `scripts/measure-release.ps1` on a true release exe built by `pnpm tauri build --no-bundle` immediately before, with the pointer parked outside the window and the approach bands, 12 favorites, five island tabs opened, dock on, 60 s settle, 3 minutes of samples.
2. The metric is private working set summed over the whole process tree, taken over the last 90 s of each run.
3. At least 5 clean runs. A run with a moved pointer, a covered window or a dev build is discarded and repeated; the log says so.
4. The gate passes when the median of the run medians is at most 234.6 MB (ADR-0020's 250 MB with 6% headroom) and no sample exceeds 250 MB. Resting CPU median is at most 1% of one core.
5. The untrimmed state (pointer inside the app, or foreground) is a separate condition: it measures 225 to 250 MB. The `-MainTrim off` rows above give that figure (median 238.4 MB with 12 favorites and dock on).

## Consequences

- Resting memory drops from about 243 MB to about 81 MB with the pointer away. Interaction wakes the renderer within about a second, and memory returns to the 225 to 250 MB range while the user works.
- ADR-0020 is not amended, because the resting gate is met. The untrimmed figure (about 238 to 247 MB with favorites) is close to the 250 MB limit. If the owner wants interaction counted against the budget, a proposed amendment is 260 MB for the interacting state only, justified by the 12 favorites cost (24 MB) and the UI-6 step (10 MB). The owner decides.
- No IPC, wire name, capability or persistence change. No new dependency; `Cargo.lock` is unchanged.

## Open

- Reduce the favorites GPU cost (about 24 MB) and the UI-6 step (about 10 MB) without changing the look; candidates are icon atlas size and label layer compositing.
- Cold start below 1.5 s, the full frame-tier runs and the accessibility audit stay on the M10 list.

## M10b: gate wording ratified

The owner ratified the gates in the ADR-0020 amendment. They replace "Gate semantics" above (median of medians at most 234.6 MB, no sample over 250 MB): resting is 120/150 MB, interacting 250/260 MB, resting CPU median 1% and no 30 s window over 5%. The island and dock approach zones are now small areas around the pill and the bar or strip (`island_approach_zone`, `dock_approach_zone`, 120 DIP margin) instead of full-width bands, so a pointer moving along the screen edge no longer wakes the 20 Hz poll or lifts the trim. The main-window trim already depended only on Orbit's own window facts (foreground, pointer over the window, shell state).

## M10b-2: what was measured on the real binary, and what changed

Release exe from `pnpm tauri build --no-bundle`, 12 favorites unless stated, dock on, Windows 11 at 125% display scale, one machine.

- **Frame tiers (ORBIT_DIAG=1, `node scripts/measure-wake.mjs --mode tiers`).** Before: interacting 55 to 57 fps, frame p95 20.1 to 24.6 ms. Cause: for a 16.7 ms interval the ticker waited with a timer and then for the next display frame, which doubled some intervals to about 33 ms. Fix in `src/renderer/ticker.ts`: intervals up to one display frame go straight to the display frame, and a display faster than the tier (144 Hz) skips frames to hold the rate. After: 59 fps, frame p95 17.5 ms (gate 18.33), render submit p95 1.4 ms (gate 6), engine step at most 0.5 ms (gate 1). The resting drift tier runs 16 fps with p95 68 ms against the 20 fps target because a timer and a display frame are chained; it stays under the CPU gate and is left for M10c. After 15 s of rest 0 frames are drawn, and with the window minimised 0 frames are drawn. The static tier and the effects on/off comparison were not measured on the real binary.
- **Interacting memory with the island expanded.** See the ADR-0020 amendment (eight runs, 246.6 to 259.6 MB medians).
- **Resting.** Three runs of 3 minutes at 12 favorites: medians 82.8, 87.4, 88.8 MB, highest sample 98.8 MB; CPU medians 0.93, 0.62, 0.63%; worst 30 s window 1.5, 1.4, 2.09%. Zero favorites, one run: median 73.0 MB (70.6 to 78.3), max 78.3, CPU median 0.93%, worst 30 s window 1.41%. All inside 120/150 MB and 1%/5%.
- **CPU spikes, corrected.** Earlier text said the spikes above 3% fall in the first minute after launch. That was wrong: the harness waits 60 s before sampling, so the spikes at sampler time 55.6 s and 140.8 s are about 115 s and 200 s after launch. In three resting runs there were three samples above 3%: 3.42% (browser process), 7.87% (renderer 2.83, the rest spread) and 3.10% (browser). Each is one 5 s sample and none moves a 30 s window above 5%. A timer at about 115 s after launch is suspected; none was found by searching for intervals in the code. Unresolved, M10c.
- **Wake after the trim.** Ten wakes at 125% scale: the first frame after the pointer enters is non-blank every time and differs from the trimmed frame in at most 0.75% of pixels (limit 1%). The orbit drifts again right after the wake, so later frames differ by up to 2.2%, which is expected. Wake latency to 150 ms could not be measured from outside: a CDP screenshot costs 300 ms or more. Without any capture, the longest frame gap in the seconds after a wake was 36 ms over ten wakes (limit 100 ms) and every wake produced frames within the same 1 s report. The 100% scale was not tested (one display).
- **Cold start.** Ten starts with an existing data directory: process start to the main window visible, median 793 ms, max 1180 ms (gate 1.5 s). Five starts with a fresh data directory: median 1159 ms, max 1273 ms. "Window visible" is the nearest external signal; first interactive frame inside the page was not timed.
- **Pointer covered by another Orbit window.** `is_pointer_over` now also requires that the window under the pointer is the main window or one of its children, so the island or dock above the main window no longer keep it awake.
- **Wire change.** One command, `diag_report`, in the main window capability. It does nothing unless the process was started with `ORBIT_DIAG=1` and then logs one line of numbers per second. No other capability changed; `Cargo.lock` is unchanged.
