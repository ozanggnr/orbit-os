# ADR-0026: Bottom Dock, Running-Window Enumeration, Opaque IDs, and Island Memory Trim

- **Status:** accepted
- **Date:** 2026-12-20
- **Milestone:** UI-4 (Bottom Dock + Step 0 Island Memory Trim)
- **Related:** ADR-0008 (keep explorer.exe), ADR-0018 (Windows + Linux scope), ADR-0020 (250 MB working memory budget), ADR-0024 (Option A two-window architecture), ADR-0025 (Top Island lean tabs)

## Context

With the Option A top island shipped in UI-3 (ADR-0025), opening all 5 island tabs once left the process tree at `236.8 MB` resting and `244.8 MB` expanded (`gpu-process 129.3–135.8 MB`), leaving too little headroom under ADR-0020's `250 MB` working budget to add the Option A bottom dock (`?surface=dock`). Before building the dock, UI-4 trimmed island idle memory (Step 0), then implemented the real bottom dock without ever modifying `explorer.exe`, the Windows taskbar, or installing low-level keyboard hooks.

## Decision

### 1. Step 0 Island Memory Trim
To reclaim idle memory without breaking hover responsiveness or hiding the visible clock pill:
1. **Idle repaint & GPU tile cleanup:** `useClockAndDate` avoids React re-renders unless the formatted `HH:mm` / date string changes; `.expandedCard` sets `visibility: hidden` when closed and unmounts completely (`!(visualState === 'collapsed' || isExpanded || contentAlive)`) after the collapse grace.
2. **Tab content & planet state unmount:** `IslandApp` drops `contentAlive` after `CONTENT_GRACE_MS` (`4 s`) collapsed, unmounting the active lazy tab, clearing its `planets` array, and unsubscribing `planets:changed` (while `NotesTab` flushes any pending debounced save on unmount).
3. **Visible low-memory target (`MemoryUsageTargetLevel::Low`):** WebView2's `ICoreWebView2_3::TrySuspend()` requires `ICoreWebView2Controller::SetIsVisible(FALSE)` first, which hides the visible clock pill. Instead, after `ISLAND_TRIM_AFTER_MS` (`15 s`) resting away from the top approach band, Rust calls `ICoreWebView2_19::SetMemoryUsageTargetLevel(LOW)`, keeping the clock pill visible at 0 ms resume penalty and returning to `NORMAL` immediately when the pointer enters the top `320` DIP band (before hover dwell finishes). `TrySuspend` remains active whenever the island or dock is hidden for fullscreen or safe mode.

### 2. Running-Window Enumeration & Privacy Model
- **Event-driven watcher (`SetWinEventHook`):** On Windows (`cfg(windows)` in `src-tauri/src/shell/dock_win.rs`; Linux no-op stubs in `dock_linux.rs`), a dedicated message-loop thread (`dock-winevents`) installs out-of-context hooks for `EVENT_SYSTEM_FOREGROUND`, `EVENT_OBJECT_CREATE`, `EVENT_OBJECT_DESTROY`, and `EVENT_OBJECT_NAMECHANGE` (filtered to `OBJID_WINDOW` / foreground), setting a lock-free `AtomicBool` debounced at `150 ms`. The watcher stops and unhooks cleanly whenever the dock is hidden (fullscreen), disabled, in safe mode, or exiting (`PostThreadMessageW(tid, WM_QUIT, ...)` + `UnhookWinEvent`). Compared to a 1 s timer poll, `SetWinEventHook` gives immediate active-app indicator updates while consuming `0.19%` of one core at rest and `1.29%` with 32+ windows updating titles every second.
- **Read-only window filtering:** `EnumWindows` keeps only visible top-level windows with no `GW_OWNER`, no `WS_EX_TOOLWINDOW`, `DWMWA_CLOAKED == 0`, non-empty title, `pid != own_pid`, and non-shell window classes. Running groups match to `apps`-provider planets to reuse icons; unmapped running apps extract icons through `IconStore` behind validated existing `.exe` paths (extract-only, never launchable via `AppCatalog::launch`).
- **Privacy & opaque snapshot IDs:** Window titles and process names are displayed in the dock UI only — never logged, never persisted, and never sent outside local IPC. Raw HWNDs and filesystem paths never cross to the page. `SnapshotRegistry` mints snapshot-scoped IDs (`win:<gen>-<idx>`) and opaque exe pin keys (`exe:<16-hex>`). At action time (`dock_focus_window`, `dock_close_window`, `dock_close_app`), Rust looks up the opaque ID and revalidates `IsWindow(hwnd)`, live PID, and live exe hash before restoring/focusing or posting a graceful `WM_CLOSE`.

