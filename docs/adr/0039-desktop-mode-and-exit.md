# ADR-0039: Desktop mode: soft shell takeover, taskbar auto-hide, exit and recovery

**Date**: 2026-12-26
**Status**: accepted
**Deciders**: owner
**Source**: UI-8b brief, ADR-0024, ADR-0026, ADR-0031, ADR-0033, ADR-0035, ADR-0038

## Context

Orbit OS is meant to be what the user sees instead of the Windows desktop: full screen on the main monitor, no title
bar, below every other window, started at sign-in. ADR-0024 already gives the window a bottom layer (`DesktopBottom`).
What was missing: a user-facing choice with consent, a way to hide the taskbar that can never strand the user, a
visible Exit, and a recovery story for a crash or a kill.

## Decision

1. **Two user-facing modes on Windows.** *Desktop mode* maps to the existing `DesktopBottom` layer; *Window mode* maps to
   `Floating` (a normal resizable window). The stored choice is `desktopMode` (`unset`, `desktop`, `window`). Rules live in
   `shell/desktop_mode.rs` and `shell::resolve_window_mode`. Safe mode, `--safe`, a crash loop and development builds
   always resolve to Window mode. `unset` means a new install stays in a normal window until the first-run screen is
   answered, and an install from before this change (onboarding already completed) keeps its old layer. The legacy
   advanced `windowMode: "desktop-workerw"` setting is **unsupported** and is not shown in Settings (retained in code
   only for backwards compatibility; `DesktopBottom` is the only supported Desktop mode). Linux keeps window mode only
   (ADR-0034).
2. **In Desktop mode the window ignores close and minimise.** `close_requested` returns "ignore" for the main window
   (Alt+F4, WM_CLOSE from the system menu); a subclassed `WM_SYSCOMMAND` swallows `SC_MINIMIZE`. Only the Exit action quits.
3. **Taskbar auto-hide through the shell's own setting**, `ABM_GETSTATE` / `ABM_SETSTATE` on the primary taskbar, never
   by hiding the taskbar window. Orbit changes the state only when auto-hide was off, and only after the first healthy
   frame (`taskbar_wanted(hide_setting, mode, is_safe, is_ready)`). A marker file `taskbar-marker.json` in the app data
   folder is written before the change and removed after the restore. It always records "prior: off", because Orbit
   never touches a taskbar that was already auto-hiding. At login the taskbar may not exist yet: the service retries for
   up to 30 s. After an Explorer restart (`TaskbarCreated` is seen as a monitor reconcile) the state is applied again.
4. **Restore paths.** Exit, switch to Window mode, turning the setting off, safe mode, a panic hook, `--cleanup`
   (uninstall), the next start after a crash or kill (the marker triggers restore first, then apply again), and the
   `orbit-os.exe --restore-taskbar` command (no window, exits at once; exit code 1 when the taskbar was not found and the
   marker is kept).
5. **Exit.** "Exit Orbit OS" is in Settings and in the island's Quick Controls. It is two steps like the power actions:
   `app_exit_request` returns a one-time token valid 5 s; `app_exit_confirm(token)` spends it. Only the main and island
   windows may call either; requests are rate limited (one per second). A token is spent by a matching confirm that
   arrives too late or from the wrong window. The same sequence runs for the tray Quit, a normal window's close, the new
   hotkey `Ctrl+Alt+Shift+Q` (registered with the safe-mode hotkey, so it also works in safe mode; conflicts are reported
   like the other hotkeys) and `orbit-os.exe --quit` (through the single-instance callback, or, when no copy runs, it
   starts and leaves). The shutdown watchdog is armed first. Sequence (`shell/exit.rs`, tested with fakes): restore taskbar, unregister hotkeys, close island
   and dock, WAL checkpoint, stop services, exit 0, with a watchdog thread that forces the exit if a step hangs. It does
   not depend on the watchdog or on safe mode.
6. **First run.** One screen before the others: "Use Orbit as your desktop?" with a summary, how to undo, two switches
   (start at sign-in, hide the taskbar; both on) and two buttons. Nothing changes before a button is pressed. "Keep
   Windows as it is" stores Window mode, no autostart, no taskbar change. In a build that cannot register autostart the
   autostart switch is disabled with a reason.
7. **Installer.** The finish-page box "Start Orbit OS when I sign in" is now checked by default. Silent and passive
   installs never show the page and never enable autostart. The uninstaller runs `--cleanup`, which now also restores
   the taskbar (first, before the credential and Run-key cleanup).
8. **Dock and taskbar.** The dock already reads the taskbar's auto-hide state and edge (`dock_logic.rs`, `TaskbarFacts`)
   and places itself above the reveal height of an auto-hide taskbar at the bottom edge, so the two do not overlap. The
   decision is to keep that logic and not add a special case. Whether hover feels right at the bottom edge is a deferred
   real-desktop check.

## Deliberately not done

- **Replacing Explorer as the Windows shell** (the Winlogon `Shell` value). It would remove the taskbar, Start, the
  notification area and Alt-Tab for the user, makes a bad build unrecoverable without safe boot, and needs
  administrator rights. A soft takeover can always be undone from the keyboard.
