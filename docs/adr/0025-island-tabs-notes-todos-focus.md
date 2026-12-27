# ADR-0025: Top Island Lean Tabs, Notes/Todos Storage, and Focus/Keyboard Model

- **Status:** accepted
- **Date:** 2026-12-20
- **Milestone:** UI-3 (Top Island, lean tab cut)
- **Related:** ADR-0018 (Windows + Linux scope), ADR-0020 (250 MB working memory budget), ADR-0022 (apps-only orbit), ADR-0024 (Option A topmost island window)

## Context

With Option A selected in ADR-0024, UI-3 replaces the old desktop side panels (`AgendaPanel`, `WorkbenchPanel`, and the `panels` setting) with the real topmost island (`?surface=island`). The island must remain non-activating and click-through at rest, never touch `explorer.exe` or the Windows taskbar, keep resting CPU at or below `1%` of one core, stay under `+25 MB` resting over the UI-2 baseline (`170 MB`) and under `250 MB` total after all tabs open, and keep its bundle lean (`<= 60 kB` gzip, zero PixiJS).

## Decision

### 1. Lean Tab Cut & Lazy Code-Splitting
Five tabs ship in UI-3 (Music, Quick Controls, and Widgets are deferred to UI-3b; bottom dock is deferred to UI-4):
1. **Workbench** — Git repositories (branch + dirty count), Claude Code sessions (titles and metadata only; zero message text), Folders, and Skills preview; activates via `planet_activate`.
2. **Agenda** — Today's and upcoming events from calendar data (`startsAt`/`endsAt` formatted in mono), plus a clear empty state noting Google Calendar connects in a later milestone (no OAuth in UI-3).
3. **Search** — Single search box querying all planets via `src/features/palette/fuzzy.ts` (`rankPlanets`), ArrowUp/ArrowDown + Enter activation, first `Esc` clears text, second `Esc` collapses.
4. **Notes** — Plain-text local scratchpad with debounced autosave (`450 ms`), first-line list titles, inline delete confirmation, and automatic deletion when emptied. Zero markdown or rich-text dependencies.
5. **Todo** — Local-first checklist sorted open-first (`done ASC, created_at DESC`), quick-add, toggle, delete, and `"Clear completed"`.

Each tab is loaded lazily via `React.lazy` in `src/features/island/IslandApp.tsx` and only mounted once the island expands for the first time; the collapsed pill renders only the locale-aware `HH:mm` clock (and date on hover) without querying any data providers.

### 2. SQLite Data Model (`src-tauri/migrations/0004_island.sql`)
- **`notes` table (STRICT):** `id TEXT PRIMARY KEY`, `body TEXT NOT NULL CHECK (length(body) <= 20000)`, `created_at INTEGER`, `updated_at INTEGER`. Enforced in Rust (`src-tauri/src/store/notes.rs`): max **200 notes**, max **20,000 characters** per body, empty/whitespace updates delete the note. Note bodies are never logged or sent to telemetry.
- **`todos` table (STRICT):** `id TEXT PRIMARY KEY`, `text TEXT NOT NULL CHECK (length(trim(text)) > 0 AND length(text) <= 200)`, `done INTEGER CHECK (done IN (0, 1))`, `created_at INTEGER`, `source TEXT DEFAULT 'local' CHECK (source IN ('local', 'google'))`. Enforced in Rust (`src-tauri/src/store/todos.rs`): max **500 items**, max **200 characters** per item, `source` defaults to `'local'` so Google Tasks can join in M9 without schema changes. Todo text is never logged.
- Real-time updates use dot-free events (`notes:changed`, `todos:changed`, `planets:changed`, `settings:changed`, `island:state`); the island webview never polls.

### 3. Focus Handling, Keyboard Model & Adaptive Polling
- **Non-activating default:** At rest and during hover expansion, the `island` HWND retains `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST`. Clicking non-input controls never steals focus from the user's active app.
- **Explicit input activation & focus return:** When the user clicks a text input (`island_focus_input`) or presses the global `islandHotkey` (default `Ctrl+Alt+Shift+I`, managed through `shell/hotkeys.rs` with conflict reporting), Rust captures the external foreground HWND (`capture_external_foreground`), temporarily removes `WS_EX_NOACTIVATE` + `WS_EX_TRANSPARENT`, focuses the island, and suppresses hover-out collapse while typing. On `Esc`, collapse button, or second hotkey press (`island_collapse`), Rust restores `WS_EX_NOACTIVATE` and calls `SetForegroundWindow` on the previously focused external app.
- **Keyboard & wheel tablist:** `role="tablist"` with roving `tabIndex`, `ArrowLeft`/`ArrowRight`/`Home`/`End`, click, horizontal wheel / touchpad swipe (`deltaX`), and vertical wheel over the `40` DIP tab bar. The active `4×4` indicator dot animates with a stretch transition using motion tokens (disabled under `data-motion="reduced"` / `prefers-reduced-motion`).
- **Adaptive Rust cursor poll:** Pure `next_poll_ms` runs at `250 ms` (4 Hz) when the pointer is below the top `320` DIP approach band at rest, stepping up to `50 ms` (20 Hz) only while approaching the top band or while expanded, toggling `WS_EX_TRANSPARENT` directly in `island_win.rs` (Linux compiles cleanly with stubs in `island_linux.rs`).

