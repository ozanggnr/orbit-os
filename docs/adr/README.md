# Architecture Decision Records

One record per decision. Copy `template.md` for a new one, and use the next free number. Never rewrite an accepted record: add a new one and mark the old one as superseded.

| ADR | Decision | Title | Status | Date |
|---|---|---|---|---|
| [0001](0001-desktop-embedding.md) | D1 | Bottom-most window by default, WorkerW opt-in | accepted after the M6 spike | 2026-12-16 |
| [0002](0002-rusqlite-in-rust-core.md) | D2 | SQLite through rusqlite in the Rust core | accepted | 2026-12-15 |
| [0003](0003-pixijs-renderer.md) | D3 | PixiJS v8 as the orbit renderer | accepted | 2026-12-15 |
| [0004](0004-framer-motion-scope.md) | D4 | Framer Motion for UI chrome only | accepted | 2026-12-15 |
| [0005](0005-zustand-as-cache.md) | D5 | SQLite is the source of truth, Zustand is a cache | accepted | 2026-12-15 |
| [0006](0006-css-tokens-and-modules.md) | D6 | Typed tokens and CSS Modules instead of Tailwind | accepted | 2026-12-15 |
| [0007](0007-secrets-and-oauth.md) | D7 | OS keychain, PKCE loopback OAuth, calendar first | accepted | 2026-12-15 |
| [0008](0008-keep-explorer.md) | D8 | Do not replace explorer.exe | accepted | 2026-12-15 |
| [0009](0009-memory-budget.md) | D9 | Memory budget of 200MB over the process tree | superseded by ADR-0017 | 2026-12-15 |
| [0010](0010-repo-layout.md) | D10 | v1 in legacy/v1, v2 at the repo root | accepted | 2026-12-15 |
| [0011](0011-toolchain.md) | D11 | Owner-installed toolchain with a fail-fast check | accepted | 2026-12-15 |
| [0012](0012-single-instance.md) | M6 | One running copy per user | accepted | 2026-12-16 |
| [0013](0013-logging-with-tracing.md) | M6 | Log with tracing to a daily file | accepted | 2026-12-16 |
| [0014](0014-safe-mode.md) | M6 | Safe mode, and autostart after its gate | accepted | 2026-12-16 |
| [0015](0015-launching-programs.md) | M7 | Launching programs | accepted | 2026-12-16 |
| [0016](0016-provider-capabilities.md) | M7 | Providers reach the system only through Ctx | accepted | 2026-12-16 |
| [0017](0017-memory-metric.md) | D9 | Memory is measured as private working set | accepted | 2026-12-16 |
| [0018](0018-platform-scope.md) | M8 | Platform scope is Windows and Linux (macOS dropped) | accepted | 2026-12-17 |
| [0019](0019-unified-layout.md) | M8b-1 | Unified orbital layout without modes | accepted | 2026-12-17 |
| [0020](0020-working-memory-budget.md) | M8b-2 | Working memory budget of 250 MB with panels open (pending M10) | proposed (pending M10) | 2026-12-17 |
| [0022](0022-apps-only-orbit.md) | UI-1 | Apps-only orbital rings, favorites, and auto-add | accepted | 2026-12-19 |
| [0023](0023-interactive-galaxy.md) | UI-1 | Interactive procedural galaxy background and rendering budgets | accepted | 2026-12-19 |
| [0024](0024-island-dock-window-architecture.md) | UI-2 | Island and dock window architecture (Option A: two small topmost WebView2 windows) | accepted | 2026-12-20 |
| [0025](0025-island-tabs-notes-todos-focus.md) | UI-3 | Top island lean tabs, notes/todos storage, and focus/keyboard model | accepted | 2026-12-20 |
| [0026](0026-bottom-dock-windows-opaque-ids.md) | UI-4 | Bottom dock, running-window enumeration, opaque IDs, and island memory trim | accepted | 2026-12-20 |
| [0027](0027-google-oauth-calendar-tasks.md) | M9 | Google OAuth (PKCE loopback), Calendar & Tasks (read-only) | accepted | 2026-12-22 |
| [0028](0028-visual-system-v2.md) | UI-5 | Visual system v2 ("Star chart"), ring-marker perf fix, and memory reference | accepted | 2026-12-21 |
| [0029](0029-text-fit-rules-and-center-redesign.md) | UI-6 | Text-fit rules, minimum viewport 1024x640, and center redesign (Option 2) | accepted | 2026-12-22 |
| [0030](0030-memory-and-cpu-regression.md) | M10a | Memory and resting CPU regression: main-window trim, minute clock, committed measurement harness and gate semantics | accepted | 2026-12-22 |
| [0031](0031-robustness-watchdog-migration-edge-cases.md) | M10c-1 | Robustness: window watchdog, migration safety, edge-case policy | accepted | 2026-12-23 |
| [0032](0032-accessibility.md) | M10c-2 | Accessibility: keyboard model, semantics, forced colors on the canvas, motion, zoom, regression guard | accepted | 2026-12-23 |
| [0033](0033-windows-distribution.md) | M11 | Windows distribution: installer, updater, autostart consent, release pipeline | accepted | 2026-12-23 |
| [0034](0034-linux-support.md) | M12a | Linux support: platform boundary, X11 baseline, XWayland default, CLI commands instead of global shortcuts, Secret Service only | accepted | 2026-12-24 |
| [0035](0035-island-feature-tabs.md) | UI-3b | Island feature tabs: power actions, media sessions, widgets and the active-app pill | accepted | 2026-12-24 |
| [0036](0036-connections.md) | UI-7a | Connections: bring-your-own Google client, calendar feeds, release without credentials | accepted | 2026-12-25 |
| [0037](0037-month-calendar-and-task-writing.md) | UI-7b | Month calendar, local and Google tasks, opt-in Google Tasks writing | accepted | 2026-12-25 |
| [0038](0038-app-imagery-and-local-reminders.md) | UI-8a | App imagery fallback and local reminders | accepted | 2026-12-25 |
| [0039](0039-desktop-mode-and-exit.md) | UI-8b | Desktop mode: soft shell takeover, taskbar auto-hide, exit and recovery | accepted | 2026-12-26 |
| [0040](0040-opt-in-synced-lyrics-via-lrclib.md) | UI-8c | Opt-in synced lyrics via LRCLIB: new host, untrusted parsing, listening-data disclosure, copyright posture | accepted | 2026-12-26 |
