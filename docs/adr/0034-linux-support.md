# ADR-0034: Linux support: platform boundary, X11 baseline, XWayland default, CLI commands instead of global shortcuts, Secret Service only

**Date**: 2026-12-24
**Status**: accepted (real-desktop verification tracked in `docs/design/linux-m12b-checklist.md`)
**Deciders**: owner
**Source**: the project plan M12, ADR-0018 (Linux as a target), ADR-0024 (platform traits), ADR-0027 (Google tokens), ADR-0033

## Context

M12a ports Orbit OS to Linux and verifies what can be verified in WSL2 (WSLg, a virtual X server, fakes). WSL has no
real desktop shell, no Secret Service, and no window manager that behaves like GNOME, KDE or XFCE. The port has to be
honest about that: what is proven by tests with fakes, and what needs a person at a real desktop (M12b).

## Decision

**Platform boundary.** Capabilities stay behind the traits in `src-tauri/src/platform/mod.rs` (`AppCatalog`,
`IconSource`, `Opener`, `TerminalLauncher`, `Clipboard`) and the shell's `Desktop` type. Linux implementations live
in `platform/linux/` and `shell/desktop_linux.rs`, selected with `cfg(target_os = "linux")`. Pure logic (the
desktop-entry parser, the autostart file writer, the secret-store adapter) compiles and is tested on every platform,
so Windows CI covers it too. Windows-only features (memory trim, WebView2 suspension, Shift at start) are no-ops on
Linux, not errors.

**Apps.** The catalog reads `.desktop` files under `$XDG_DATA_HOME` and `$XDG_DATA_DIRS`. `Exec` is parsed by the
Desktop Entry rules into an argument list and started directly, never through a shell. Field codes are dropped or
replaced as the specification says; shell syntax stays literal text. A line that cannot be parsed safely is refused.
The program is resolved from an absolute path or an absolute `PATH` folder only.

**X11 baseline, XWayland default.** Window behavior that Orbit OS needs (always on top, no taskbar entry, no focus
grab while resting) is reliable on X11 and not available through Wayland protocols for ordinary clients. The app
therefore sets `GDK_BACKEND=x11` at start when it is unset and an X server is reachable (XWayland on a Wayland
session). A value the user set is never changed. One log line says which backend is in use. Without any X server the
app still runs as a normal window and says so.

**Main window.** On Linux the main window is a normal floating window by default. Keeping it below other windows
(`desktop-bottom`) is available as an experimental setting; embedding behind desktop icons is Windows only.

**CLI commands instead of global shortcuts.** `orbit-os --toggle-overlay`, `--toggle-island` and `--safe` are sent to
the running instance through the single-instance plugin (on every platform). They are the supported way to bind a
key on Wayland, where applications cannot register global shortcuts. No portal or GlobalShortcuts dependency is added.

**Secret Service only.** Refresh tokens go to the Secret Service (GNOME Keyring, KWallet, KeePassXC) through the
`keyring` crate with the `sync-secret-service` feature and Rust crypto. When no Secret Service is running every call
fails with "unavailable", Google sign-in refuses before the browser opens, and nothing is written to a file. There is
no plaintext or "obfuscated" fallback, by design.

**Autostart.** `~/.config/autostart/orbit-os.desktop` (XDG autostart), written only after the same consent as on
Windows and only by release builds. For an AppImage the entry points at the AppImage file (`$APPIMAGE`), not at its
temporary mount. `--cleanup` removes the entry and the stored token.

**Packaging.** AppImage and `.deb` from the Tauri bundler. Only the AppImage self-updates; a `.deb` is updated from
the release page and the update status line says so.

## Consequences

- Linux behavior that depends on a real window manager (struts, EWMH window lists, input shapes, session lock) is not
  proven by M12a. Items not implemented are listed under "Not done in M12a" in the maintainers' handoff notes, and the checks for a
  real desktop are in `docs/design/linux-m12b-checklist.md`.
- New runtime dependency: `keyring` (Linux only) and its D-Bus and crypto crates. `cargo deny` stays clean.
- Wayland-only sessions without XWayland get a degraded shell (normal window, pinned apps only).

## Addendum (M12a-2): island and dock on X11

Status: accepted. The part of this ADR that said island and dock windows were not proven now has a decision and tests.

- **Window type.** Island and dock are `_NET_WM_WINDOW_TYPE_UTILITY` windows with `_NET_WM_STATE_ABOVE`, `SKIP_TASKBAR` and `SKIP_PAGER`, no decorations, and `WM_HINTS.input = false` until the user clicks into a text field. `DOCK` type was rejected: windows of that type cannot take keyboard focus under several window managers, and the island and the dock have text fields. openbox honors a bottom strut from a UTILITY window, which the tests prove; other window managers are on the M12b list.
- **Order of creation.** The X window of a hidden Tauri window does not exist yet and tao panics if asked to ignore the cursor on it. The shell realizes the GTK window first (no map), sets the hints, positions it and then shows it, as the Windows code does with its show flag. Two things tao does after the first configure event and the first draw (a fixed size at the creation size, and a focus hint again) are undone once, by handlers added after tao's.
- **Click-through** is an empty X input shape set on the window directly, driven by the same pointer-poll state machine as on Windows. The pointer position comes from the X server.
- **Strut.** `_NET_WM_STRUT_PARTIAL` is set only in "always" mode and removed on any other mode, when the dock is turned off, in safe mode and on close. The shell adds its own strut back to `_NET_WORKAREA` before it places the dock, otherwise the dock would rise by its own height on every change. Cost: a second panel that overlaps the dock's strip is ignored by the dock.
- **Window list.** `_NET_CLIENT_LIST` filtered to normal windows, `_NET_ACTIVE_WINDOW`, class and `_NET_WM_PID`. The frontend gets opaque `win:<generation>-<index>` ids. At the time of an action the shell checks the process id, the process start time from `/proc/<pid>/stat`, a hash of the executable path and a hash of the window class, and refuses on any mismatch. Activate uses `_NET_ACTIVE_WINDOW`; close uses `_NET_CLOSE_WINDOW` and never kills a process.
- **Session and display events.** logind through `zbus` (blocking, system bus): `PrepareForSleep` and the own session's `Lock` and `Unlock`. RandR screen changes and `_NET_WORKAREA` changes feed the same monitor reconcile and rehome logic as on Windows.
- **New dependencies.** `zbus` 4 (already in the tree through `keyring`; it adds `async-fs`), `x11rb` features `shape` and `randr`, and direct entries for `raw-window-handle` and `gtk`, both already in the tree. `cargo deny` stays clean.
- **Wayland** is unchanged: XWayland by default, no window list, pinned apps only, no portal dependency.

## Alternatives considered

- **Wayland-native layer-shell windows:** wanted by tiling and some GNOME setups, but GTK3 and WebKitGTK through Tauri
  do not support it cleanly. Revisit after Tauri moves to GTK4.
- **Global shortcuts through the XDG portal:** compositor support is uneven and it adds a dependency; CLI commands
  work everywhere a shortcut can run a command.
- **A file-based secret fallback:** rejected; it would put refresh tokens on disk.