- **Hiding or closing the taskbar window.** A hidden window cannot be restored by the user from the taskbar's own menu,
  and Explorer restarts bring it back out of step. The auto-hide setting is the supported, visible switch.
- **Touching secondary monitors or secondary taskbars.** Only the primary monitor and primary taskbar are changed.
- **Marking the window "always on bottom" with a hook.** The existing bottom layer is enough.

## Security review addendum

- *New window styles.* Desktop mode sets borderless, tool-window and no-activate styles on Orbit's own main window only.
  No styles are set on other processes' windows.
- *Ignoring close.* A window that ignores close is a way to lock a user in. The ways out are: the Exit button, the tray
  Quit, `Ctrl+Alt+Shift+Q`, `--quit`, safe mode (`--safe`, `Ctrl+Alt+Shift+Esc`, window mode with the taskbar restored),
  Task Manager (then `--restore-taskbar`, or the next start restores by itself), and uninstall.
- *Taskbar state.* A change to a user-visible system setting is made reversible by the marker before the change, the
  restore in every exit path, and the CLI. The marker holds no user data. A corrupt marker is read as "prior: off" (restore
  to off is the safe default because Orbit only ever turns auto-hide on).
- *Exit tokens.* Random, single use, 5 s, bound to the request, spent on use or on a late match; calls from windows other
  than main and island are refused by the guard; the allowlist snapshot tests (`capabilities.test.ts`, the Rust
  allowlist table) were updated on purpose: 101 commands, main 54, island 44, dock 13. The dock cannot exit Orbit.
- *`--quit` and `--restore-taskbar`* take no value, read no files and need no secret. A second copy only forwards the
  command to the running one. Anything that can start a process as the user can already end Orbit.
- *Logging.* No titles, process names or paths are logged; the taskbar service logs only outcomes.

## Alternatives considered

- Hiding the taskbar by hiding its window: rejected (above).
- Asking for desktop mode inside Settings only: rejected; the user would not learn that the screen will be covered
  until it happens. Consent is a first-run decision with an undo path shown on the same screen.
- A hotkey-only exit: rejected; a visible button is the primary path.

## Consequences

- A new install is safe by default (normal window until the user answers).
- Desktop-mode behaviour (z-order, Win+D, Win+M, Alt-Tab, Alt+F4, taskbar auto-hide and recovery) is verified on Windows 11;
  multi-monitor setups, other DPI scales, Explorer restart, and real sign-in autostart remain manual checks.
- WinEvent hooks are not unhooked one by one at exit; they end with the process.
- The installer box (ticked by default) can turn autostart on at the first start, before the consent screen is answered.
  This is the user's own act in the installer; "Keep Windows as it is" turns it off again.
- The hub (centre of the orbit) has no context menu yet, so Exit lives in Settings, the island Quick Controls, the tray,
  `Ctrl+Alt+Shift+Q`, and `--quit`.

## Addendum (FIX-1, 2026-12-26)

Four Desktop-mode and CLI findings from TEST-1 were addressed:

1. **Post-onboarding transition (`Floating` → `Desktop`).** On a fresh install, the window starts in `Floating` (`Overlay`)
   for onboarding. Previously `Machine::set_mode` kept `state = Overlay` when switching to `DesktopBottom`, leaving Orbit
   raised and activatable above newly opened apps until restart. `Machine::set_mode` now drops `Overlay` to `Resting` when
   moving from `Floating` into a desktop layer, running the exact same placement (`HWND_BOTTOM`, `WS_EX_NOACTIVATE`) and
   post-ready taskbar auto-hide path as a cold Desktop start. Auxiliary windows (`IslandApp`, `DockApp`) now use the shared
   reactive `useAppearance` hook so theme and motion follow both `settings:changed` events and OS `prefers-color-scheme`
   changes without a restart.
2. **CLI flag ordering.** `flags::parse_cli` now parses the full `argv` before dispatch so `--restore-taskbar`,
   `--cleanup`, `--quit`, `--toggle-overlay`, `--toggle-island`, `--safe`, `--data-dir` and `--window-mode` work in any
   order (fixing `orbit-os.exe --data-dir <dir> --restore-taskbar`). No-UI standalone actions (`--cleanup`,
   `--restore-taskbar`) exit before any window, database or single-instance setup regardless of position; unknown flags
   and invalid values are rejected with a short static message on stderr (exit 2) that never echoes paths.
3. **Revealed-taskbar bottom safe inset.** In Desktop mode with `hideTaskbar` enabled (and safe mode off), a token-backed
   bottom clearance (`--size-taskbar-reveal-inset: 48px`, resolved by pure `needsTaskbarBottomInset` in
   `src/features/shell/safeInset.ts`) lifts the bottom-left command bar and bottom-right orbit setup hints clear of the
   auto-hidden Windows taskbar reveal band.
4. **Exit hotkey confirmation note.** TEST-1 confirmed that `Ctrl+Alt+Shift+Q` exits directly without opening the two-step
   UI confirmation dialog. This is intentional: the four-key global chord (`Ctrl+Alt+Shift+Q`), tray Quit, and `--quit`
   act as their own explicit confirmation and run the exit shutdown sequence (`shell/exit.rs`) directly, whereas the
   on-screen "Exit Orbit OS" buttons in Settings and Quick Controls use the 5-second token two-step confirmation.
