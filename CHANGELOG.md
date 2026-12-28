# Changelog

All notable changes to Orbit OS are written here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the version numbers follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Fixed (UI-9a — shell fixes found while testing the installed build)

- **Right-click menu:** the webview's own context menu (with "copy image" and "save image as") is switched off in every window of a release build, in Rust at window creation and again with a document-level guard. Orbit now has its own small menu: a planet offers its actions, Edit, favorite, Pin or Unpin and Remove from Orbit; empty orbit space offers Add app and Settings. Nothing is copied.
- **Windows taskbar in desktop mode:** besides auto-hide, Orbit now hides the taskbar windows of every monitor and hides them again within 200 ms if Explorer reveals one at the screen edge. The Explorer-restart re-apply, the marker file, panic restore, `--restore-taskbar`, safe mode and window mode keep their guarantees; the marker is now written in every case, and restoring shows the windows before the user's auto-hide setting is put back. The settings switch reads "Hide the Windows taskbar" and is shown only in desktop mode.
- **Dock position:** with the taskbar hidden the dock sits flush at the bottom with its small margin instead of one taskbar height above it; with the taskbar visible it follows the real work area.
- **App discovery:** programs that have no Start Menu shortcut (for example a per-user install) are now found through the registered application paths, the uninstall entries and the per-user programs folder. Shortcuts are resolved to their targets so one program is listed once, uninstallers, updaters, helpers, help and readme links are skipped, and a program is started without arguments.

### Changed (PUB-2 — public release preparation)

- **Public README and curated screenshots:** rewrote `README.md` (concise, honest architecture, measured budgets, privacy & outbound host table, security posture, install paths, build guide) and generated 10 deterministic 2× fictional `.webp` screenshots into `docs/screenshots/` (`0.68 MB` total) via `pnpm docs:screenshots` (`scripts/docs-screenshots.mjs`).
- **Windows installer helper (`Install-OrbitOS.cmd`):** downloads the latest GitHub release over TLS 1.2+, verifies the published `SHA256SUMS.txt` checksum, displays version and signature status, prompts `Y/N`, runs the interactive setup (never `/S`), and cleans up temporary files; `.github/workflows/release.yml` now uploads `SHA256SUMS.txt` alongside `SHA256SUMS`.
- **Public documentation hygiene:** neutralized internal workflow references across ADRs (`0020`, `0033`–`0040`, `docs/adr/README.md`), `SECURITY.md`, `docs/design/linux-m12b-checklist.md`, and `docs/review/security-review-1.md`; documented `windowMode: "desktop-workerw"` as unsupported in ADR-0039 and `README.md`; tightened `.gitignore` for archives, signatures, local SQLite databases, `scratch/`, `.agents/`, and `SHA256SUMS*`.

### Fixed (FIX-2)

- **Safe memory reductions (no visual loss):** reduced the procedural galaxy nebula/dust backing textures from `1024×576` to `768×432` and reused a single `48×48` scratch canvas in `AppImage` classification with temp-canvas zeroing after PNG export, bringing interacting-collapsed release memory from 252.2 / 260.2 MB down to 242.2 / 248.0 MB (median / max) and held-open Calendar (60 events) from 251.2 / 256.4 MB down to 245.0 / 248.3 MB while keeping `MAX_RESOLUTION = 1.5` and smooth ring labels.
- **Second-launch raise in Floating mode:** launching a second instance while the Floating window was already in `Overlay` (e.g., behind another app or minimized) now re-applies window placement, refreshes the raise grace timer, and uses `SW_RESTORE` when iconic so the existing window reliably comes to the front without affecting Desktop-mode `Resting`.
- **Floating minimize stability:** minimizing the Floating window no longer triggers an unintended `win32::show` un-minimize on the `Overlay -> Resting` focus-loss transition, allowing the window to stay minimized in the `Hidden` tier.
- **Measurement and real-desktop shell harnesses:** `scripts/measure-release.ps1` now filters recycled Windows PIDs by `CreationDate`, checks process-tree bounds, and ships a `-SelfTest` mode; `scripts/measure-release.mjs` adds `--events <N>` and discards invalid oversized trees; `scripts/e2e-shell.mjs` and `scripts/lib/desktop-app.mjs` now reset the pointer off the island pill, authorize foreground activation before synthetic hotkey presses, track M10c watchdog restarts cleanly, and validate ADR-0031 database auto-recovery.

### Fixed (FIX-1)

