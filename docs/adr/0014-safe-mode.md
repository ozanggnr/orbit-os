# ADR-0014: Safe mode, and autostart after its gate

**Date**: 2026-12-16
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §1.5, §6 risk 8, M6

## Context

A shell that starts at sign-in and covers the desktop can lock users out of their computer. the project plan allowed autostart only behind a flag until safe mode was shown to work in a release build.

## Decision

**Safe mode** is a normal floating window with suspended providers and a banner that offers "Disable autostart" and "Reset layout". It starts with `--safe`, with Shift held at launch, with `Ctrl+Alt+Shift+Esc` at any time, after a crash loop (3 starts within 60 s without a ready marker), and when the database cannot be opened.

- The starts are counted in `boot.json`, written atomically, not in SQLite. An unreadable file is reset and logged.
- The hotkey is registered first, cannot be changed, and works without the webview. So does Quit in the tray menu.
- The startup order is: log, boot file, safe-mode hotkey, tray, database, window.
- In safe mode the window is shown at once. It does not wait for the first frame, because the frontend may be what is broken.
- Entering safe mode never waits for the database, and a panic in a window call does not disable it.
- A broken database file is left as it is. The app then uses settings in memory.

**Autostart** may now be registered by release builds without a flag, because the gate passed on 2026-12-16 (`SAFE_MODE_GATE_PASSED` in `src-tauri/src/shell/autostart.rs`). It is registered only when the owner turns it on, on the first-run screen or in Settings. It is off by default, and a start never registers it again on its own: an entry that the user removed stays removed. The exception is `--enable-autostart`, and only if the setting is on.

It is never registered by dev builds, by a process with administrator rights (the plugin would write a machine-wide entry), or in a run with `--data-dir` (a test run must not touch the owner's entry).

## Evidence

`node scripts/e2e-shell.mjs gate` on the release exe, checked through the log, `shell_status` and the real windows: `--safe`; Shift; a simulated crash loop (two starts killed before the first frame, then a third); a corrupt boot file together with a broken database; a second launch with `--safe`; the hotkey and tray Quit after the webview process was killed; both banner actions. Unit tests cover the detector, the state machine, the flags and the hotkey conflicts. `src-tauri/tests/windows_desktop.rs` registers and removes a Run entry under its own name.

## Alternatives considered

- Count the starts in SQLite: a broken database would disable the detector.
- Let the webview decide about safe mode: it is the part that is most likely to be broken.
- Register autostart by default: rejected, the owner has to agree first.

## Consequences

- A crash after the first frame does not count as a crash loop. The other triggers cover that case.
- If another program owns `Ctrl+Alt+Shift+Esc`, `shell_status` reports it. The tray, `--safe` and Shift still work.
- Safe mode lasts until the owner leaves it in the tray menu, or until the next normal start.
