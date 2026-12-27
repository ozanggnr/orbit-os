# ADR-0023: Interactive procedural galaxy background and rendering budgets

- **Status:** accepted
- **Date:** 2026-12-19
- **Builds on:** ADR-0003 (PixiJS v8), ADR-0020 (250 MB working memory budget)

## Context

Orbit OS needs a richer, responsive background behind its app-only orbital rings without introducing remote assets, Pixi filters/custom shaders, per-frame allocations, or GPU memory bloat. In M8b-2, baking textures into cached sprites and capping WebGL resolution at 1.5 cut `gpu-process` memory by 58–79 MB while keeping `renderMs p95` under 6 ms.

## Decision

1. **Pure math module (`src/renderer/galaxy/`):**
   - `prng.ts`, `types.ts`, `sim.ts`, `textures.ts`, `index.ts` have **zero Pixi imports** and are unit-tested directly (`src/renderer/galaxy/sim.test.ts`).
   - Deterministic seeded PRNG (`mulberry32` + 2D value-noise fBm) generates reproducible starfields and nebula textures without external assets.

2. **Procedural cached layers (`src/renderer/layers/background.ts`):**
   - **Frame-1 fallback:** a 256×256 radial gradient canvas (`< 1 ms`) renders immediately so first paint is never delayed.
   - **Idle procedural upgrade (`requestIdleCallback`):** builds the far nebula (`1024×576`) and mid cosmic dust (`1024×576`) textures once in idle time (each strictly `<= 1536×864`), composited from a fast `256×144` fBm noise field and soft radial dust wisps.
   - **Off-center galaxy core glow:** `512×512` elliptical radial gradient with feathered gaseous spiral-arm puffs anchored slightly behind the hub.
   - **Batched starfield:** 250 pooled sprites across 3 depth tiers sharing 3 pooled `32×32` star textures (pinpoint, soft halo, 4-point glint) with per-sprite tinting.
   - **Cursor light & click ripple:** 1 spring-smoothed additive cursor-light sprite (`128×128`) and 1 pooled click ripple ring (`256×256`, `600 ms` duration).
   - **No Pixi filters or custom shaders;** zero per-frame allocations; all replaced textures are destroyed on theme switch and renderer teardown.

3. **Themes:**
   - **Dark:** deep void-blue galaxy with indigo/violet/cyan nebula clouds, additive core glow, and crisp stars.
   - **Light ("dawn nebula"):** warm archival paper base with soft amber/lavender dawn mist and a light scrim (`rgba(245, 242, 235, 0.34)`) preserving WCAG AA contrast across all UI and orbit labels (verified by `tokens.test.ts`, Chromium axe, and screenshots in the maintainers' working screenshots (a curated set is in `docs/screenshots/`)).

4. **Interaction & frame-rate tiers:**
   - **Interacting tier (60 fps):** pointer parallax per layer (`far 4 px`, `mid 8 px`, `stars 12 px` logical px), cursor repulsion (`<= 14 px` radial drift + brightening within `140 px`, springing back), and click ripple star displacement.
   - **Ease-out to Resting (~20 fps):** after `2.0 s` without pointer movement, interactive effects ease smoothly to zero and the background switches to translation-only slow drift of the far/mid layers with **zero per-star updates**.
   - **Hidden / occluded:** ticker stopped.
   - **Reduced motion:** static galaxy — no parallax, no cursor effects, no ripples, no drift.

5. **Budgets and verified measurements (2026-12-19):**
   - **Background GPU texture footprint:** **5.82 MiB** (`6,107,136 bytes`, budget `<= 24 MB`).
   - **`pnpm perf:orbit` (24 app planets + Day arcs, 2560×1440, simulated pointer + ripples):**
     - Effects ON: frame p95 **16.80 ms** (`<= 18.33 ms`), engine p95 **0.60 ms** (`< 1 ms`), render CPU submit p95 **4.20 ms** (`< 6 ms`).
     - Effects OFF: frame p95 **16.70 ms**, engine p95 **0.60 ms**, render CPU submit p95 **4.00 ms**.
   - **Release binary (`orbit-os.exe --data-dir <temp>`, 1600×1000, `panels = none`, 12 favorite apps):**
     - Resting private working set: **190.0 MB** (`gpu-process` **95.9 MB**, `-32.4 MB` vs M8b-2 baseline `128.3 MB`; well inside `<= +25 MB` delta and `< 250 MB` working budget); CPU **1.30%** of machine (`15.55%` of 1 core, `< 3%` target).
     - Interacting private working set: **206.0 MB** (`gpu-process` **97.8 MB**, `-30.6 MB` vs baseline `128.4 MB`); CPU **3.52%** of machine (`42.20%` of 1 core).

## Consequences

- No effects had to be dropped: all 250 stars, cursor light, repulsion, parallax, and click ripple ship within every frame, texture, CPU, and memory budget.
- Nebula textures were sized at `1024×576` (synthesizing noise at `256×144` and smoothly upscaling onto the cached canvas) rather than `1536×864`, keeping idle build time to ~4 ms and total background VRAM to 5.82 MiB.