- **Dock and DOM app icons:** composed app pictures now use `data:image/png;base64,...` URLs (permitted by the strict `img-src 'self' data:` CSP without loosening CSP) instead of `blob:` URLs, fixing broken-image placeholders on the bottom dock in release builds. `DockApp` and `DockCard` now render through the shared `AppImage` component with an `onError` generated-planet fallback.
- **Post-onboarding Desktop mode & auxiliary window themes:** choosing "Use Orbit as my desktop" on first run now drops immediately from `Floating` (`Overlay`) to `DesktopBottom` (`Resting`, bottom-most, non-activating) and applies taskbar auto-hide without needing a restart; the island and dock now use the shared reactive `useAppearance` hook so theme and motion stay in sync with the main window.
- **First-run consent layout:** Step 1 ("Use Orbit as your desktop?") now uses a compact scrollable body with a pinned bottom action bar so both buttons stay inside the viewport and focusable at 1024×640 and 1280×800 across 100–200% zoom.
- **Order-independent CLI flags:** `--restore-taskbar`, `--cleanup`, `--quit`, `--toggle-overlay`, `--toggle-island`, `--safe`, `--data-dir` and `--window-mode` now work in any argument order, with unknown flags rejected by a short message that never echoes paths.
- **Calendar six-week month fit & Desktop-mode taskbar safe inset:** all six week rows now fit inside the 256 DIP expanded island with zero clipping at 100–200% zoom (keeping 24 px targets and the 11 px font floor); bottom-edge orbit controls lift by a 48 DIP token inset when Desktop mode auto-hides the taskbar.
- **Real-binary shell test harness:** `scripts/lib/desktop-app.mjs` now selects the main webview and non-topmost main window deterministically instead of `pages()[0]`.

### Added (synced lyrics)

- **Synced lyrics on the island Music tab** (off by default): the current line is highlighted, the lines around it are dimmed, and it follows the song, including pause, seek and speed changes. Lyrics come from LRCLIB (`lrclib.net`). Turning it on in Settings > Synced lyrics first shows what is sent (song title, artist, album and length; lrclib.net sees your IP address). One request per song, nothing stored on disk, nothing logged.
- Lyrics without timing show as a small scrollable list with a note. Other states say "No lyrics found", "Instrumental" or "Lyrics unavailable offline". Hide the lyrics, shift their timing with + and - (also in Settings, -2 s to +2 s), or clear the in-memory cache.
- The Music tab now reads album, length, position and playback speed from the system media session.

### Added (desktop mode, taskbar auto-hide, exit)

- **Desktop mode:** Orbit can be your desktop: full screen on the main monitor, no title bar, below your other windows, never minimised, and Alt+F4 is ignored. Window mode is a normal window. Settings has a Desktop mode switch that applies at once. Safe mode and development builds always use a normal window.
- **Hide the Windows taskbar while Orbit runs** (Settings, off unless you choose it). Orbit turns the taskbar auto-hide on only after its first healthy frame and puts it back on Exit, in Window mode, in safe mode, on uninstall and at the next start after a crash. `orbit-os.exe --restore-taskbar` does the same by hand.
- **Exit Orbit OS:** a two-step button in Settings and the island Quick Controls, the hotkey Ctrl+Alt+Shift+Q, and `orbit-os.exe --quit`.
- **First run:** one new question, "Use Orbit as your desktop?", with two switches and two buttons; nothing changes before you press one.
- **Installer:** "Start Orbit OS when I sign in" on the finish page is ticked by default; silent installs never turn it on.

### Added (app images, reminders)

- **App images:** every app picture is checked from its pixels; a dark or light icon gets a backing disc so it stays
  readable, and an app with no usable icon gets a generated planet. Settings > Appearance > App images: Auto, Always
  icons, Always planets. The orbit, the dock, the active-app pill and the app pickers use the same code.
- **Task reminders:** the Tasks tab is simpler (one input, a reminder chip, a list). Tasks on this PC can remind you:
  In 10 minutes, In 1 hour, This evening, Tomorrow morning, or a date and time. A Windows notification appears, and the
  island shows **Due now** with Done and Snooze 10 min even when notifications are hidden. Reminders missed while the app
  was closed or the PC slept are reported once.
- Calendar cells show a dot for events and a ring for tasks due, never a number.

### Changed

- App icons are no longer tinted with the text colour, and ring names move smoothly instead of jumping.
- Task due dates are no longer set from the Tasks tab (existing dates are kept and shown).

### Added (open-source preparation)

- `CONTRIBUTING.md`, issue and pull request templates, Dependabot configuration, `.env.example`, `.editorconfig` and
  `.gitattributes`, a full `.gitignore`, and a README for developers with curated screenshots in `docs/screenshots/`.
