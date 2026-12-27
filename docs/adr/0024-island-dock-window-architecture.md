# ADR-0024: Island and dock window architecture (Option A: two small topmost WebView2 windows)

- **Status:** accepted
- **Date:** 2026-12-20
- **Milestone:** UI-2 (window architecture spike)
- **Related:** ADR-0001 (desktop embedding), ADR-0008 (keep explorer.exe), ADR-0017 (private working set metric), ADR-0018 (Windows + Linux scope), ADR-0020 (250 MB working memory budget pending M10), the PixelPerch study (maintainer working notes)

## Context

Orbit OS is adding a PixelPerch-inspired top island (UI-3) and bottom dock (UI-4) that must stay visible above normal applications without stealing focus, without appearing in Alt+Tab or the taskbar, without blocking input outside their own pixels, and without touching, hiding, resizing, or replacing `explorer.exe` or the Windows taskbar (ADR-0008).

Before evaluating auxiliary window architectures, UI-1 had reported resting CPU climbing from `2.04%` to `15.55%` of one core. We diagnosed and fixed that baseline first (Step 0), then built and measured proofs of concept for each WebView2 window topology on the same Windows 11 machine (`1920×1080` at `125%` DPI, fresh `--data-dir`, 12 favorite apps, `panels = none`, 60-second settle, 3 samples per state).

### Step 0: Resting CPU root cause and fix

When `main` was genuinely uncovered (`visibility = visible`, `state = resting`), the 20 fps resting ticker re-composited 3 full-viewport galaxy layers plus 250 individual star sprites (`2400×1500` WebGL surface) 20 times per second, consuming **`19.99%` of one core** (`1.67%` of machine; `gpu-process 11.21%`, `renderer 7.72%`) in a clean release run.

Fix applied before the spike:
1. Pre-baked a single `1024×576` static starfield canvas (`buildStaticStarsCanvas`) swapped in once `!interacting && starsSettled` (collapsing 250 star draw items to 1 sprite; total galaxy textures `8.07 MiB <= 24 MB` budget).
2. Added `RESTING_FREEZE_MS = 15_000` in `OrbitController`: resting drift runs smoothly for 15 s after the last activity, then sleeps at `0 fps` (waking for 1 frame/min on `syncWallClock()` and immediately on any pointer, keyboard, or store event).

| Step 0 release run (60 s settle, 3 × 30 s samples) | Resting CPU (% of 1 core) | Resting CPU (% of machine) | Tree Private WS (MB) | `gpu-process` (MB) |
|---|---:|---:|---:|---:|
| Before fix (UI-1 baseline) | 19.99% *(UI-1: 15.55%)* | 1.67% | 175.0 | 95.9 |
| After fix (Step 0 median of 3 × 30 s) | **3.86%** *(Step 3 baseline: 0.60%)* | **0.32%** *(0.05%)* | **183.9** *(170.0)* | 108.4 *(100.6)* |

## Options considered

1. **Option A — Two extra small topmost WebView2 windows (`island` + `dock`) [CHOSEN]:**
   - `island` pre-sized to `560×260` DIP (`700×325` px at 125% DPI) centered at `monitor.y`; `dock` sized to the dock strip (`280×48` DIP in PoC; `350×60` px at 125% DPI) anchored strictly inside `work_area` with an 8 DIP gap above the Windows taskbar.
   - Shares `main`'s WebView2 `data_directory` (`<data_dir>/webview`).
   - Dynamically code-split in `src/main.tsx` (`?surface=island` / `?surface=dock`): auxiliary windows load only React + CSS tokens + the `12.0 kB` (`4.47 kB` gzip) island chunk and never load PixiJS or create a WebGL context.
   - Hover expansion (`250 ms` dwell in, `350 ms` out) animates via CSS `transform` inside the pre-sized transparent window — OS windows are never resized per frame.
   - Least-privilege per-window capability (`src-tauri/capabilities/island.json`): `core:event:allow-listen` and `core:event:allow-unlisten` only; zero commands (verified at runtime: `shell_status` rejected by ACL).

2. **Option B — One full-width transparent topmost overlay window per monitor [REJECTED]:**
   - Single `1920×1020` transparent topmost window spanning from `monitor.y` to `work_area` bottom, holding both island and dock, with `WS_EX_TRANSPARENT` toggled from Rust hit regions.

3. **Option C — Native-only (no WebView2) [NOT BUILT, REJECTED]:**
   - Zero extra WebView2 renderer processes (~`0 MB` renderer, ~`5–10 MB` Direct2D/DirectComposition), matching PixelPerch's native footprint.
   - **Cost in this stack:** requires building and maintaining a parallel UI layout, typography, animation, theming, and accessibility stack in Rust/Win32 (Direct2D/DirectWrite/UI Automation) and duplicating it again on Linux/GTK in M12 — duplicating all design tokens, icons, and interactive tab UI (Search, Calendar, Notes, Tools, Quick Controls, Todo) that already exist in React + CSS Modules. Not viable for our team size or cross-platform roadmap (ADR-0018).

