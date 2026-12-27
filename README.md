# Orbit OS

A desktop shell for Windows (with an experimental Linux port) replacing the plain desktop with an orbital app launcher, top island, and bottom dock.

[![CI](https://github.com/ozanggnr/orbit-os/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/ozanggnr/orbit-os/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![Windows 10/11](https://img.shields.io/badge/platform-Windows%2010%2F11-0078D6)
![Linux experimental](https://img.shields.io/badge/platform-Linux%20experimental-E8A317)

![Orbit OS dark theme](docs/screenshots/orbit-dark.webp)

## What it is

Orbit OS launches at sign-in (with your consent) and sits beneath open windows as your desktop surface. Favorite and frequent apps orbit a center hub (next meeting countdown and active git repo) inside a 24-hour clock ring over an interactive galaxy. A top island (`Ctrl+Alt+Shift+I`) adds **Workbench**, **Calendar**, **Search**, **Notes**, **Tasks** with reminders, **Controls**, **Music** (with opt-in synced lyrics), and **Widgets**, paired with a bottom dock for pinned and running windows. Windows 10/11 first; Linux experimental ([docs/LINUX.md](docs/LINUX.md)); no macOS.

## Screenshots

| Light theme | First-run consent |
| --- | --- |
| ![Orbit OS light theme](docs/screenshots/orbit-light.webp) | ![First-run consent](docs/screenshots/first-run.webp) |

| Calendar | Tasks with reminders |
| --- | --- |
| ![Calendar tab](docs/screenshots/island-calendar.webp) | ![Tasks tab](docs/screenshots/island-tasks.webp) |

| Music with synced lyrics | Controls |
| --- | --- |
| ![Music tab](docs/screenshots/island-music.webp) | ![Controls tab](docs/screenshots/island-controls.webp) |

| Workbench | Settings > Appearance |
| --- | --- |
| ![Workbench tab](docs/screenshots/island-workbench.webp) | ![Settings Appearance](docs/screenshots/settings-appearance.webp) |

![Bottom dock](docs/screenshots/dock.webp)

## Key details

- **Desktop mode and recovery:** Soft takeover — `explorer.exe` keeps running. Desktop mode covers the primary monitor below other windows (excluded from Alt+Tab, survives `Win+D`/`Win+M`) and auto-hides the taskbar after the first healthy frame. The taskbar is restored on Exit (Settings/Controls button, `Ctrl+Alt+Shift+Q`, `--quit`, tray Quit), switching to Window mode, safe mode (`Ctrl+Alt+Shift+Esc`, `Shift` at launch, `--safe`), crash recovery (`--restore-taskbar`), or uninstall. Legacy `windowMode: "desktop-workerw"` is unsupported ([ADR-0039](docs/adr/0039-desktop-mode-and-exit.md)).

### Performance (measured on one Windows 11 machine, 1920×1080 @ 125%)

| Metric | Budget | Measured |
| --- | --- | --- |
| Resting memory / CPU | `<= 120 MB` (`< 150` max) · `<= 1%` CPU | `85.7 MB` (`90.6` max) · `0.32%` CPU |
| Interacting memory (collapsed) | `<= 250 MB` (`<= 260` max) | `241.6 MB` (`251.3` max) |
| Interacting memory (island open) | `<= 265 MB` (`<= 280` max) | `249.9–255.2 MB` (`259.9` max) |
| Frame p95 / Cold start | `<= 18.33 ms` · `< 1.5 s` | `16.80 ms` · `729 ms` first frame |

### What goes online (no telemetry, no crash upload)

| Host | Purpose | When contacted |
| --- | --- | --- |
| `github.com`, `*.githubusercontent.com` | Update checks and signed downloads | Daily when enabled, or on "Check now" |
| `accounts.google.com`, `oauth2.googleapis.com`, `www.googleapis.com` | Google Calendar and Tasks | Only after you save your own Google client |
| `console.cloud.google.com` | Opens setup guide pages in your browser | Only when you click a guide button |
| Calendar feed hosts you add | Read-only HTTPS iCal links (up to 5) | Only if you add a feed (every 15 min) |
| `lrclib.net` | Synced lyrics (title, artist, album, length) | Only if you turn on **Settings > Synced lyrics** (off by default; memory-only) |

### Security

- **Least-privilege windows:** `main`, `island`, and `dock` have separate Tauri capabilities plus Rust window-label guards.
- **No baked-in credentials:** releases ship with no Google client (enforced by CI binary scan).
- **OS credential store only:** secrets and feed URLs live exclusively in Windows Credential Manager or Linux Secret Service (`OrbitOS:*`).
- **Local-only data and redacted logs:** notes, tasks, and caches stay in local SQLite (`%APPDATA%\app.orbitos.shell`); titles, tokens, URLs, and lyrics are never logged.
- **Unsigned installer, signed updates:** verify `SHA256SUMS.txt` before running setup; in-app updates verify a built-in minisign key.

## Install

Requires Windows 10 1809+ / Windows 11 (64-bit) and WebView2 Runtime 110+ (installed automatically if missing).

- **Releases (recommended):** Download `Orbit-OS_<version>_x64-setup.exe` and `SHA256SUMS.txt` from [GitHub Releases](https://github.com/ozanggnr/orbit-os/releases), check `Get-FileHash`, and run the per-user installer (no admin prompt; SmartScreen warns until code-signed — choose **More info → Run anyway** after verifying the hash).
- **One-click helper:** Run [`Install-OrbitOS.cmd`](Install-OrbitOS.cmd) to fetch the latest release over TLS 1.2+, verify `SHA256SUMS.txt` (refuses on mismatch), confirm `Y/N`, and launch interactive setup (also unsigned; SmartScreen may warn from a ZIP).
- **First run and undo:** Nothing changes until you pick **Use Orbit as my desktop** or **Keep Windows as it is**. Undo any time via Settings, `Ctrl+Alt+Shift+Q`, `Ctrl+Alt+Shift+Esc`, or **Settings > Apps** uninstall.
- **Linux (experimental):** AppImage and `.deb` packages are on Releases; see [docs/LINUX.md](docs/LINUX.md).

## Connect Google (optional)

Orbit OS works with no account. To connect Google Calendar and Tasks, create your own Desktop app OAuth client via [docs/GOOGLE-SETUP.md](docs/GOOGLE-SETUP.md) (read-only by default; opt-in task editing), or paste up to five private HTTPS iCal links in **Settings > Connections**.

## Technologies

| Layer | Technology | Role |
| --- | --- | --- |
| Desktop core | Tauri 2 + Rust | Windows, hotkeys, taskbar, SQLite, OS keychain, providers, IPC |
| UI | React 19 + TypeScript + Vite | Main, island, and dock surfaces; typed tokens and CSS Modules |
| Orbit canvas | PixiJS 8 | GPU-rendered rings, planets, interactive galaxy background |
| State & motion | Zustand + Framer Motion | UI cache over SQLite; reduced-motion-aware chrome transitions |
| Storage | SQLite (`rusqlite`) | Local settings, pins, notes, tasks, reminders, provider caches |
| Testing & CI | Vitest + Playwright + GitHub Actions | Unit/property tests, headless e2e/a11y/text-fit, release builds |
| Packaging | NSIS | Per-user Windows installer, autostart consent, uninstall cleanup |

## Docs, license and credits

[CONTRIBUTING.md](CONTRIBUTING.md) (build & tests) · [SECURITY.md](SECURITY.md) · [CHANGELOG.md](CHANGELOG.md) · [docs/adr/README.md](docs/adr/README.md) · [docs/CODEMAP.md](docs/CODEMAP.md)

MIT — see [LICENSE](LICENSE). Bundled fonts: Inter and JetBrains Mono (`@fontsource-variable`, SIL OFL 1.1). Dependency notices: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
