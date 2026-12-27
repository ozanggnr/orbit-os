# ADR-0001: Bottom-most window by default, WorkerW opt-in

**Date**: 2026-12-15
**Status**: accepted (2026-12-16, after the M6 spike)
**Deciders**: owner
**Source**: the project plan §0, D1; spike in the M6 desktop spike checklist (maintainer working notes)

## Context

The shell has to sit at desktop level on Windows. Parenting to the WorkerW window puts it behind desktop icons, but WorkerW has changed across Windows 11 releases, and input delivery to a WebView2 child is its known failure area.

## Decision

We use a bottom-most, non-activating window as the default. WorkerW embedding is experimental and opt-in. `floating` mode is always available as a fallback. The M6 spike (the project plan §1.5 checklist) confirmed this decision. `desktop-bottom` is the default of release builds, `floating` the default of dev builds and the only mode of safe mode.

## Evidence (Windows 11, build 10.0.26300)

Automated with Win32 calls and real input on the release exe (`scripts/e2e-shell.mjs`):

| | desktop-bottom | desktop-workerw |
|---|---|---|
| Below all windows, no taskbar button, not in Alt+Tab | yes | yes |
| Visible on the desktop after Win+D, at the bottom again afterwards | yes | yes |
| Fullscreen app puts it into the Hidden tier | yes | yes |
| Hotkey opens the overlay, Esc and blur close it, the focus goes back | yes | yes |
| **Mouse moves and clicks arrive in Resting** | **yes** | **no** |

- WorkerW fails at the one thing that Resting is for: mouse input. The window that holds the desktop icons lies above it and gets the mouse. This is why it stays experimental.
- A WorkerW child also belongs to a window of `explorer.exe`, and Windows destroys it when Explorer restarts. We did not test this; it is on the owner's list.
- Win+D does not minimize the bottom-most window, but it lifts the desktop above it. The shell notices this (foreground event, and a check every second) and goes above the desktop without taking the focus.
- Mica: a window without the focus only gets the flat fallback color of Windows. The resting window never has the focus, so Mica brings nothing there, and we do not apply it. `window-vibrancy` was not added. The window stays transparent-capable.

Not tested by a machine: taskbar clicks, a real game, restart of `explorer.exe`, display and scale changes, sleep and lock. The steps are in the checklist. A failure there leads to the fallback below or to a new ADR.

**Fallback:** the `windowMode` setting, the tray menu and `--window-mode floating` switch to a normal window at any time. Safe mode does it too.

## Alternatives considered

- WorkerW as the default: rejected, because it gets no mouse input on this build.

## Consequences

- The default does not depend on undocumented shell internals.
- The shell sits above desktop icons unless they are hidden.
- The overlay is the top window but not topmost, so a frozen app cannot cover the Task Manager.
