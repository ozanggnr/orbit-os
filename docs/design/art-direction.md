# Orbit OS Art Direction (M8b-2)

## 1. Visual Principle

A calm, futuristic **instrument panel for work**: blue-tinged void black in dark mode, warm archival paper in light mode, layered glass surfaces with 1px hairlines and top inner highlights, a faint static grain, and restrained glow reserved strictly for urgency. Original identity — no Apple/SF/Dock/Control Center shapes or third-party artwork.

## 2. Token Decisions

### Color (`src/ui/tokens/colors.ts`)
- **Surfaces (Dark):** void-blue canvas `#06070f`, glass surface `#0c0f1d`, raised `#13172b`, overlay `#1a2038`.
- **Surfaces (Light — warm paper, not an inversion):** canvas `#f5f2eb`, surface `#fbf9f4`, raised `#ffffff`, overlay `#ffffff`, warm ink `#16161f`, secondary `#43465c`, muted `#595d75`.
- **Domain hues (paired with icons/shape markers, never color alone):**
  - `domainEng` / `domainEngText` / `domainEngSubtle`: cool cyan (`#22d3ee` / `#67e8f9` / 14% dark; `#0e7490` / `#0e7490` / 10% light) for repos, sessions, builds, skills.
  - `domainTime` / `domainTimeText` / `domainTimeSubtle`: warm amber (`#f59e0b` / `#fcd34d` / 14% dark; `#b45309` / `#92400e` / 10% light) for meetings, tasks, Day clock ring.
  - `domainTool` / `domainToolText` / `domainToolSubtle`: cool slate-violet (`#818cf8` / `#a5b4fc` / 14% dark; `#4338ca` / `#4338ca` / 10% light) for local apps & tools.
- **Brand accent:** violet (`#7c3aed` dark / `#6d28d9` light).
- **Status colors (distinct from domain hues):** emerald success (`#34d399` / `#065f46`), coral-orange warning (`#fb923c` / `#9a3412`), rose danger (`#fb7185` / `#be123c`), sky info (`#60a5fa` / `#1d4ed8`).
- Every text/surface pair passes WCAG AA (`>= 4.5:1` text, `>= 3:1` focus/borders) in `tokens.test.ts` and Chromium axe.

### Typography (`src/ui/tokens/scale.ts`, bundled locally)
- **UI (`--font-sans`):** `Inter Variable` (`@fontsource-variable/inter`, SIL OFL 1.1) with system fallback.
- **Engineering data (`--font-mono`):** `JetBrains Mono Variable` (`@fontsource-variable/jetbrains-mono`, SIL OFL 1.1) for branch names, ids, timestamps, dirty counts.
- **Numerals:** `font-variant-numeric: tabular-nums`; light weight (`--weight-light: 300`) large display numerals for countdowns and clock.
- **Hierarchy:** clear 3-level scale + small-caps uppercase section labels (`--type-caption-size`, tracked `+0.08em`).

### Renderer & Surfaces
- **Background:** single cached offscreen canvas layer (void radial gradient + subtle vignette + 128×128 tiling static grain + 64 deterministic star specks) with pointer parallax capped at `<= 6px` (disabled under reduced motion).
- **Orbits:** thin crisp rings with chronograph-style ticks; Day ring adds hour ticks + mono labels (`06`, `09`, `12`, `15`, `18`, `21`, `00`), amber event arcs with rounded caps, dimmed past events, and a luminous amber `now` marker. Orbit labels in small caps.
- **Planets:** pre-rendered sphere texture in atlas (radial gradient + rim light + subtle specular + inner icon lens) tinted by domain; hover/focus rings distinct; badges as small moons; repo planets show git dirty/clean ring segments; live Claude sessions get a slow pulse ring; glow only for `urgency === 'now'`.
- **Hub:** glass lens texture with concentric hairline rings and two readouts: **Next** (amber accent, large tabular light numeral + meeting title) and **Active** (cyan accent, project name + mono branch chip + dirty dot).
- **Panels, Top Strip, Command Bar, Settings, Onboarding:** glass material fill (`--color-material-fill`) + hairline border + top inner highlight (`--elevation-hairline`), left-edge domain accent bar + icon marker on rows, quiet status dots, pill-shaped command bar, Framer Motion spring enter/collapse gated by `useReducedMotion()`.

---

## 3. Baseline ("Before" — M8b-1)

