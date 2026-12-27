# ADR-0031: Robustness: window watchdog, migration safety, edge-case policy (M10c-1)

- **Status:** accepted (proposed by the M10c-1 session; the owner has not yet ratified it)
- **Date:** 2026-12-23
- **Milestone:** M10c-1
- **Related:** ADR-0014 (safe mode), ADR-0024 (island), ADR-0026 (dock), ADR-0030 (memory and CPU)

## Context

Orbit OS starts at login and runs for weeks. M10c-1 hardens what happens when something outside the app goes wrong: a WebView2 process dies, the database file is old, new, damaged or locked, the machine sleeps, or the log grows.

## Decisions

### 1. Window watchdog (`src-tauri/src/shell/watchdog.rs`, `watchdog_runtime.rs`)

A pure state machine decides, the runtime acts. Each window has its own failure history.

| Window | Failure | Action | Counts toward the app crash loop |
|---|---|---|---|
| Island, dock | Renderer exited or unresponsive | Recreate only that window after a backoff of 250 ms, doubling to 4 s | No |
| Island, dock | 3 failures within 60 s | Disable that window for the session, log one line, show a non-blocking toast in the main window | No |
| Main | Renderer exited or unresponsive | Reload the page | Yes |
| Main | Browser process exited | Restart the app | Yes |
| Main | Crash loop reached | Safe mode | n/a |

Why a separate count: `BootFile::mark_ready` clears the start counter whenever the page reports ready, so a reload loop would never reach the crash-loop limit. Main failures therefore call `record_start` themselves. Island and dock failures must not push the user into safe mode, because the main window is fine.

Other WebView2 failure kinds (GPU, utility, frames) are recovered by WebView2 and are ignored.

### 2. Database safety (`src-tauri/src/store/open.rs`)

- Older schema: copy the database with `VACUUM INTO` to `<name>.bak-<time>-v<version>` before migrating. The newest 2 backups are kept. If the backup fails, the migration does not run.
- Newer schema than the app knows: the file is not opened for writing and is not changed. The app starts on an in-memory stand-in in safe mode (`DatabaseTooNew`) with an explanatory banner.
- Unreadable or corrupt file: moved aside to `<name>.corrupt-<time>` (with its `-wal` and `-shm`), never deleted. A new database starts and the user sees one notice.
- Locked by another program: 3 attempts, 500 ms apart, then a clear error (`Locked`) and the same stand-in as above.
- Clean exit: the write-ahead log is truncated (`wal_checkpoint(TRUNCATE)`).

### 3. Edge-case policy

- **Locked or sleeping session:** the island and dock hover polls are not faster than every 2 s (`shell/session.rs`). The first poll after unlock or resume re-reads monitors, taskbar and foreground window. Hotkeys are retried on resume and unlock (already in place).
- **Monitor or DPI change:** `WM_DISPLAYCHANGE` and `WM_DPICHANGED` already re-run the shell observation; the island and dock recompute their rectangle from the monitor on each poll. `monitors::rehome` is the pure rule for a window stranded by a removed monitor (move to the middle of the primary monitor); it is not yet called by the shell.
- **Explorer restart:** `TaskbarCreated` is already handled as a desktop change.
- **Clock jumps and DST:** the minute clock (`src/shared/minuteClock.ts`) never announces the same minute twice and re-arms from the wall clock each time. (The first version of this ADR said that focus and pomodoro timers use `performance.now()`; the app has no such timers. See the addendum.)
- **Log:** `orbit.log` rotates at 1 MB and keeps 3 files (at most 3 MB). Library crates log only at WARN. A test runs a scripted session with fake tokens, titles and note text and asserts that none reach the file.

## Consequences

- Positive: a dead island or dock cannot take the app into safe mode; a bad database file never costs user data silently; the logs have a hard size cap.
- Negative: `tracing-appender` became an unused dependency. It was removed in M10c-1b (see the addendum).
- Open: see "Not done in M10c-1" in the maintainers' handoff notes.

## Addendum (M10c-1b, 2026-12-23)

**What the real check changed.** The watchdog was first only unit tested. Ending island renderers in a release exe showed two defects that no unit test could: the rebuild after a destroy found the old window still registered and did nothing, and `on_window_event` took the close of the island or the dock for the close of the app. Decisions: (1) recreation of an auxiliary window runs on a worker thread, asks the main thread to destroy the window, waits (at most 3 s, polling every 25 ms) until its label is gone, then asks the main thread to rebuild; (2) only `CloseRequested` of the `main` window is "the user leaves". No test-only failure hook was added: killing the real renderer is repeatable with `scripts/check-watchdog.mjs`, so nothing test-only has to exist in the binary or the capability files.

**Edge cases that are now wired.** `DesktopChanged` reaches the platform as `reconcile_monitors` (main window rehomed with `monitors::rehome`; island and dock reposition, which also re-lifts the dock after an Explorer restart); `Resumed` and `SessionUnlocked` reach it as `refresh_after_wake` (Google data older than 15 minutes is refreshed once, backoff respected). The app has no keyboard hooks, so "re-validate hooks" means retrying hotkeys, as before. There are no focus or pomodoro timers; the countdown to a calendar event is a wall-clock quantity by nature.

**Resting tier.** The 16 fps seen in M10b-2 came from chaining a timer (15.6 ms grid) and a display frame (60 Hz). The timer now fires one display frame before the frame is due and `runFrame` hands an early frame back, so the tier keeps its 20 fps (measured 20 on the real exe) at the price of one or two extra display-frame callbacks per resting frame that draw nothing. The 20 fps target stays: the ADR text of M10b-2 that called 16 fps acceptable is superseded. The p95 of 65 ms is the 60 Hz quantum (3 or 4 frames), not jitter.

**Context menu.** The orbit action menu is placed once when it opens. Following the planet made the items move under the pointer and made the pin and unpin spec fail on every run.

**Numbers on the real exe** (M10c-1b, 125% display, idle machine): wake from the memory trim to the end of the first frame, median 8 ms, max 15.1 ms; no frame gap above 33 ms; cold start to the first orbit frame, median 822 ms, max 851 ms; static tier 0 frames at rest; resting 20 fps; interacting 59 fps, frame p95 17.7 ms. A 10-minute resting run with a per-process sample every second did not reproduce the CPU spikes at 115 to 200 s that M10b-2 saw once.

**Dependency.** `tracing-appender` was removed; `Cargo.lock` lost that crate and `symlink` only.
