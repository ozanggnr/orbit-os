# ADR-0028: Visual System v2 ("Star chart"), Ring-Marker Performance Fix, and UI-5 Memory Reference

- **Status:** accepted
- **Date:** 2026-12-21
- **Milestone:** UI-5 (Visual System v2)
- **Related:** ADR-0006 (CSS tokens & modules), ADR-0020 (250 MB working memory budget), ADR-0022 (apps-only orbit), ADR-0023 (interactive galaxy), ADR-0024 (Option A island/dock windows), ADR-0025 (top island), ADR-0026 (bottom dock)

## Context

After shipping the functional surfaces through UI-4 (orbit + galaxy, command palette, onboarding, Settings, Option A top island, and Option A bottom dock), an audit of 88 dark/light screenshots (the UI-5 audit (maintainer working notes)) surfaced 4 P0 issues (planet/ring-label overlap, island error banner above empty state, hard-clipped island lists, and low light-theme planet boundary contrast), 23 P1 hierarchy/consistency/collision issues (three overloaded meanings of violet, repeated generic app icons, single-column Settings with tracked-caps kickers, dock/command-bar bottom-center collision, inconsistent icon sizes/strokes), and 6 copy issues. UI-5 addressed these purely in the frontend token, CSS, and renderer layers with zero Rust, IPC, persistence, capability, or dependency changes.

## Decision

### 1. Chosen Visual Direction: Direction A — "Star chart"
We adopt **Direction A ("Star chart")** from the UI-5 direction options (maintainer working notes), with **bolder** execution on the orbit/hub canvas (Slice B) and **balanced** execution on all UI chrome (Slices A, C, D, E):
- **Tonal surface ladder & hairlines:** four monotonically distinct surfaces (`canvas` → `surface` → `raised` → `overlay`, each step ≥ 1.02:1 luminance apart in both void-blue dark and warm archival paper light). Elevation splits flat cards (`edge`) from floating chrome (`hairline` + canvas-tinted `e2`/`e3` shadows).
- **Single-meaning color roles:** violet (`--color-accent`) is reserved for primary actions, focus rings, and the brand mark. Selection across Palette, Island, Dock, Onboarding, and Settings uses neutral `--color-select` + 2 px `--color-select-edge`. Live/active dock indicators use `--color-success`. Five orbit tint families (`orbitFavorites`, `orbitFrequent`, `orbitDay`, `orbitNow`, `orbitProjects`, each with base/text/subtle tokens) unify rings, planets, monograms, palette rows, and island icons. Light-theme orbit base tokens were deepened and planet ring alpha raised to `0.88` (hover `1.0`) with neutral porcelain sphere shading, bringing all 5 light orbits to `4.30–5.81:1` even against the darkest paper vignette edge (`#e6dfd2`).
- **Type, motion & icons:** 8-step type scale (`11 / 12 / 13 / 15 / 18 / 24 / 30 / 40 px`, 11 px strict floor including Day ring hour numerals), sentence-case 12 px / 15 px headings replacing tracked uppercase kickers, `instant` (`80 ms`) added to `src/shared/motion.ts` (`80 / 120 / 200 / 320 ms`), unified `ICON_STROKE = 1.5` via `IconDefaults`, 4-aligned icon sizes (`12 / 16 / 20 / 24 px`), and deterministic CSS-drawn monogram badges (`src/ui/monogram.ts`) when no app icon exists. All third-party brand/platform names were removed from tokens, comments, and demo fixtures (guarded by `tokens.test.ts`).
- **Surface upgrades:** sliding ring labels (`labelPlacement.ts`), enlarged `HUB_RADIUS` (`56 → 72`) with 60-tick lens and two-tier Next/Active readout (quiet `"Clear for now"` when empty), persistent CSS-drawn Favorites labels (`FavoriteLabels.tsx`), floating bottom-left command pill clearing bottom-center for the dock, unified `DockCard` and `DockContextMenu` popovers, island inline error `Retry` using existing allowed read commands, static `.tabPanel[data-scrollable='true']::after` bottom fade, static opacity-stepped loading skeletons, and two-column Settings (`>= 1104 px`, sticky Look / Orbit / Desktop surfaces / Providers nav, collapsing cleanly below `1104 px` and at 200% zoom).