- `pnpm dev` runs the UI in a plain browser with sample data (never part of a release build).

### Added (month calendar and Tasks)

- **Calendar tab** (was Agenda): a month grid with event and due-task dots, the selected day's events and tasks beside
  it, keyboard navigation, optional week numbers, and a clear note when an event's time zone is a guess.
- **Tasks tab** (was Todo): local tasks with optional due dates, plus your Google Tasks lists. Add, edit, complete,
  delete (undo for five seconds). Google writing is off until you turn on **Allow editing tasks** in Settings >
  Connections; Orbit OS then asks Google for the extra permission and never changes anything else.

### Fixed

- Calendar events in Windows time zones (for example from Outlook), all-day events that span several days, and
  recurring events across daylight saving changes now land on the right day and time. Zone rules are evaluated for the
  year of each event, not the current year. On Linux, times without a zone mean your computer's own zone (read from
  `TZ` or `/etc/localtime`). Zones that a feed does not describe and the system does not know are shown as a guess.

### Added

- **Connections** in Settings (replaces Accounts). Orbit OS works with no Google account and no calendar. You can add
  your own Google client (a numbered setup guide with buttons for each Google Console page; `docs/GOOGLE-SETUP.md`)
  and up to five calendar links (iCal/ICS, https, read-only). Recurring events, exceptions, moved instances, time
  zones and all-day events are read; duplicates with Google are merged. Calendar links refresh when added, at start if
  stale, every 15 minutes while running and after wake, with a back-off after failures, and not at all when none is
  added. The first-run setup has an optional, skippable calendar step. **Remove all connections** deletes the saved
  client, every link and every `OrbitOS:` credential entry.

### Changed

- Releases no longer contain a Google client id or secret. If you connected Google before, sign in again after saving
  your own client; the old sign-in belongs to the old client. The release workflow checks the built program for
  Google credentials and no longer needs Google secrets.

### Added (earlier in this release)

- A first Linux port (experimental): AppImage and `.deb`, apps from `.desktop` files, Google sign-in through the Secret
  Service only, start at sign-in, and the key commands `--toggle-overlay`, `--toggle-island` and `--safe` (also on
  Windows). The island and dock windows now work on X11 (above other windows, off the taskbar, click-through, a strut in
  "always" mode, the live window list, logind lock and sleep, screen changes), checked on a virtual X server with a real
  window manager. See `docs/LINUX.md`.
- `ORBIT_UPDATE_CHECK=off` stops the automatic update check.
- Three new island tabs on Windows. **Controls**: volume and mute, lock, sleep, sign out, restart and shut down (the last
  three ask first), and shortcuts to a few system tools. **Music**: what the system is playing, with play, pause,
  next and previous, and a picker when several players run. **Widgets**: up to four world clocks, CPU, memory, free
  disk space, uptime and the battery. Each tab can be shown or hidden in Settings, under Island.
- An option to show the app you are using in the island pill (icon and name, never the window title). Off by default.

## [0.1.0] - 2026-12-23

First public build for Windows.

### Added

- An orbital launcher for your apps, projects and day: an orbit on the desktop, a top island with Workbench,
  Agenda, Search, Notes and Todo tabs, a bottom dock for pinned and running windows, a command palette, and a
  two-column Settings page.
- Read-only Google Calendar and Google Tasks (optional). Sign-in uses the desktop PKCE flow in your browser; the
  refresh token stays in Windows Credential Manager and nothing is written to disk in plain text.
- Safe mode (hold Shift at start, press Ctrl+Alt+Shift+Esc, or start with `--safe`) and a window watchdog that
  recovers from a crashed webview.
- Accessibility: full keyboard use of the overlay, screen reader names and live regions, forced colors, reduced
  motion and zoom up to 200 percent.
- A per-user installer (no administrator rights) with Start menu shortcut and a normal uninstall entry. The
  installer's box "Start Orbit OS when I sign in" is off unless you tick it, and a silent install never turns it on.
- Updates from GitHub Releases: a check about once a day (can be turned off, or run with "Check now"), a download
  that is verified against a signing key built into the app, and a "Restart to update" button. Nothing is
  installed without your click, and older versions are never offered.
- An update health trial: a new version that fails to start twice in a row is stopped and you are pointed to the
  previous release.
- `orbit-os.exe --cleanup` removes the sign-in entry and the saved Google token. The uninstaller runs it, and asks
  separately, unchecked by default, whether to delete your data.

### Security

- The installer is not signed with a Windows code-signing certificate yet, so Windows SmartScreen may warn on
  first run. Each release lists a SHA-256 checksum, and updates are verified with their own signature.
