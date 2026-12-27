# ADR-0035: Island feature tabs: power actions, media sessions, widgets and the active-app pill

**Date**: 2026-12-24
**Status**: accepted (real power calls, real audio and real media players are manual verification checks)
**Deciders**: owner
**Source**: UI-3b brief, ADR-0024 and ADR-0025 (island), ADR-0026 (dock hook), ADR-0031 to ADR-0034, the UI-3b design options (maintainer working notes)

## Context

The island gains three tabs and one pill option:

- **Controls**: volume and mute, five power actions (lock, sleep, sign out, restart, shut down) and launchers for
  a few system tools.
- **Music**: the system's media sessions (what Windows calls GSMTC), with play, pause, next and previous.
- **Widgets**: up to four world clocks, CPU, memory, free disk space, uptime and the battery.
- **Active app in the pill** (off by default): the icon and display name of the app in front.

These touch the machine's power state and audio, read what the user is listening to, and read which app is in
front. All of it must stay inside the island window, must be hard to trigger by accident or from another window,
and must not leak what the user is doing into logs or files.

## Decision

**One boundary.** Every new command is a Rust command with `guard::require(&caller, &[guard::ISLAND])`, is listed in
`build.rs`, appears in `capabilities/island.json` only, is registered in `collect_commands!`, and has a row in the
guard-test table and in the allowlist snapshot (registered 78, island 33; main and dock unchanged). The default
and dock capability files hold none of them, which `tests/unit/capabilities.test.ts` checks.

**Power actions behind a gate.** `controls::PowerGate` sits between the command and the system call.
- Lock and Sleep run when asked. Sign out, Restart and Shut down first return a 128-bit random token. The token is
  valid for 5 seconds, works once, and is bound to the action and to the window that asked. A wrong token changes
  nothing. A token that matches but is late or from another window is spent.
- At most one power action runs every 10 seconds.
- Windows are never forced closed: `ExitWindowsEx` is called without the force flags, so apps can ask to save.
- The real calls exist only in release builds (`cfg(not(debug_assertions))`). Debug builds get a stand-in that
  reports "power actions are off in development builds" and never calls the system. Tests use a fake backend.
- The UI asks in the island itself (Cancel has focus, the question is announced in a polite live region). Esc
  cancels the question first and collapses the island on the next press.
- Logs carry the action name and the outcome, nothing else.

**Volume.** A dedicated thread owns the COM audio endpoint. Reads are always allowed. Writes (level, mute) are
refused in debug builds unless the owner sets `ORBIT_ALLOW_VOLUME_WRITE=1` for a manual check; the tests and
the development flow never change the machine's volume.

**Launchers.** The island sends a fixed target name (`snip`, and the like). Rust maps it to a program or a URI that
is in the source; the island never sends a path or a command line.

**Media sessions.** The Music tab subscribes through `media_subscribe` and releases through `media_unsubscribe`;
the island does this when the tab mounts and unmounts, and its content is dropped four seconds after the island
closes. While subscribed, Rust follows change events of the system media session manager (no polling) and emits
`media:changed` to the island window only.
- Per session the island gets: an opaque id, the app's display name, title, artist, playback state, which buttons
  the player offers, and a thumbnail of at most 96 by 96 pixels as a PNG data URL of at most 48 KiB.
- The thumbnail is decoded once per session and track, kept only while subscribed, and dropped on unsubscribe.
- At most 8 sessions and 200 characters per text field. Commands (`media_command`) need a subscription, an id of
  at most 256 characters and one of three fixed verbs.
- Track titles, artists and art are never logged, cached on disk, or sent to any host. No new network host.
- Stopping waits at most 2 seconds for the worker, so a player that never finishes a thumbnail read can not block the
  island. Subscribe and unsubscribe are serialised, so a late stop can not end a newer worker.
- Linux has no backend: the tab shows "not available on this platform".

**Widgets.** `widgets_sample` reads counters (CPU ticks, physical memory, free space of the system drive, uptime,
the battery state) when the island asks. The island asks once a second only while the tab is on screen and calls
`widgets_reset` when it leaves. Nothing runs in the background. World clocks are formatted in the frontend with
`Intl.DateTimeFormat`, from zone names the owner types in Settings (at most four, checked in Rust and again on
screen). No weather, no network.

**Active app in the pill.** Off by default. When on, the dock's existing WinEvent watcher thread raises one more
flag on foreground changes; there is no second hook thread, and with the setting off the callback does no extra
work. The island's collapsed pill shows the program file name made readable ("code.exe" becomes "Code") and its
icon. Window titles are never read. The pill shows nothing for Orbit itself or while a fullscreen app runs. The
island can fetch the icon of the app on show only (`active_app_icon` refuses any other key). Icons for the pill live in a memory-only store and are dropped when the setting is turned off, so no file records which apps were in front. Limit: the watcher
belongs to the dock, so the pill needs the dock turned on (see the maintainers' handoff notes, "Not done in UI-3b").

## Threat model

| Threat | Control |
|---|---|
| A page or window other than the island calls a power, volume or media command | Window-label guard on every command; capability only in `island.json`; guard-table rows prove main and dock are refused |
| Injected script in the island triggers a shutdown | The island window loads only the app's own bundle (CSP, no remote content), so the realistic attacker is a bug, not a script. Confirm needs a token from a prior request; 5 s life, one use, bound to the window; 10 s gap, reserved before the action runs. A script that already runs inside the island could still request and confirm in turn, so the gate stops accidents and other windows, not code in the island itself. Lock and Sleep lose only the user's session state, never data |
| Tests or development builds change the machine | Real power code compiles into release only; volume writes need an env var only the owner sets; fakes behind traits |
| Media metadata leaks | Never logged, never persisted, never sent over the network, delivered to the island window only, released on unsubscribe |
| Foreground tracking becomes surveillance | Off by default; name from the file name only; nothing stored or logged; the event goes to the island only |
| Launchers run arbitrary programs | Fixed target names mapped in Rust |
| Extra background cost | Sampling only while the tab shows; media only while the tab is mounted; the pill adds one atomic read per dock tick |

## Consequences

- Real Lock, Sleep, Sign out, Restart and Shut down, real volume writes, and real players are verified only by the
  owner (steps in the maintainers' handoff notes). Everything else is covered by fakes and the mock IPC.
- Adding a power action means a new `PowerAction`, a row in the gate tests and a new ADR addendum.
- The island's lazy chunks grow by one per tab; the budget is checked in the exit run.
