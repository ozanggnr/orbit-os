# Orbit OS

A desktop shell for Windows (with an experimental Linux port) that replaces the plain desktop with an orbital app launcher, a top island, and a bottom dock.

[![CI](https://github.com/ozanggnr/orbit-os/actions/workflows/ci.yml/badge.svg)](https://github.com/ozanggnr/orbit-os/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform: Windows 10/11 | Linux experimental](https://img.shields.io/badge/platform-Windows%2010%2F11%20%7C%20Linux%20(experimental)-informational)

![Orbit OS dark theme: favorites and frequent apps around the center hub and day ring](docs/screenshots/orbit-dark.webp)

## What it is

Orbit OS launches at sign-in (with your consent) and sits beneath your open windows as your desktop surface:

- **Orbital desktop:** your favorite and frequently used apps orbit around a center hub (next meeting countdown and active git repository) inside a 24-hour clock ring over a procedural interactive galaxy.
- **Top island:** expands on hover or hotkey (`Ctrl+Alt+Shift+I`) with eight tabs — **Workbench** (git repos, folders, Claude Code session metadata), **Calendar** (month grid with dot/ring markers), **Search**, **Notes**, **Tasks** (local tasks with reminders and optional Google Tasks), **Controls** (volume, power actions, Exit), **Music** (system media playback with opt-in synced lyrics), and **Widgets** (world clocks, CPU, memory, disk, battery).
- **Bottom dock:** pinned and running windows with magnification, window lists, and battery indicator.
- **Platforms:** Windows 10/11 first; Linux experimental ([docs/LINUX.md](docs/LINUX.md)); no macOS.

## Screenshots

| Light theme | First-run consent |
| --- | --- |
| ![Orbit OS light theme](docs/screenshots/orbit-light.webp) | ![First-run desktop consent screen](docs/screenshots/first-run.webp) |

| Calendar | Tasks with reminders |
| --- | --- |
| ![Island Calendar tab](docs/screenshots/island-calendar.webp) | ![Island Tasks tab](docs/screenshots/island-tasks.webp) |

| Music with synced lyrics | Controls |
| --- | --- |
| ![Island Music tab](docs/screenshots/island-music.webp) | ![Island Controls tab](docs/screenshots/island-controls.webp) |

| Workbench | Settings > Appearance |
| --- | --- |
| ![Island Workbench tab](docs/screenshots/island-workbench.webp) | ![Settings Appearance and Orbit apps](docs/screenshots/settings-appearance.webp) |

![Bottom dock with pinned and running apps](docs/screenshots/dock.webp)

## Key details

### Desktop mode and recovery

Orbit OS performs a **soft takeover**: `explorer.exe` keeps running and is never replaced.

- In **Desktop mode**, Orbit covers the primary monitor below all other windows (never in Alt+Tab, never minimized by `Win+D`/`Win+M`) and sets the Windows taskbar to auto-hide after the first healthy frame.
- Every exit path restores the taskbar to its prior state: **Exit Orbit OS** in Settings or Controls, `Ctrl+Alt+Shift+Q`, `orbit-os.exe --quit`, tray Quit, switching to **Window mode**, safe mode, crash recovery on next start, `orbit-os.exe --restore-taskbar`, and uninstall.
- **Safe mode:** press `Ctrl+Alt+Shift+Esc`, hold `Shift` at launch, or start with `--safe` to open a plain window with island, dock, and providers off and the taskbar restored. Three failed starts within a minute enter safe mode automatically.
- **Window mode:** available at first run ("Keep Windows as it is") or in Settings at any time.
- **Advanced note:** the legacy `windowMode: "desktop-workerw"` setting is unsupported and not shown in Settings; `DesktopBottom` is the only supported Desktop mode ([ADR-0039](docs/adr/0039-desktop-mode-and-exit.md)).

### Performance budgets

Measured on one Windows 11 26H2 machine (`1920×1080` at 125% DPI, 12 favorites, dock enabled, official `scripts/measure-release.mjs` harness):

| Metric | Budget | Measured (one machine) |
| --- | --- | --- |
| Resting memory (process tree) | `<= 120 MB` median (`< 150 MB` max) | `85.7 MB` median (`90.6 MB` max) |
| Resting CPU | `<= 1%` median (`<= 5%` per 30 s) | `0.32%` median (`0.93%` max 30 s) |
| Interacting memory (island collapsed) | `<= 250 MB` median (`<= 260 MB` max) | `241.6 MB` median (`251.3 MB` max) |
| Interacting memory (island expanded) | `<= 265 MB` median (`<= 280 MB` max) | `249.9–255.2 MB` median (`259.9 MB` max) |
| Frame time p95 (24 planets, `2560×1440`) | `<= 18.33 ms` (render `< 6 ms`, engine `< 1 ms`) | `16.80 ms` (render `1.80 ms`, engine `0.50 ms`) |
| Cold start to first frame | `< 1.5 s` | `729 ms` median (`870 ms` max) |

### Privacy and what goes online

Data stays on your PC in `%APPDATA%\app.orbitos.shell` (`orbit.db`, rotating `logs\` without titles/tokens/file contents, and two database backups). Claude Code sessions are read as metadata only (title, folder, timestamp). There is **no telemetry** and no crash reporting.

| Host | Purpose | When contacted |
| --- | --- | --- |
| `github.com`, `*.githubusercontent.com` | Update checks and signed release downloads | Daily while automatic update checks are on, or on "Check now" |
| `accounts.google.com`, `oauth2.googleapis.com`, `www.googleapis.com` | Google Calendar and Tasks | Only after you save your own Google client and connect |
| `console.cloud.google.com` | Opens in your default browser from the setup guide | Only when you click a setup-guide button |
| Calendar feed hosts you add | Read-only iCal/ICS fetch (HTTPS, port 443, up to 5 links) | Only if you add a feed (on add, start if stale, every 15 min, after wake) |
| `lrclib.net` | Synced lyrics (sends title, artist, album, length; sees your IP) | Only after you turn on **Settings > Synced lyrics** (off by default; memory-only cache) |

### Security posture

- **Least-privilege windows:** `main`, `island`, and `dock` each have separate Tauri capabilities (`src-tauri/capabilities/`) plus Rust window-label guards; the frontend never calls external services or OS APIs directly.
- **No baked-in credentials:** releases ship with no Google OAuth client; CI scans release binaries (`prepare-release.mjs --scan-binary`) to enforce this.
- **OS credential store only:** Google client secrets, refresh tokens, and calendar feed URLs are stored exclusively in Windows Credential Manager (or Secret Service on Linux) under `OrbitOS:*`, with no plaintext file fallback.
- **Local-only data and redacted logs:** notes, local tasks, and caches stay in local SQLite; tokens, calendar URLs, titles, window names, and lyrics are never logged.
- **Unsigned installer, signed updates:** the Windows installer does not yet have an Authenticode certificate (verify `SHA256SUMS.txt` before running); in-app updates are independently verified with a built-in minisign public key.

## Install

Requirements: Windows 10 1809+ (64-bit) or Windows 11, and Microsoft Edge WebView2 Runtime 110+ (installed automatically if missing).

### Option A: Download from Releases (recommended)

1. Download `Orbit-OS_<version>_x64-setup.exe` and `SHA256SUMS.txt` (or `SHA256SUMS`) from [GitHub Releases](https://github.com/ozanggnr/orbit-os/releases).
2. Verify the checksum: `Get-FileHash .\Orbit-OS_<version>_x64-setup.exe -Algorithm SHA256`.
3. Run the installer. It installs per-user with no administrator prompt. Because it is unsigned, Windows SmartScreen may show "Windows protected your PC" — after verifying the SHA-256, choose **More info → Run anyway**.

### Option B: `Install-OrbitOS.cmd`

Download and run [`Install-OrbitOS.cmd`](Install-OrbitOS.cmd) from this repository. It queries the latest GitHub release over TLS 1.2+, downloads the installer and `SHA256SUMS.txt`, refuses to run on a hash mismatch, shows version and signature status, asks `Y/N`, runs the normal interactive installer (never `/S`), and deletes the temporary download. Note: `Install-OrbitOS.cmd` is also unsigned, so Windows SmartScreen may warn if extracted from a downloaded ZIP.

### First run and undo

First run opens a normal window asking **"Use Orbit as your desktop?"** with toggles for sign-in start and taskbar auto-hide. Nothing changes until you choose **Use Orbit as my desktop** or **Keep Windows as it is**. To undo later, switch to Window mode in Settings, press `Ctrl+Alt+Shift+Q` (Exit), press `Ctrl+Alt+Shift+Esc` (safe mode), or uninstall via **Settings > Apps** (uninstall runs `--cleanup`, restoring the taskbar and removing autostart and stored tokens).

### Linux (experimental)

AppImage and `.deb` packages are published on Releases with `SHA256SUMS-linux`. See [docs/LINUX.md](docs/LINUX.md) for install steps, X11/Wayland notes, and known gaps.

## Connect Google or calendar feeds (optional)

Orbit OS works with no account. To connect Google Calendar and Tasks, create your own Desktop app OAuth client in Google Cloud Console and paste its ID and secret in **Settings > Connections** — [docs/GOOGLE-SETUP.md](docs/GOOGLE-SETUP.md) walks through each step (access is read-only unless you enable **Allow editing tasks**). For read-only calendars without Google sign-in, paste up to five private HTTPS iCal links in **Settings > Connections**.

## Technologies

| Layer | Technology | Role |
| --- | --- | --- |
| Desktop core | Tauri 2 + Rust | Window management, taskbar/hotkeys, SQLite, OS keychain, providers, IPC |
| UI | React 19 + TypeScript + Vite | Surfaces (`main`, `island`, `dock`), typed design tokens, CSS Modules |
| Orbit canvas | PixiJS 8 | GPU-rendered rings, planets, interactive galaxy background |
| State & chrome motion | Zustand + Framer Motion | Frontend cache over SQLite; reduced-motion-aware UI transitions |
| Storage | SQLite (`rusqlite`) | Local settings, pins, notes, tasks, reminders, provider caches |
| Testing & CI | Vitest + Playwright + GitHub Actions | Unit/property tests, headless e2e/a11y/text-fit, release builds |
| Windows packaging | NSIS | Per-user installer, finish-page autostart consent, uninstall `--cleanup` |

## Build from source

Prerequisites: Windows 10 1809+ / Windows 11 (or Ubuntu 22.04+ with Tauri GTK/WebKit libs), Node 22+, pnpm 12+, Rust stable (1.95+), MSVC Build Tools, and WebView2 Runtime 110+.

```powershell
node scripts/check-prereqs.mjs   # verify toolchain and WebView2
pnpm install
pnpm dev                         # UI in a browser with fictional mock data
pnpm tauri dev                   # full desktop app (never registers autostart)
pnpm lint && pnpm typecheck && pnpm test
pnpm build && pnpm e2e           # production build and headless Playwright suite
pnpm tauri build --bundles nsis  # Windows installer (see docs/RELEASING.md for signing)
pnpm docs:screenshots            # regenerate fictional docs/screenshots/*.webp
```

## Project layout and docs

`src/` holds the React/TypeScript frontend (`engine/` is pure TS, `renderer/` is PixiJS, `features/` holds surfaces), `src-tauri/` holds the Rust core, `tests/` holds Playwright specs, and `scripts/` holds tooling. See [docs/CODEMAP.md](docs/CODEMAP.md) for a task-oriented map.

- [docs/adr/README.md](docs/adr/README.md) — Architecture Decision Records
- [SECURITY.md](SECURITY.md) — vulnerability reporting and security scope
- [CONTRIBUTING.md](CONTRIBUTING.md) — setup, test commands, and coding rules
- [CHANGELOG.md](CHANGELOG.md) — release history

## Roadmap

- Real-desktop verification across Linux desktop environments ([docs/design/linux-m12b-checklist.md](docs/design/linux-m12b-checklist.md))
- Windows Authenticode code signing ([docs/RELEASING.md](docs/RELEASING.md))
- Read-only Gmail and Microsoft 365 calendar/tasks providers

## License and credits

MIT — see [LICENSE](LICENSE).

- Inspired by [PixelPerch](https://github.com/Rover1218/PixelPerch) (MIT).
- Bundled open-licensed fonts: Inter and JetBrains Mono (`@fontsource-variable`, SIL OFL 1.1).
- Third-party dependency notices: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