4. **Option D — No extra window (drawn inside existing `HWND_BOTTOM` main shell window) [FALLBACK ONLY]:**
   - Zero extra windows or renderers (`+3.9 MB` over baseline).
   - **Confirmed limitation:** because `main` sits at `HWND_BOTTOM`, any normal application window covers it (`desktop-probe` confirmed `above: 3, below: 6` with a normal stand-in window open). It cannot stay visible above other apps. Retained strictly as a documented fallback if future scope breaks the memory budget and cannot be trimmed.

## Measured comparison (Step 3)

Release binary (`orbit-os.exe`), fresh `--data-dir`, `1920×1080` at `125%` DPI, 12 real favorite apps, `panels = none`, 60-second settle, 3 samples per state (median reported). Working budget: **250 MB** private working set (ADR-0020).

| Configuration | Aux windows | Renderers | Resting Private WS (MB) | Hover/Expanded Private WS (MB) | `gpu-process` Rest / Hover (MB) | `renderer` sum Rest (MB) | `browser` / `app` / other Rest (MB) | Rest / Hover CPU (% of 1 core) | Fullscreen Hidden Private WS (MB) / Freed | Restore Latency (Rust / Wall) | vs 250 MB Budget |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| **Baseline** (main only, post Step 0) | 0 | 1 | **170.0** | **170.2** | 100.6 / 100.6 | 27.2 | 23.6 / 8.1 / 10.5 | 0.60% / 0.00% | — | — | **PASS (-80.0 MB)** |
| **Option A (island only)** | 1 | 2 | **187.6** (+17.6) | **189.3** (+19.1) | 103.1 / 105.1 (+2.5 / +4.5) | 43.0 (+15.8) | 22.6 / 8.2 / 10.7 | 0.60% / 0.88% | 188.3 *(sample 3: 172.9, **-14.7 MB**)* | **5 ms** / 126 ms | **PASS (-60.7 MB)** |
| **Option A (island + dock)** | 2 | 3 | **211.7** (+41.7) | **211.7** (+41.5) | 105.1 / 108.8 (+4.5 / +8.2) | 63.0 (+35.8) | 24.2 / 8.5 / 10.9 | 0.90% / 0.59% | 207.2 (**-4.5 MB**; trim -5.0 MB) | **11 ms** / 120 ms | **PASS (-38.3 MB)** |
| **Option B (single overlay)** | 1 | 2 | **202.1** (+32.1) | **201.9** (+31.7) | 111.6 / 113.4 (+11.0 / +12.8) | 48.9 (+21.7) | 22.4 / 8.4 / 10.8 | 0.76% / 0.58% | 198.6 *(sample 3: 184.7, **-17.4 MB**)* | **10 ms** / 133 ms | **PASS (-47.9 MB)** |
| **Option D (in main window)** | 0 | 1 | **173.9** (+3.9) | **172.1** (+1.9) | 103.6 / 104.1 (+3.0 / +3.5) | 30.3 (+3.1) | 21.1 / 8.2 / 10.7 | 1.35% / 0.29% | 171.5 (-2.4 MB) | — / 324 ms | **PASS (-76.1 MB)** *(covered by apps)* |

Key empirical findings:
- **Does each extra WebView2 window add a renderer process?** **Yes.** Sharing `data_directory` shares the `browser`, `gpu-process`, `network`, `storage`, and `crashpad` processes, while each auxiliary WebView2 window spawns one dedicated `renderer` process costing ~`16–20 MB` private working set (when code-split away from PixiJS).
- **Does `gpu-process` grow?** Only modestly for small Option A windows (`+2.5 MB` for island, `+4.5 MB` for island + dock resting), compared to `+11.0–12.8 MB` for Option B's full-screen `1920×1020` transparent swapchain — a gap that grows quadratically on 1440p and 4K displays (`3840×2100` full-screen transparent compositor buffers cost 4× more VRAM/GPU private memory).
- **Fullscreen suspend & restore:** Hiding the auxiliary HWND (`ShowWindow(SW_HIDE)`) and calling `ICoreWebView2Controller::SetIsVisible(FALSE)` + `ICoreWebView2_3::TrySuspend()` succeeds (`is_suspended=true, is_ok=true`), drops auxiliary CPU to near zero, begins trimming private WS (`4.5–14.7 MB` within 5–15 s), and resumes in **`5–11 ms`** on the main thread (`120–126 ms` wall clock including the `100 ms` observer poll interval).

## Decision

**Choose Option A: two small, independent topmost WebView2 windows (`island` and `dock`)**, sharing `main`'s WebView2 user-data directory and gated behind `islandEnabled` (default `false` until UI-3 ships).