### 3. Dock Behavior, Persistence, Taskbar Coexistence & Hotkeys
- **Persistence (`src-tauri/migrations/0005_dock.sql`):** Adds `dock_pins(pin_key, position)` and `dock_meta(id, seeded)` (`STRICT`, max 24 pins, validated `apps:<slug>` or `exe:<16-hex>` keys). On first enable, seeds up to 8 pins from `app_favorites` once (clearing all pins later does not re-seed).
- **Visibility & taskbar coexistence:** `DockMachine` (`dock_logic.rs`) supports `smart` (default: tucks to a `128×4` DIP hint line when a maximized window overlaps the dock bar; reveals on `120 ms` bottom-edge hover, tucks after `350 ms` away), `always`, and `autohide`, hiding and suspending completely during fullscreen or `--safe`. The dock sits strictly inside `work_area` with an `8` DIP gap. Read-only `SHAppBarMessage(ABM_GETSTATE)` / `ABM_GETTASKBARPOS` detects an auto-hidden bottom Windows taskbar and lifts the dock above its reveal height (`32–96` DIP, default `48` DIP) so the two never overlap. Top/left/right taskbars are handled via `work_area`. `explorer.exe` and the Windows taskbar are never modified (D8).
- **UI & interactions (`src/features/dock/`, `?surface=dock`):** Code-split (`dock-*.js` `11.67 kB` / `3.98 kB` gzip + `dockMath` `0.99 kB` gzip + `dock-*.css` `1.73 kB` gzip; zero PixiJS). Cosine-squared magnification (`+35%` peak scale, `+10` DIP swell, `2.0`-slot reach; disabled under reduced motion), `300 ms` triangle-aim hover hysteresis for window-list cards (replacing native DWM thumbnails), drag-to-reorder pinned items, separator before unpinned running apps, optional battery readout (`GetSystemPowerStatus`, polled at most once per `60 s` while visible, hidden on desktops without a battery), and `role="toolbar"` keyboard navigation with focus return on `Esc`.
- **Optional global hotkeys (`dockHotkeys`):** Default `off`; optional `Ctrl+Alt`, `Ctrl+Alt+Shift`, or `Alt+Shift` + `1..9` via `RegisterHotKey` (`tauri-plugin-global-shortcut`) with conflict reporting in Settings. Never uses `Win+digit` and never installs `WH_KEYBOARD_LL`.
- **Least-privilege capabilities:** `capabilities/default.json` (28 commands) and `capabilities/island.json` (15 commands) are **unchanged**. `capabilities/dock.json` grants only `core:event:allow-listen`, `core:event:allow-unlisten`, and 13 commands (`settings_get`, `icon_get`, `dock_snapshot`, `dock_focus_window`, `dock_close_window`, `dock_close_app`, `dock_launch`, `dock_pin`, `dock_unpin`, `dock_reorder`, `dock_set_interaction`, `dock_focus_input`, `dock_blur_input`). Settings → Dock manages `dockPins` via `settings_get`/`settings_set` backed directly by the `dock_pins` table.
- **Win32 feature flag added:** `Win32_System_Power` on existing `windows = "0.62"` (`0` crates added to `Cargo.lock`).

### 4. Deliberately Not Built
No taskbar-hiding or Explorer-modification mode, no `Shell_TrayWnd` tray icon hijacking, no `WH_KEYBOARD_LL` keyboard hooks, no microphone toggle, no unread badges or OS notification mirroring, no native DWM thumbnail popups, and no UI-3b island tabs (`Music`, `Quick Controls`, `Widgets`).

## Measurements (Step 0 & Step 4)

Release binary (`orbit-os.exe`), fresh `--data-dir`, `1920×1080` @ `125%` DPI, 12 real favorites, real mouse interactions (no CDP attached to measured app), 60 s settle, 3 samples per state (medians):

| Scenario | Tree Private WS (MB) | `gpu-process` (MB) | `renderer` sum (MB) | `browser` / `app` / other (MB) | CPU (% of 1 core) | `app` Rust CPU | Budget Check |
|---|---:|---:|---:|---:|---:|---:|---|
| UI-3 before trim (island, all 5 tabs, resting) | 236.8 | 129.3 | 62.1 | 25.3 / 8.9 / 11.2 | 0.45% | 0.45% | Before Step 0 |
| **Step 0 after trim (island, all 5 tabs, resting)** | **207.2** (-29.6) | 106.0 | 57.9 | 23.3 / 8.9 / 11.1 | **0.75%** | 0.15% | **-29.6 MB saved** |
| **Island (5 tabs) + Dock — resting** | **230.3** (+23.1) | 110.1 | 74.6 | 24.7 / 10.1 / 10.8 | **0.74%** | **0.19%** | **PASS** (`< 250 MB`, `<= +25 MB`, `<= 1%` CPU) |
| **Island + Dock — dock hovered (magnified)** | **209.2** | 117.0 | 46.5 | 24.9 / 10.0 / 10.8 | 1.17% | 1.17% | **PASS** (`< 250 MB`) |
| **Island + Dock — window-list card open** | **209.1** | 113.9 | 48.5 | 25.5 / 9.7 / 11.5 | 0.88% | 0.87% | **PASS** (`< 250 MB`) |
| **Island expanded + Dock visible together** | **213.3** | 116.3 | 50.5 | 25.1 / 9.9 / 11.5 | 0.87% | 0.58% | **PASS** (`< 250 MB`) |
| **Smart-hidden (maximized window over dock)** | **224.3** | 118.5 | 58.8 | 25.1 / 10.5 / 11.4 | 1.16% | 0.58% | **PASS** (`< 250 MB`) |
| **Fullscreen-hidden (`TrySuspend`)** | **227.8** *(sample 3: 199.0)* | 118.4 | 59.7 | 27.8 / 10.8 / 11.1 | 1.17% | 1.17% | Restore **137 ms** wall |
| **32+ live windows open (title ticks)** | **238.4** | 115.8 | 72.5 | 28.0 / 10.9 / 11.2 | 42.10% *(main canvas awake)* | **1.29%** | WinEvent thread stays ~1.3% of 1 core |

## Consequences

- **No ADR-0020 amendment required:** Combined island (all 5 tabs opened) + dock sits at **`230.3 MB`** resting (`19.7 MB` below ADR-0020's `250 MB` working budget), dock increment is **`+23.1 MB`** (`<= +25 MB`), and resting CPU is **`0.74%`** of one core (`<= 1%`).
- `EventSink::send` refreshes the dock asynchronously via `spawn_blocking` so it never re-enters `Core` while provider locks are held.