### 2. Rejected Alternatives
- **Direction B ("Observatory glass"):** rejected due to high GPU/memory risk (larger translucent rim-lit textures and glassy chrome over solid desktop surfaces pushed against the 24 MB background texture and 250 MB memory budgets while providing limited legibility gain over bright windows).
- **Direction C ("Field notes"):** rejected because stripping card structure and galaxy atmosphere weakened product identity outside the orbit screen (P1-7) and made dense multi-surface work feel generic.

### 3. Ring-Marker Performance Fix
Profiling `pnpm perf:orbit` revealed that `effectsOff` render CPU submit p95 spiked to `9.00–10.20 ms` (above the `< 6 ms` budget) because `RingLayer.changed()` checked `clockMarkers[0].angle` on the same `Graphics` object as all 3 static orbit rings and 72 individual tick strokes — rebuilding the entire ring geometry every frame as `clockMs` advanced.
- **Fix:** `src/renderer/layers/rings.ts` now batches static ring ticks into 2 strokes (minor/major) redrawn only on resize/palette/arc changes, and renders clock markers via pooled `Graphics` children rotated per frame (`view.rotation = marker.angle`, zero `clear()` per frame). `src/renderer/layers/background.ts` also uses `staticStarsSprite` when `!effectsEnabled`.
- **Result (3 consecutive runs at 2560×1440, 24 planets):** `effectsOn` render p95 dropped from `3.60–3.80 ms` to **`1.40–1.70 ms`**; `effectsOff` render p95 dropped from `9.00–10.20 ms` to **`0.70–0.80 ms`** (frame p95 `16.70–16.80 ms`, engine p95 `0.20–0.30 ms`, background textures `8.07 MB <= 24 MB`).

### 4. Memory Reference Decision & Bisect Outcome
- **Reference clarification:** the UI-5 audit (maintainer working notes) initially recorded `215.7 MB` on an unseeded fresh `--data-dir` (0 favorites, empty hub, 0 pinned dock icons), whereas ADR-0026's UI-4 measurement with **12 favorites + island (all 5 tabs opened once) + dock** was **`230.3 MB`**. The owner approved the UI-5 release memory gate as **median `<= 235.3 MB`** (`230.3 + 5 MB`) with **every sample `< 250 MB`** (ADR-0020).
- **Bisect & trim:** A 5-round interleaved A/B bisect (`scripts/measure-idle.ps1`, 60 s settle, 30 s sample) showed `mask-image` and `skeletonPulse` moved the median by `< 1.2 MB`, though the sole `> 250 MB` outlier (`252.1 MB`, `gpu-process 136.5 MB`) occurred with `mask-image` enabled. Replacing `mask-image` with a static `.tabPanel::after` gradient overlay, replacing `skeletonPulse` with static opacity-stepped rows, and switching `FavoriteLabels` from per-frame `transform` to rounded `left`/`top` yielded a final 5-sample release measurement of **median `228.8 MB`** (`min 225.2 MB`, `max 238.9 MB`; `-1.5 MB` vs ADR-0026, `-6.5 MB` below the `235.3 MB` gate, zero samples over `250 MB`).
- **Bundle & font payloads:** `island` `3.94 kB` gzip JS + 5 lazy tabs (`~10.5 kB` gzip total, << `60 kB` limit); `dock` `4.11 kB` gzip JS + `dockMath` `2.61 kB`; `App` `82.19 kB` gzip JS; bundled fonts unchanged at `303,056 bytes` (12 `.woff2` files).

## Consequences

- **Zero backend impact:** `git diff --stat -- src-tauri` is empty; no new commands, wire names, capabilities, migrations, or dependencies were added.
- **Full accessibility parity:** 0 axe violations across all 26 dark/light surface checks (`Orbit`, `Palette`, `Settings`, `Onboarding 1 & 2`, all 5 `Island` tabs, `Dock` card/menu/empty), 209 token/contrast tests passing, `>= 24 CSS px` targets (except raw 16 px Todo checkbox wrapped by a `>= 28 px` clickable `<label>`), keyboard walkthrough green, and clean single-column 200% zoom reflow.
- **Accepted debt & follow-ups:**
  - Dimmed galaxy behind Palette/Settings (P1-7) and collapsed island pill status word (P1-14) remain intentionally skipped per owner decision.
  - Palette rows keep fuzzy-match score ordering instead of orbit group headers (P1-6).
  - Agenda empty-state string (`"Google Calendar connects in a later update."`, C-2) stays until M9 replaces it with Google Calendar OAuth.
  - Interactive pin button in the dock empty state and Agenda → Settings deep link remain UI-6 / M9 behavior follow-ups.
