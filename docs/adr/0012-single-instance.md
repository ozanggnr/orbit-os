# ADR-0012: One running copy per user

**Date**: 2026-12-16
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §1.5, M6; open question of M3

## Context

Two copies would put two shells on the desktop and register the same hotkeys. A second start is also a signal from the user: they want to see the app, or they want safe mode because the running copy is in the way.

## Decision

We use `tauri-plugin-single-instance`. A second start hands its arguments to the running copy and ends. Without arguments the running copy opens the overlay; with `--safe` it switches to safe mode. All other arguments of the second start are ignored.

## Alternatives considered

- Two copies on one database: safe for the data, but useless for a desktop shell.
- Our own named mutex and pipe: more Win32 code for the same result.

## Consequences

- `orbit-os.exe --safe` always helps, also while a copy runs.
- The second start is handled on the main thread of the running copy. If that thread hangs, a second start does nothing, and the Task Manager is the way out.
- A run with another `--data-dir` also goes to the running copy. Tests need the normal copy to be closed first, and `scripts/e2e-shell.mjs` refuses to start otherwise.