### 4. Least-Privilege Capabilities & Settings Changes
- **`src-tauri/capabilities/default.json`** (main window) is **unchanged** (28 commands).
- **`src-tauri/capabilities/island.json`** (`windows: ["island"]`) grants only `core:event:allow-listen`, `core:event:allow-unlisten`, and 15 commands: `planets_list`, `planet_activate`, `settings_get`, `island_expand`, `island_collapse`, `island_focus_input`, `notes_list`, `notes_create`, `notes_update`, `notes_delete`, `todos_list`, `todos_create`, `todos_toggle`, `todos_delete`, `todos_clear_completed`.
- **Settings:** `islandEnabled` defaults to `true` on Windows (`cfg!(windows)`) for new and existing installs (false on Linux); `islandHotkey` defaults to `Ctrl+Alt+Shift+I`; `islandTabs` configures visible tabs and order (1–5 unique tabs). Old side panels (`AgendaPanel`, `WorkbenchPanel`) and `panels` are removed, with `"panels"` added to `LEGACY_KEYS` so existing databases ignore it silently. `TopStatusStrip` remains solely as a fallback when `!islandEnabled` or in safe mode.

## Measurements (Step 4)

Release binary (`orbit-os.exe`), fresh `--data-dir`, `1920×1080` @ `125%` DPI, 12 real favorite apps, 60 s settle, 3 samples per state (medians reported):

| State | Tree Private WS (MB) | `gpu-process` (MB) | `renderer` sum (MB) | `browser` / `app` / other (MB) | Total CPU (% of 1 core) | Rust poll CPU (`app`, % of 1 core) | Budget Check |
|---|---:|---:|---:|---:|---:|---:|---|
| UI-2 Baseline (main only) | 170.0 | 100.6 | 27.2 | 23.6 / 8.1 / 10.5 | 0.60% | — | Baseline |
| **Island-only resting** | **194.7** (+24.7) | 102.9 | 47.9 | 24.8 / 8.5 / 10.6 | **0.61%** | **0.61%** | **PASS** (`<= +25 MB`, `<= 1%` CPU) |
| **Island-only expanded** | **213.0** | 112.5 | 55.3 | 26.2 / 8.4 / 10.6 | 0.88% | 0.59% | **PASS** (`< 250 MB`) |
| **All 5 tabs opened — resting** | **236.8** | 129.3 | 62.1 | 25.3 / 8.9 / 11.2 | **0.45%** | **0.45%** | **PASS** (`< 250 MB`, `<= 1%` CPU) |
| **All 5 tabs opened — expanded** | **244.8** | 135.8 | 63.4 | 25.4 / 8.8 / 11.4 | 0.58% | 0.29% | **PASS** (`< 250 MB`) |

- **Expansion animation frame time (Chromium rAF, 20 frames):** `p50 16.70 ms`, `p95 16.80 ms`, `max 16.80 ms` (solid 60 fps).
- **Bundle size:** `island-*.js` dropped from `12.00 kB` (`4.47 kB` gzip) to **`11.13 kB` (`3.88 kB` gzip)** + `island-*.css` `4.88 kB` (`1.19 kB` gzip), plus lazy tab chunks totaling **`~18.7 kB` gzip** across the entire island + shared IPC client + all 5 tabs (`<< 60 kB` gzip target, zero PixiJS).

## Consequences

- Every memory, CPU, frame-time, bundle-size, and accessibility guardrail passes without simplifying features or modifying ADR-0020.
- After opening all 5 tabs, expanded memory sits at `244.8 MB` (`5.2 MB` below ADR-0020's `250 MB` working budget), reinforcing that UI-3b tabs and UI-4 dock should continue lazy code-splitting and evaluate unloading inactive WebView2 surfaces if future tabs push past `250 MB`.