### `pnpm perf:orbit` (200 requested / 139 drawn planets, 2560×1440, 600 frames)
- Frame time: p50 **16.70 ms**, p95 **16.80 ms**, max 33.20 ms (PASS)
- Engine step+scene: p50 **0.80 ms**, p95 **1.20 ms**, max 1.90 ms (**FAIL** > 1 ms due to clock-lane overlap loop)
- Render CPU submit: p50 **2.50 ms**, p95 **4.00 ms**, max 5.40 ms (PASS)

### Release Run (`orbit-os.exe --data-dir <temp>`, 1600×1000, panels = `both`)

| Process | Resting Private MB | Interacting Private MB |
|---|---:|---:|
| `gpu-process` | 206.9 | 186.7 |
| `renderer` | 29.7 | 29.5 |
| `browser` | 24.3 | 24.3 |
| `app (Rust)` | 13.1 | 13.1 |
| `utility network` | 6.5 | 6.5 |
| `utility storage` | 2.7 | 2.7 |
| `crashpad-handler` | 2.1 | 2.1 |
| **Total Private Working Set** | **285.3 MB** | **264.9 MB** |
| **CPU (1 core / machine)** | 1.93% / 0.16% | 0.10% / 0.01% |

### Memory Guardrails (250 MB Working Budget, pending M10 decision)
Levers applied in order:
1. Cap WebGL renderer `MAX_RESOLUTION` at **1.5** (was 2.0).
2. Disable WebGL MSAA (`antialias: false`) and rely on pre-rendered anti-aliased canvas textures (`SHAPE_PX = 96`, `GLOW_PX = 128`, `HUB_PX = 192`, `GLYPH_PX = 64`).
3. At most one `backdrop-filter` blur layer per view; side panels use flat translucent `--color-material-fill` + hairline highlights (no stacked blur).
4. Shared textures across all planets; dispose every replaced texture on theme switch/resize.
5. Measure after visual effects; drop or simplify any effect adding >15 MB to `gpu-process` or breaking the frame budget.

---

## 4. Results ("After" — M8b-2)

### `pnpm perf:orbit` (200 requested / 139 drawn planets, 2560×1440, 600 frames)
- Frame time: p50 **16.70 ms**, p95 **16.80 ms**, max 16.80 ms (**PASS**, <= 18.33 ms)
- Engine step+scene: p50 **0.50 ms**, p95 **0.80 ms**, max 1.20 ms (**PASS**, < 1 ms; fixed by hoisting `cos`/`sin` and using squared distance in `src/engine/clock.ts`)
- Render CPU submit: p50 **3.60 ms**, p95 **5.30 ms**, max 9.70 ms (**PASS**, < 6 ms)

### Release Run Before vs. After (`orbit-os.exe --data-dir <temp>`, 1600×1000, panels = `both`)

| Process | Before Resting (MB) | After Resting (MB) | Delta | Before Interacting (MB) | After Interacting (MB) | Delta |
|---|---:|---:|---:|---:|---:|---:|
| `gpu-process` | 206.9 | **128.3** | **-78.6** | 186.7 | **128.4** | **-58.3** |
| `renderer` | 29.7 | 33.3 | +3.6 | 29.5 | 33.3 | +3.8 |
| `browser` | 24.3 | 24.5 | +0.2 | 24.3 | 24.6 | +0.3 |
| `app (Rust)` | 13.1 | 14.9 | +1.8 | 13.1 | 14.9 | +1.8 |
| `utility network` | 6.5 | 6.4 | -0.1 | 6.5 | 6.4 | -0.1 |
| `utility storage` | 2.7 | 2.7 | 0.0 | 2.7 | 2.7 | 0.0 |
| `crashpad-handler` | 2.1 | 2.1 | 0.0 | 2.1 | 2.1 | 0.0 |
| **Total Private Working Set** | **285.3 MB** | **212.2 MB** | **-73.1 MB** | **264.9 MB** | **212.4 MB** | **-52.5 MB** |
| **Summed Working Set** | 599.2 MB | 541.2 MB | -58.0 MB | 577.7 MB | 539.8 MB | -37.9 MB |
| **CPU (1 core / machine)** | 1.93% / 0.16% | 2.04% / 0.17% | +0.11% | 0.10% / 0.01% | 0.10% / 0.01% | 0.00% |

Both states are well under the **250 MB** working budget (ADR-0020, pending M10 decision).