Why Option A over Option B:
1. **Both fit comfortably under ADR-0020's 250 MB budget** (`211.7 MB` vs `202.1 MB` at 1080p, leaving **`38.3 MB`** of headroom for UI-3 tabs and UI-4 dock icons, and **`60.7 MB`** headroom for UI-3 island-only). No ADR-0020 budget increase is required today.
2. **Input safety & click-through correctness:** Option B places a full-screen topmost HWND across the entire monitor; whenever `WS_EX_TRANSPARENT` is cleared to interact with the island or dock, fast pointer exits during the `100 ms` poll interval or `350 ms` collapse hold can swallow clicks intended for other apps. Option A leaves >90% of the screen completely free of any topmost Orbit HWND.
3. **4K/HiDPI scaling & independent edges:** Option A's small pre-sized windows avoid full-monitor transparent swapchains at 1440p/4K and let `island` (top-center, following the cursor across monitors) and `dock` (bottom/left/right edge inside `work_area`) be enabled, positioned, and shipped independently in UI-3 and UI-4.
4. **Win32 implementation nuance discovered in the spike:** Tauri/`tao`'s `window.set_ignore_cursor_events()` overwrites `GWL_EXSTYLE` from its cached style, stripping `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` and restoring `WS_EX_APPWINDOW`. Similarly, `window.hide()` no-ops if a window was created invisible and shown via raw Win32 `SWP_SHOWWINDOW`. Option A therefore manages `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TRANSPARENT` and `SW_HIDE` / `SW_SHOWNOACTIVATE` directly behind `cfg(windows)` in `src-tauri/src/shell/island_win.rs` (with safe stubs in `island_linux.rs`).

## Verified behaviors & multi-monitor / taskbar notes

- **Topmost, non-activating, taskbar/Alt+Tab absent, click-through:** Verified live via `desktop-probe.ps1` (`topmost=true`, `toolwindow=true`, `noactivate=true`, `appwindow=false`, `stoleFocusAtRest=false`, `stoleFocusOnHover=false`, `clickThroughAtRest=true`, `hitOutsideAtRestIsAux=false`, `clickThroughWhileHovered=false` on island while dock remains `true`).
- **Fullscreen hide/suspend & thin mode:** Fullscreen hide + `TrySuspend` + restore verified live (`auxHiddenInFull=true`, `restore_ms=5–11 ms`). Pure `decide_presence` unit-tested for safe mode, disabled, `SHQueryUserNotificationState`, fullscreen rect, desktop exclusion, own-process exclusion, and maximized thin mode (`120×6` DIP).
- **Multi-monitor & DPI (tested vs reasoned):**
  - *Tested live:* single `1920×1080` monitor at `125%` DPI (`island = 700×325 px` at `x=610, y=0`; `dock = 350×60 px` at `x=785, y=950` inside `work_area = 1920×1020`).
  - *Unit-tested & reasoned (not multi-monitor tested live on this single-display machine):* `100%`, `150%`, `200%` DPI scaling, cursor-following across heterogeneous monitors (`pick_monitor_for_cursor`), and live display-change repositioning (`reposition_windows` triggers whenever `MonitorRect` changes).
- **Dock above taskbar (`work_area`):** Anchored strictly inside `rcWork`, never touching Explorer. Tested live with bottom taskbar (`10 px` gap above the `60 px` taskbar); unit-tested for top, left, right, and auto-hidden (`rcWork == rcMonitor`) taskbars. If the Windows taskbar is auto-hidden, the dock sits `8 DIP` above the bottom screen edge; moving the cursor to the bottom pixel still triggers Windows' taskbar reveal, which may overlap the bottom edge of the dock until the user moves the dock or disables Windows taskbar auto-hide.
- **Crash safety & safe mode:** Verified live: `--safe` disables auxiliary windows (`auxWindowCount=0`); force-killing `orbit-os.exe` leaves `0` running copies and `0` orphan WebView2 processes.

## Consequences & guardrails

- **Rejected PoC code removed:** Option B (`island-overlay`, `overlay_window_rect`) and Option D (`<IslandPoc surface="in-main" />`) plus the temporary `--island-spike` CLI flag are removed; only the reusable Option A scaffold (`island.rs`, `island_logic.rs`, `island_win.rs`, `island_linux.rs`, `capabilities/island.json`, `?surface=island|dock` code-splitting, `islandEnabled = false`) remains for UI-3 and UI-4.
- **Budget guardrail (no ADR-0020 change today):** Option A leaves `38.3 MB` below the `250 MB` working budget (`60.7 MB` for UI-3 island-only). UI-3 and UI-4 must keep the auxiliary bundle free of PixiJS/heavy chart libs and re-measure total tree private WS. If real UI-3/UI-4 features push total private WS above `250 MB`, the planned mitigations (in order) are: (1) destroy-and-recreate idle/hidden auxiliary webviews on fullscreen or long idle, (2) evaluate collapsing to Option B on 1080p-only setups if renderer count dominates, or (3) propose an explicit ADR-0020 amendment at M10 with 3-run §1.7 data.
