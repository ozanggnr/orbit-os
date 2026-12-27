# Orbit OS on Linux

Status: **M12a, verified in WSL2 with fakes and a virtual X server only.** Nothing here has been run on a real GNOME,
KDE or XFCE desktop yet; that is M12b (`docs/design/linux-m12b-checklist.md`). Decisions are in ADR-0034.

## Support matrix

| Part | State | How it was checked |
|---|---|---|
| App list from `.desktop` files, icons, launching (no shell) | Done | Unit tests with hostile `Exec` lines, a marker-file test |
| Open links, folders, terminal, Claude resume | Done (`xdg-open`, common terminal emulators) | Unit tests; not launched on a real desktop |
| Google sign-in tokens in the Secret Service | Done; refuses with a clear message when none runs | Fake backend tests; WSL has no Secret Service, so the "unavailable" path ran for real |
| Start at sign-in (`~/.config/autostart/orbit-os.desktop`) | Done, release builds only, after consent; `--cleanup` removes it | Temp-folder tests |
| `--toggle-overlay`, `--toggle-island`, `--safe` | Done (also on Windows) | Controller tests |
| Main window | Floating window by default; `desktop-bottom` is experimental | Starts under WSLg and xvfb |
| Island and dock windows (always on top, off the taskbar, no focus steal, click-through, strut in "always" mode) | Done on X11 and XWayland (M12a-2) | Real app on Xvfb with openbox (`pnpm test:linux-x11`) and ignored Rust tests (`pnpm test:linux-x11:unit`). Not seen on a real desktop |
| Island Controls, Music and Widgets tabs, active app in the pill (UI-3b) | **Not available on Linux.** The tabs open and say so (Widgets still shows world clocks); the pill option is stored but does nothing | Fakes and the "unsupported" backends in `controls/`, `media/` and `widgets/` |
| Dock window list (EWMH `_NET_CLIENT_LIST`), focus and close | Done on X11; Wayland shows pinned apps only | Two real X clients under openbox: opaque ids, stale and recycled ids refused, activate, close by request |
| Session lock and suspend (logind) slowing the polls | Done | Lock and unlock: real logind in WSL (systemd is PID 1 there). `PrepareForSleep`: fake signal only |
| Monitor, work area and DPI changes | RandR and `_NET_WORKAREA` events move the island and dock | `xrandr` resize on Xvfb; one monitor only |
| Global hotkeys | Work on X11 and XWayland through the existing plugin; use the CLI commands on Wayland | Not tried on a real desktop |
| Packaging | AppImage (about 88 MB) and `.deb` (about 10 MB) build | Built in WSL. The AppImage was started under Xvfb for 10 s (first-run window, exits on TERM). The `.deb` layout was listed, not installed |
| Updates | AppImage updates itself; a `.deb` shows "download from the release page" | Pure-function test; no real update run |

## Install

Download from the Releases page, together with `SHA256SUMS-linux`, and check it: `sha256sum -c SHA256SUMS-linux --ignore-missing`.

- **AppImage:** `chmod +x Orbit-OS_<version>_amd64.AppImage`, then run it. It needs FUSE 2 (`libfuse2` on Ubuntu 22.04
  and newer) or run it with `--appimage-extract-and-run`.
- **.deb:** `sudo apt install ./Orbit-OS_<version>_amd64.deb`. Updating means installing the next `.deb`.

Both are built on Ubuntu 22.04, so they run on that release and newer.

## Runtime dependencies

`libwebkit2gtk-4.1-0`, `libgtk-3-0`, `xdg-utils` (the `.deb` pulls them in). For Google sign-in a Secret Service
provider must be running: GNOME Keyring, KWallet (with the Secret Service bridge) or KeePassXC. Without one, Orbit OS
works but says "No secure storage is available" and never stores a token on disk.

## Wayland and X11

Orbit OS starts with `GDK_BACKEND=x11` when you have not set it, so it runs through XWayland on a Wayland session.
Set `GDK_BACKEND=wayland` yourself to override it; the shell features that need X11 will then be missing. The log
has one line saying which backend is in use.

## Binding the CLI commands to keys

Wayland does not let an application grab global keys, so bind a key in your desktop to a command. The running
instance receives it; nothing starts twice.

| Command | Does |
|---|---|
| `orbit-os --toggle-overlay` | Opens or closes the overlay (same as the hotkey) |
| `orbit-os --toggle-island` | Opens or closes the top island |
| `orbit-os --safe` | Safe mode |

For an AppImage use its full path instead of `orbit-os`.

- **GNOME:** Settings > Keyboard > View and Customize Shortcuts > Custom Shortcuts > add, command as above.
- **KDE Plasma:** System Settings > Keyboard > Shortcuts > Add New > Command or Script.
- **XFCE:** Settings > Keyboard > Application Shortcuts > Add.

## Known gaps

- The island and the dock were verified on openbox only. GNOME (Mutter), KDE (KWin) and XFCE may treat the UTILITY
  type, the strut or the input shape differently; that is the M12b checklist. Compositor transparency was not tried
  (Xvfb has none; the shell logs nothing about it yet).
- Under a native Wayland session without XWayland the island and the dock do not exist; pinned apps only.
- One monitor only. Several monitors, and plugging one in or out, were not tried.
- Real suspend and resume were not tried; the sleep signal runs through a fake source.
- The dock keeps only its own strut out of the work area it measures; another panel whose strut overlaps the dock's
  strip is ignored by the dock.
- Playwright's WebKit scrolls the focused search field of the island out of view in the "search filled" surface (three
  axe-walk specs are `fixme` under the WebKit project). Chromium passes. The cause is not found.
- Software rendering (xvfb, WSLg) shows about 35 frames per second with p95 near 32 ms. This is information only;
  the 60 fps budget is a Windows gate.
- Memory trim and WebView2 suspension are Windows only.

## Running the checks

From a WSL2 Ubuntu (or any Linux) checkout, with the Tauri build packages installed (see `ci.yml`, job `verify-linux`):

```
pnpm install --frozen-lockfile && pnpm lint && pnpm typecheck && pnpm test && pnpm build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
pnpm tauri build --no-bundle && bash scripts/linux-smoke.sh src-tauri/target/release/orbit-os 10   # needs xvfb
PW_WEBKIT=1 xvfb-run -a pnpm exec playwright test --project=webkit --workers=1                       # WebKit specs
pnpm tauri build --bundles appimage,deb
```

Real window manager checks (needs `openbox xdotool wmctrl xterm x11-apps` from apt, see `scripts/README.md`):

```
cargo build --manifest-path src-tauri/Cargo.toml --release --example x11_probe
pnpm test:linux-x11:unit      # ignored Rust tests: overlay hints, strut, window list, logind
pnpm test:linux-x11           # the release app on Xvfb with openbox
```

Do not build on a Windows drive mounted into WSL (`/mnt/c`); copy the tree into the Linux home folder first and leave
out `node_modules`, `target`, `.git` and `.env.local`.