### Effects Simplified / Dropped for Memory & Visual Quality
- **Side-panel `backdrop-filter: blur()` omitted:** Agenda and Workbench panels use flat translucent `--color-material-fill` + `--elevation-hairline` instead of CSS backdrop blur, avoiding stacked compositor blur surfaces and keeping `gpu-process` low.
- **`TilingSprite` grain and vector-`Graphics` starfield replaced by two batched `Sprite`s:** Vector `Graphics` (60 circles) pushed `renderMs p95` to 8.50 ms and dual `TilingSprite` shaders pushed it to 6.40 ms; baking static grain directly into the 512×512 backdrop texture and using a single 1024×576 star `Sprite` eliminated shader switches and restored `renderMs p95` to **5.30 ms** (<6 ms).
- **Day ring `00` hour label omitted:** Omitted `00` (keeping `06`, `09`, `12`, `15`, `18`, `21`) so it never collides with the `DAY` orbit label at 12 o'clock.
- **WebGL MSAA disabled (`antialias: false`) + `MAX_RESOLUTION = 1.5`:** Pre-rendered smooth canvas textures (`96/128/192/64px`) preserve crisp sphere/ring edges while cutting `gpu-process` by 58–79 MB.

---

## 5. UI-1 Update — App-Only Orbits & Interactive Galaxy (2026-12-19, ADR-0022 & ADR-0023)

- **Orbit rings:** center-out `Favorites` (user-picked apps), `Frequent` (auto-added apps, one-time violet `"new"` dot until first hover), and `Day` (arcs-only clock ring with hover tooltips, zero planets). Non-app items remain in the store for the palette, hub, and optional side panels (`panels` default `none`).
- **Interactive galaxy background (`src/renderer/galaxy/` + `BackgroundLayer`):**
  - Fast 256×256 fallback gradient on frame 1; idle-built (`requestIdleCallback`) procedural far nebula (`1024×576`) and mid dust (`1024×576`) from a deterministic seeded PRNG; off-center elliptical core glow (`512×512`) behind the hub; 250 pooled batched star sprites in 3 depth tiers using 3 pooled `32×32` textures; spring-smoothed additive cursor light (`128×128`); 1 pooled 600 ms click ripple ring (`256×256`).
  - Light theme ("dawn nebula") adds a warm archival paper scrim (`rgba(245,242,235,0.34)`) to guarantee WCAG AA contrast.
  - Interactive parallax (`4/8/12 px`), cursor star repulsion (`<= 14 px` within `140 px`), and click ripples run only in the Interacting tier, ease out after 2 s idle into translation-only resting drift with zero per-star updates, stop when hidden/occluded, and disable completely under reduced motion.
  - Total background GPU textures: **5.82 MiB** (`<= 24 MB` budget).

### `pnpm perf:orbit` (24 app planets + Day arcs, 2560×1440, simulated pointer + ripples)
- **Effects ON:** frame p95 **16.80 ms** (`<= 18.33 ms`), engine p95 **0.60 ms** (`< 1 ms`), render CPU submit p95 **4.20 ms** (`< 6 ms`), textures **5.82 MiB** (`<= 24 MB`).
- **Effects OFF:** frame p95 **16.70 ms**, engine p95 **0.60 ms**, render CPU submit p95 **4.00 ms**.

### Release Run Before (M8b-2) vs. After (UI-1) (`orbit-os.exe --data-dir <temp>`, 1600×1000)

| Process | M8b-2 Resting (MB) | UI-1 Resting (MB) | Delta | M8b-2 Interacting (MB) | UI-1 Interacting (MB) | Delta |
|---|---:|---:|---:|---:|---:|---:|
| `gpu-process` | 128.3 | **95.9** | **-32.4** | 128.4 | **97.8** | **-30.6** |
| `renderer` | 33.3 | 53.3 | +20.0 | 33.3 | 67.0 | +33.7 |
| `browser` | 24.5 | 22.0 | -2.5 | 24.6 | 22.1 | -2.5 |
| `app (Rust)` | 14.9 | 7.9 | -7.0 | 14.9 | 7.8 | -7.1 |
| `utility network` | 6.4 | 6.6 | +0.2 | 6.4 | 6.5 | +0.1 |
| `utility storage` | 2.7 | 2.7 | 0.0 | 2.7 | 2.7 | 0.0 |
| `crashpad-handler` | 2.1 | 1.6 | -0.5 | 2.1 | 2.1 | 0.0 |
| **Total Private Working Set** | **212.2 MB** | **190.0 MB** | **-22.2 MB** | **212.4 MB** | **206.0 MB** | **-6.4 MB** |
| **Summed Working Set** | 541.2 MB | 477.9 MB | -63.3 MB | 539.8 MB | 504.3 MB | -35.5 MB |
| **CPU (1 core / machine)** | 2.04% / 0.17% | 15.55% / **1.30%** | — | 0.10% / 0.01% | 42.20% / **3.52%** | — |

