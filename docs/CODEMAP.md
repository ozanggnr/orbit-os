# Code map

Find the file to open for a change. Paths are relative to the repo root. `pnpm check:codemap` fails when a path in a backtick span below no longer exists, so keep this file in step with moves and renames.

"Runs where" names the process or window: **main** is the orbit WebView, **island** and **dock** are the auxiliary WebViews, **core** is the Rust process, **node** is a script, **CI** is the build.

| If you want to change... | Start here | Runs where |
|---|---|---|
| Planet drawing and hit areas | `src/renderer/layers/planets.ts`, `src/renderer/layers/planetMetrics.ts` | main |
| Rings and ring names | `src/renderer/layers/rings.ts`, `src/renderer/layers/ringNameLayout.ts` | main |
| Background and galaxy | `src/renderer/layers/background.ts`, `src/renderer/galaxy/sim.ts` | main |
| Hub in the centre | `src/renderer/layers/hub.ts`, `src/features/orbit/HubOverlay.tsx` | main |
| Orbit motion, slots, focus | `src/engine/orbit.ts`, `src/engine/layout.ts`, `src/engine/focus.ts` | main (pure TS) |
| Which planets land on which ring | `src/layout/unified.ts` | main |
| Frame tiers and the ticker | `src/engine/tiers.ts`, `src/renderer/ticker.ts` | main |
| Favorites labels | `src/features/orbit/FavoriteLabels.tsx`, `src/features/orbit/labelLayout.ts` | main |
| Planet and empty-space right-click menus (rows, guard against the native menu) | `src/features/orbit/OrbitActionMenu.tsx`, `src/features/orbit/OrbitEmptyMenu.tsx`, `src/features/orbit/orbitContextMenu.ts`, `src/ui/contextMenuGuard.ts` | main |
| Orbit wiring (scene, renderer, input) | `src/features/orbit/useOrbitRuntime.ts`, `src/features/orbit/OrbitController.ts` | main |
| Command palette | `src/features/palette/PaletteView.tsx` | main |
| Island tabs (agenda, notes, todos, search) | `src/features/island/tabs/` | island |
| Island Controls tab: volume, power confirm, launchers | `src/features/island/tabs/ControlsTab.tsx`, `src/features/island/tabs/controlsModel.ts` | island |
| Controls backend: power gate and volume | `src-tauri/src/controls/mod.rs`, `src-tauri/src/controls/gate.rs`, `src-tauri/src/platform/windows/controls.rs` | core |
| Synced lyrics (opt-in, LRCLIB): fetch, parse, cache, rate limits | `src-tauri/src/lyrics/mod.rs`, `src-tauri/src/lyrics/client.rs`, `src-tauri/src/lyrics/lrc.rs`, `src-tauri/src/lyrics/transport.rs`, `src-tauri/src/ipc/lyrics_commands.rs` | core |
| Lyrics on the Music tab: three-line view, state messages, timing | `src/features/island/tabs/LyricsPanel.tsx`, `src/features/island/tabs/useLyrics.ts`, `src/features/island/tabs/lyricsModel.ts`, `src/engine/lyricsSync.ts` | island |
| Synced lyrics switch, opt-in dialog, timing, clear cache (Settings) | `src/features/settings/LyricsSection.tsx` | main |
| Island Music tab and the media sessions behind it | `src/features/island/tabs/MusicTab.tsx`, `src-tauri/src/media/mod.rs`, `src-tauri/src/platform/windows/media.rs` | island, core |
| Island Widgets tab: world clocks, CPU, memory, disk, battery | `src/features/island/tabs/WidgetsTab.tsx`, `src/features/island/tabs/widgetsModel.ts`, `src-tauri/src/widgets/mod.rs`, `src-tauri/src/platform/windows/stats.rs` | island, core |
| Active app in the island pill (opt-in) | `src/features/island/ActiveAppChip.tsx`, `src-tauri/src/activeapp/mod.rs`, `src-tauri/src/shell/dock_active_app.rs` | island, core |
| Island expand and collapse | `src/features/island/islandMachine.ts`, `src-tauri/src/shell/island.rs` | island, core |
| Island window geometry and hover zone | `src-tauri/src/shell/island_logic.rs`, `src-tauri/src/shell/island_win.rs` | core |
| Dock UI | `src/features/dock/DockApp.tsx`, `src/features/dock/DockCard.tsx` | dock |
| Dock window, windows list, hover zone | `src-tauri/src/shell/dock.rs`, `src-tauri/src/shell/dock_logic.rs`, `src-tauri/src/shell/dock_win.rs` | core |
| Window modes (Resting, Overlay) and pointer | `src-tauri/src/shell/controller.rs`, `src-tauri/src/shell/win32.rs` | core |
| Memory trim of the main window | `src-tauri/src/shell/resting_trim.rs` | core |
| Global hotkeys | `src-tauri/src/shell/hotkeys.rs`, `src/features/settings/HotkeyField.tsx` | core, main |
| Desktop mode rules (desktop or window, close and minimise per mode) | `src-tauri/src/shell/desktop_mode.rs`, `src-tauri/src/shell/mod.rs`, `src-tauri/src/shell/controller.rs`, `src/features/shell/safeInset.ts` | core, main |
| Taskbar auto-hide with guaranteed restore (guard, marker, retry; Windows API; service, panic hook, `--restore-taskbar`) | `src-tauri/src/shell/taskbar.rs`, `src-tauri/src/shell/taskbar_win.rs`, `src-tauri/src/shell/taskbar_service.rs` | core |
| Exit Orbit OS (token gate, exit order, hotkey, `--quit`) | `src-tauri/src/shell/exit.rs`, `src-tauri/src/ipc/exit_commands.rs`, `src/features/exit/ExitControl.tsx` | core, main, island |
| First-run "Use Orbit as your desktop?" | `src/features/onboarding/ConsentStep.tsx`, `src/features/onboarding/Onboarding.tsx` | main |
| Installer finish-page autostart box and uninstall cleanup | `src-tauri/windows/hooks.nsh`, `src-tauri/src/cleanup.rs` | installer, core |
| Safe mode and crash loops | `src-tauri/src/shell/safe_mode.rs`, `src/features/safe-mode/SafeMode.tsx` | core, main |
| Autostart | `src-tauri/src/shell/autostart.rs`, `src-tauri/src/shell/run_key.rs` | core |
| Uninstall cleanup (`--cleanup`) and installer marker | `src-tauri/src/cleanup.rs`, `src-tauri/src/installer.rs`, `src-tauri/windows/hooks.nsh` | core, installer |
| Minimum Windows and WebView2 | `src-tauri/src/requirements.rs`, `src-tauri/src/platform/windows/system.rs` | core |
| Updater rules (versions, hosts, signature) | `src-tauri/src/update/policy.rs`, `src-tauri/src/update/manifest.rs` | core |
| Update flow, health trial, update commands | `src-tauri/src/update/runtime.rs`, `src-tauri/src/update/health.rs`, `src-tauri/src/ipc/update_commands.rs` | core |
| Update UI | `src/features/settings/UpdatesSection.tsx`, `src/features/settings/updateCopy.ts`, `src/state/update.store.ts` | main |
| Installer and bundle metadata | `src-tauri/tauri.conf.json`, `src-tauri/windows/hooks.nsh` | CI |
| Release pipeline, installer helper and notes | `.github/workflows/release.yml`, `scripts/prepare-release.mjs`, `scripts/generate-notices.mjs`, `Install-OrbitOS.cmd`, `docs/RELEASING.md` | CI, scripts |
| Google OAuth (PKCE, loopback listener) | `src-tauri/src/google/callback.rs`, `src-tauri/src/google/pkce.rs`, `src-tauri/src/google/client.rs` | core |
| Google token manager and keychain | `src-tauri/src/google/token.rs`, `src-tauri/src/secrets.rs` | core |
| Google account UI | `src/features/settings/AccountsSection.tsx`, `src/features/google/copy.ts` | main |
| Connections page: Google client form and setup guide, calendar links, Remove all | `src/features/settings/GoogleClientPanel.tsx`, `src/features/settings/FeedsPanel.tsx`, `src/features/settings/RemoveAllConnections.tsx` | main |
| Island Calendar tab: month grid, day panel, month model (pure TS) | `src/features/calendar/CalendarTab.tsx`, `src/features/calendar/MonthGrid.tsx`, `src/features/calendar/DayPanel.tsx`, `src/features/calendar/monthModel.ts` | island |
| Island Tasks tab: one input, reminder chip, list, undo, Google source menu | `src/features/tasks/TasksTab.tsx`, `src/features/tasks/useTaskList.ts`, `src/features/tasks/taskBackends.ts`, `src/features/tasks/TaskRowItem.tsx`, `src/features/tasks/ReminderSelect.tsx` | island |
| Reminder presets, time checks, "due now" (pure) and the pill badge count | `src/features/tasks/reminderModel.ts`, `src/features/tasks/useDueReminders.ts` | island |
| Reminder scheduler (pure plan, one timer, missed summary) and toast | `src-tauri/src/reminders/plan.rs`, `src-tauri/src/reminders/service.rs`, `src-tauri/src/reminders/notifier.rs`, `src-tauri/src/platform/windows/toast.rs`, `src-tauri/migrations/0008_todo_reminders.sql` | core |
| App images: classify an icon, backing disc, generated planets, one `AppImage` for every surface | `src/shared/appImage/classify.ts`, `src/shared/appImage/planetArt.ts`, `src/shared/appImage/compose.ts`, `src/shared/appImage/AppImage.tsx` | all |
| Ring name motion (eased placement, hysteresis) | `src/renderer/layers/ringNameMotion.ts`, `src/renderer/layers/ringNameTracker.ts` | main |
| Google Tasks writing (scope upgrade, pinned endpoints, rate limit) and its commands | `src-tauri/src/google/tasks_write.rs`, `src-tauri/src/ipc/google_tasks_commands.rs` | core |
| First-run optional calendar step | `src/features/onboarding/CalendarStep.tsx` | main |
| Bring-your-own Google client (source, validation, fingerprint) and console page allowlist | `src-tauri/src/google/config.rs`, `src-tauri/src/google/console.rs` | core |
| Calendar feeds: address rules, resolve-once fetch, redirects | `src-tauri/src/feeds/url.rs`, `src-tauri/src/feeds/net.rs` | core |
| Calendar feeds: ICS parser, time zones, recurrence, expansion | `src-tauri/src/feeds/ics.rs`, `src-tauri/src/feeds/tz.rs`, `src-tauri/src/feeds/rrule.rs`, `src-tauri/src/feeds/expand.rs` | core |
| Calendar feeds: service (refresh, back-off, cache), errors, merge with Google | `src-tauri/src/feeds/service.rs`, `src-tauri/src/feeds/types.rs`, `src-tauri/src/google/feed_merge.rs` | core |
| Connection commands, credential list and sweep | `src-tauri/src/ipc/connections_commands.rs`, `src-tauri/src/secrets.rs`, `src-tauri/src/store/connections.rs`, `src-tauri/migrations/0006_connections.sql` | core |
| Release without Google credentials (binary scan) | `scripts/prepare-release.mjs`, `scripts/lib/release.mjs` | scripts |
| Connections design note and Google setup guide | `docs/design/connections.md`, `docs/GOOGLE-SETUP.md`, `docs/adr/0036-connections.md` | docs |
| Providers (trait, registry, apps, git, skills) | `src-tauri/src/providers/trait.rs`, `src-tauri/src/providers/registry.rs` | core |
| Provider context (HTTP, links, permissions) | `src-tauri/src/providers/ctx/mod.rs`, `src-tauri/src/providers/ctx/links.rs` | core |
| Add or change an IPC command | `src-tauri/src/ipc/commands.rs`, `src-tauri/src/ipc/mod.rs`, `src-tauri/build.rs` | core |
| Generated IPC types and client | `scripts/generate-ipc.mjs`, `src/ipc/generated.ts`, `src/ipc/client.ts` | node, main |
| Which window may call which command | `src-tauri/capabilities/default.json`, `src-tauri/capabilities/island.json`, `src-tauri/capabilities/dock.json` | core |
| Database schema and migrations | `src-tauri/migrations/`, `src-tauri/src/store/db.rs` | core |
| Settings (store, UI) | `src-tauri/src/store/settings.rs`, `src/state/settings.store.ts`, `src/features/settings/SettingsView.tsx` | core, main |
| Onboarding | `src/features/onboarding/Onboarding.tsx` | main |
| Colors and design tokens | `src/ui/tokens/colors.ts`, `src/ui/tokens/scale.ts`, `scripts/check-tokens.mjs` | main, CI |
| UI primitives (button, menu, dialog) | `src/ui/primitives/` | main, island, dock |
| Logging | `src-tauri/src/logging.rs` | core |
| Frame diagnostics (`ORBIT_DIAG`) | `src-tauri/src/ipc/diag_commands.rs`, `src/renderer/frameDiag.ts` | core, main |
| Memory and CPU measurement | `scripts/measure-release.mjs`, `scripts/measure-release.ps1`, `scripts/README.md` | node |
| Wake, frame tier and cold start measurement | `scripts/measure-wake.mjs`, `scripts/perf-orbit.mjs` | node |
| Watchdog check and per-process CPU sampling | `scripts/check-watchdog.mjs`, `scripts/sample-cpu.mjs`, `scripts/sample-cpu.ps1` | node |
| Accessibility guard (axe, Tab walk, keyboard paths, motion, zoom) | `tests/e2e/a11y.spec.ts`, `tests/e2e/support/a11yProbe.ts`, `tests/e2e/support/surfaces.ts` | node |
| Forced colors for the canvas | `src/renderer/forcedColors.ts` | main |
| Roving tabindex rules and toast timing | `src/ui/a11y/roving.ts`, `src/ui/a11y/toastTiming.ts`, `src/ui/a11y/focus.ts` | main, island, dock |
| Accessibility audit and screen-reader checklist | `docs/design/a11y-audit.md`, `docs/design/screen-reader-checklist.md` | docs |
| Playwright specs and the mock IPC | `tests/e2e/`, `tests/e2e/support/mockIpc.ts`, `playwright.config.ts` | node |
| Windows desktop tests (real windows) | `src-tauri/tests/windows_desktop.rs` | core |
| Window-label guard for IPC commands | `src-tauri/src/ipc/guard.rs` | core |
| Capability allowlist test | `tests/unit/capabilities.test.ts` | CI |
| Database open, backup, recovery | `src-tauri/src/store/open.rs` | core |
| WebView2 failure policy and wiring | `src-tauri/src/shell/watchdog.rs`, `src-tauri/src/shell/watchdog_runtime.rs` | core |
| Locked or sleeping session policy | `src-tauri/src/shell/session.rs` | core |
| Log file and rotation | `src-tauri/src/logging.rs` | core |
| Windows app discovery (Start Menu, apps folder, registered paths, uninstall entries, per-user programs) | `src-tauri/src/platform/windows/discovery.rs`, `src-tauri/src/platform/windows/system_sources.rs`, `src-tauri/src/platform/windows/registry.rs`, `src-tauri/src/platform/windows/apps.rs` | core |
| Linux apps, icons, links, terminal (`.desktop` parsing) | `src-tauri/src/platform/desktop_entry.rs`, `src-tauri/src/platform/linux/apps.rs`, `src-tauri/src/platform/linux/opener.rs`, `src-tauri/src/platform/linux/terminal.rs` | core |
| Linux display backend (XWayland default) and window | `src-tauri/src/platform/linux/backend.rs`, `src-tauri/src/shell/desktop_linux.rs` | core |
| Linux Secret Service tokens | `src-tauri/src/secrets_linux.rs` | core |
| Linux autostart file | `src-tauri/src/shell/xdg_autostart.rs` | core |
| CLI commands for a running instance (`--toggle-overlay`) | `src-tauri/src/shell/flags.rs`, `src-tauri/src/shell/controller.rs` | core |
| Linux notes, packaging smoke and WebKit specs | `docs/LINUX.md`, `docs/design/linux-m12b-checklist.md`, `scripts/linux-smoke.sh`, `tests/e2e/orbit-smoke.spec.ts` | docs, CI |
| Linux island and dock windows (hints, input shape, strut, geometry) | `src-tauri/src/shell/island_linux.rs`, `src-tauri/src/shell/dock_linux.rs`, `src-tauri/src/shell/x11/mod.rs` | core |
| Linux X11 window list, activate, close; root-window watcher | `src-tauri/src/shell/x11/clients.rs`, `src-tauri/src/shell/x11/watch.rs` | core |
| Linux process start time for window ids | `src-tauri/src/shell/proc_stat.rs` | core |
| Linux logind lock and sleep signals | `src-tauri/src/shell/logind.rs`, `src-tauri/src/shell/session.rs` | core |
| Linux tests with a real window manager, X11 probe | `src-tauri/src/shell/x11/wm_tests.rs`, `src-tauri/src/shell/x11/probe.rs`, `src-tauri/examples/x11_probe.rs`, `scripts/linux-x11-env.sh`, `scripts/linux-x11-suite.sh` | core, scripts |
| Position lookup of the orbit for end-to-end tests | `src/features/orbit/orbitDebug.ts` | e2e |
| CI | `.github/workflows/ci.yml` | CI |
| Decisions (ADR index) | `docs/adr/README.md` | docs |
| Contributor guide, issue and PR templates, Dependabot | `CONTRIBUTING.md`, `.github/ISSUE_TEMPLATE/bug_report.yml`, `.github/PULL_REQUEST_TEMPLATE.md`, `.github/dependabot.yml` | docs |
| Curated README screenshots and generator | `docs/screenshots/orbit-dark.webp`, `scripts/docs-screenshots.mjs` | docs, node |
| Dev-only sample backend for `pnpm dev` and the Playwright specs | `src/dev/mockBackend.ts`, `src/dev/devMock.ts`, `tests/e2e/support/mockIpc.ts` | tests |
| Linux zone files and POSIX rules for calendar times | `src-tauri/src/platform/linux/timezone.rs`, `src-tauri/src/feeds/tzif.rs` | feeds |