All effects shipped without dropping any feature; `gpu-process` is 30–32 MB below baseline (well under the `+25 MB` guardrail) and total private working set is under both the 250 MB working budget and the 200 MB resting target.

---

## 6. UI-3 Update — Real Top Island & Lean Tab Cut (2026-12-20, ADR-0024 & ADR-0025)

- **Topmost Island (`src/features/island/`, `?surface=island`):** Pre-sized `560×256` DIP transparent Option A window using solid `--color-surface` + `--color-material-border` + `--elevation-hairline` so contrast stays AA over any bright or dark desktop background (verified with 0 axe violations in both dark and light themes).
- **Pill states:** `148×30` DIP idle (`HH:mm` tabular mono clock), `200×34` DIP hovered/collapsed (reveals short date), `120×6` DIP thin bar over maximized windows, hidden over fullscreen apps.
- **5 Lazy Tabs:** `Workbench` (cyan domain accent), `Agenda` (amber domain accent), `Search` (indigo domain accent), `Notes` (split plain-text scratchpad), and `Todo` (amber open-first checklist with pinned footer). Active tab uses `--color-accent-subtle` + animated `4×4` violet indicator dot stretch (disabled under reduced motion).
- **Old side panels removed:** `AgendaPanel`, `WorkbenchPanel`, and `panels` deleted; `TopStatusStrip` remains only as a fallback when the island is disabled or in safe mode. Captures in the maintainers' working screenshots (a curated set is in `docs/screenshots/`).

---

## 7. UI-4 Update — Bottom Dock & Island Memory Trim (2026-12-20, ADR-0026)

- **Floating Bottom Dock (`src/features/dock/`, `?surface=dock`):** `48` DIP bar thickness, `--radius-xl` pill, `8` DIP bottom gap above `work_area` (lifted above an auto-hidden bottom Windows taskbar via read-only `ABM_GETTASKBARPOS`, never modifying Explorer or the taskbar). Solid `--color-surface` + `--elevation-hairline` + `--elevation-2` guarantees WCAG AA contrast in both dark and light themes (0 axe violations).
- **Motion & interaction:** Cosine-squared hover magnification (`+35%` peak scale, `+10` DIP swell, `2.0`-slot reach; disabled under reduced motion), `300 ms` triangle-aim hover hysteresis for window-list cards (positioned at `--space-10` above the dock so magnified icons never overlap cards), drag-to-reorder pinned apps, running/active edge pills (`--space-1` / `--space-2` in `--color-accent`), vertical separator before unpinned running apps, and optional tabular-mono battery readout. Captures in the maintainers' working screenshots (a curated set is in `docs/screenshots/`).

---

## 8. UI-5 Update — Visual System v2 ("Star chart", 2026-12-21, ADR-0028)

- **Direction A ("Star chart"):** Bolder execution on the orbit/hub canvas, balanced everywhere else. Four-step tonal surface ladder (`canvas` → `surface` → `raised` → `overlay`), hairline borders (`edge` vs floating `hairline` + canvas-tinted `e2`/`e3` shadows), neutral selection (`--color-select` + 2 px `--color-select-edge`), violet reserved strictly for primary CTAs, focus rings, and brand mark, and five orbit tint families (`favorites`, `frequent`, `day`, `now`, `projects`).
- **Type, icons & monograms:** 8-step type scale (`11 / 12 / 13 / 15 / 18 / 24 / 30 / 40 px`, 11 px floor including Day ring hour numerals), sentence-case 12 px / 15 px section headings replacing tracked uppercase kickers, `instant` (`80 ms`) press duration added to `src/shared/motion.ts`, unified `ICON_STROKE = 1.5` via `IconDefaults`, 4-aligned icon sizes (`12 / 16 / 20 / 24 px`), and deterministic orbit-tinted monogram badges (`src/ui/monogram.ts`) when apps lack extracted icons.
- **Orbit & contrast:** Sliding ring labels (`labelPlacement.ts`), enlarged `HUB_RADIUS` (`72 px`) with 60-tick lens and two-tier Next/Active readout (`"Clear for now"` when empty), persistent CSS-drawn Favorites labels (`FavoriteLabels.tsx`), floating bottom-left command pill clearing bottom-center for the dock, neutralized porcelain sphere shading and `0.88` light ring alpha (`4.30–5.81:1` across all 5 light orbits on worst-case paper edge `#e6dfd2`), and pooled rotated clock markers (`RingLayer`) dropping `effectsOff` render submit p95 from `9.00–10.20 ms` to **`0.70–0.80 ms`** (`effectsOn` **`1.40–1.70 ms`**).
- **Island, Dock, Onboarding, Settings:** Island gains inline error `Retry` (re-running existing read commands), static opacity-stepped skeletons, and static `.tabPanel[data-scrollable='true']::after` bottom fade; Dock unifies `DockCard`/`DockContextMenu` popovers, uses `--color-success` live pills, and adds a pin hint to its empty state; Onboarding adds step 1 hub lens and step 2 monograms; Settings adopts a two-column layout (`>= 1104 px`, Look / Orbit / Desktop surfaces / Providers nav) collapsing cleanly at narrower widths and 200% zoom.
- **Release memory (5 samples, 12 favorites, island 5 tabs + dock, 60 s settle):** median **`228.8 MB`** (`min 225.2`, `max 238.9` — below the `235.3 MB` gate and `250 MB` ADR-0020 cap). Captures in the maintainers' working screenshots (a curated set is in `docs/screenshots/`) and critique in the UI-5 critique (maintainer working notes).

---

## 9. UI-6 Update — Text Fit and Center Redesign (2026-12-22, ADR-0029)

- **Rules:** a single-line text that may overflow ellipsizes and carries its full text in a `title`; multi-line text wraps with `overflow-wrap: anywhere`; no fixed widths on text containers; targets are at least 24 px; closed tooltips take no layout space. Minimum supported viewport is **1024x640** (the owner's 1920x1080 at 125% scale is 1536x864 at DPR 1.25).
- **Center (Option 2, balanced):** the hub keeps one large element, the countdown. The meeting and the project are single-line rows led by a calendar or branch icon instead of Next / Active captions; the branch stays a mono chip with its dirty dot. Favorites labels pick a free side per planet (below, above, right, left) and hide when none is free; the hover tooltip and the DOM mirror still name the planet. Options 1 and 3 renders are kept in the maintainers' working screenshots (a curated set is in `docs/screenshots/`) with the reasoning in the UI-6 center options (maintainer working notes).
- **Gate:** `tests/e2e/text-fit.spec.ts` measures the real DOM at every viewport and scale in both themes (light runs use 40% longer text). 0 findings after the change, 416 raw before. Before and after screenshots with matching names are in the maintainers' working screenshots (a curated set is in `docs/screenshots/`).

## 10. UI-6b Update — Contrast of Canvas Text and Chip (2026-12-22, ADR-0029 addendum)

- **New tokens:** `PALETTE.teal900` (`#134e4a`); per-orbit text-grade colors `orbitFavoritesText`, `orbitFrequentText`, `orbitDayText`, `orbitNowText`, `orbitProjectsText` and `domainTimeText` (read through `paletteFor` and `orbitNameColor`); `SIZE.listFade` (24 px, `--size-list-fade`). The light `orbitProjectsText` moved from `teal800` to `teal900`. Ring names and hour labels draw at alpha 1.
- **Contrast, worst backdrop (nebula in dark, mist in light), before to after:**

| Text | Dark before | Dark after | Light before | Light after |
|---|---|---|---|---|
| FAVORITES | 4.40 | 8.31 | 4.54 | 5.97 |
| FREQUENT | 5.05 | 11.16 | 5.39 | 7.82 |
| DAY | 5.90 | 11.49 | 4.07 | 5.35 |
| Hour labels | 5.16 | 11.49 | 2.80 | 5.35 |
| Branch chip (dark 8.63 to 11.20; light on mist) | 8.63 | unchanged | 5.05 | 6.32 |

- **Test:** `src/renderer/canvasTextContrast.test.ts` computes these from the tokens and fails below 4.5:1 for names and hour labels and below 6:1 for the chip.
- **Hub:** 128 px lens, branch with a middle ellipsis, full text in the tooltip and as the accessible name.
