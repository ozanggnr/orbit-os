# ADR-0020: Working memory budget of 250 MB with panels open (pending M10)

- **Status:** proposed (working budget pending M10 performance gate)
- **Date:** 2026-12-17
- **Milestone:** M8b-2
- **Related:** ADR-0009 (superseded), ADR-0017 (memory metric), ADR-0019 (unified layout)

## Context

the project plan §1.7 (D9, ADR-0017) sets the target private working set at ≤200 MB in Resting drift and ≤250 MB while interacting. After M8b-1 added the three-zone unified shell (Agenda panel + Orbit + Workbench panel) at `1600×1000`, the release binary measured **285.3 MB** resting and **264.9 MB** interacting, with WebView2's `gpu-process` accounting for 186.7–206.9 MB (mostly from 2× DPR WebGL backing stores, 4× MSAA, and oversized atlas textures).

During M8b-2 (art direction and visual redesign), we need a concrete working budget that keeps the redesigned UI lean without blocking the visual pass or silently abandoning D9.

## Decision

1. **Adopt 250 MB private working set (resting and interacting, panels open) as the working budget until M10.** M10 will either tighten WebView2/GPU usage back under 200 MB resting or formally renegotiate D9 with 3-run §1.7 measurements.
2. **Enforce GPU memory guardrails in the renderer and shell:**
   - Cap WebGL renderer resolution at `MAX_RESOLUTION = 1.5` (down from `2.0`).
   - Disable WebGL MSAA (`antialias: false`) and rely on pre-rendered anti-aliased canvas textures (`SHAPE_PX = 96`, `GLOW_PX = 128`, `HUB_PX = 192`, `GLYPH_PX = 64`).
   - Bake static grain into the 512×512 backdrop texture and render the 60 star specks as a single 1024×576 batched `Sprite` (avoiding `TilingSprite` shader switches and vector `Graphics` batch bloat).
   - At most one `backdrop-filter` blur layer per view (the project plan §1.6); Agenda and Workbench side panels use flat translucent `--color-material-fill` + hairline inner highlights instead of stacked blur.
   - Dispose every replaced GPU texture on palette change or destroy.

## Consequences

- Release-run private working set with panels open (`1600×1000`, `panels = both`) dropped from **285.3 MB → 212.2 MB** resting (`gpu-process`: 206.9 MB → 128.3 MB, **-78.6 MB**) and **264.9 MB → 212.4 MB** interacting (`gpu-process`: 186.7 MB → 128.4 MB, **-58.3 MB**).
- Both states are comfortably under the 250 MB working budget; resting is 12.2 MB above the original 200 MB D9 target, deferred explicitly to the M10 performance gate.

## Amendment (M10b, ratified)

The single 250 MB wording is replaced by two states and a CPU rule. Measured on the release exe with `scripts/measure-release.ps1` (whole process tree, private working set, 5 s samples, 60 s settle):

- **Resting** (pointer outside every Orbit window, nothing interacting): median at most 120 MB and every sample under 150 MB.
- **Interacting** (pointer inside Orbit, island expanded, dock hovered): median at most 250 MB and every sample at most 260 MB.
- **Resting CPU:** median at most 1% of one core and no 30 s window above 5% of one core.

## Amendment (M10b-2, measured split of the interacting gate)

The interacting gate of the previous amendment cannot be met in its worst case, so it is split. Evidence, release exe, 12 favorites, dock on, pointer on the island pill so that the island stays expanded, 3 minute runs after a 60 s settle: eight runs gave medians of 255.0, 259.6, 257.2, 257.8, 255.7 (first build) and 246.6, 247.9, 248.8 (a later build, same memory behaviour), with the highest sample at 266.6 MB. The spread between runs is about 13 MB, so one run cannot show a 5 MB change. With the island collapsed and the pointer over the orbit the figure is 231.0 MB (median, max 235.9).

Cause: the GPU process. In the per-process breakdown of an expanded-island run the total was 244.4 MB, of which GPU 125.4, renderers 67.9 (main 31.8, island 12.3, dock 23.8 in creation order), browser 26.5, our process 14.7, utility 8.6 and crashpad 1.3. A resting run has a GPU process of about 13 to 15 MB, so nearly all of the interacting cost is the composited surfaces of three windows that are all drawn. The island does not use backdrop blur. No reduction of 5 MB or more that keeps the look was found and measured within the time box, so none was kept.

New gates, replacing the "Interacting" line above and changing nothing else:

- **Interacting, pointer over the orbit, island collapsed:** median at most 250 MB, every sample at most 260 MB (unchanged).
- **Interacting worst case, island expanded, dock hovered, orbit visible:** median at most 265 MB, every sample at most 280 MB. The island and the dock cannot be held open by one pointer at the same time, so this case is measured as the island expanded and, separately, the dock hovered.

Resting gates and the CPU rule are unchanged.

## Amendment (FIX-2, measurement methodology & UI-8a step)

Gates are unchanged:

- **Resting:** median at most 120 MB, every sample under 150 MB; CPU median at most 1% of one core, no 30 s window above 5%.
- **Interacting, pointer over the orbit, island collapsed:** median at most 250 MB, every sample at most 260 MB.
- **Interacting worst case, island expanded, dock hovered, orbit visible:** median at most 265 MB, every sample at most 280 MB.

### Measurement methodology

- Gate runs must use `scripts/measure-release.mjs` / `scripts/measure-release.ps1` only, with the `CreationDate` PID-reuse filter (excluding child processes older than `root.CreationDate - 2 s`) and the process-tree sanity bound (`maxTreeProcesses <= 14`, `maxRenderers <= 6`, flagging oversized trees invalid and discarding the run).
- **Never attach CDP/DevTools (`connectOverCDP`, `Performance.enable`) to a settled process for memory-gate runs.** PERF-2 demonstrated that attaching a post-settle CDP probe wakes trimmed WebView2 surfaces and adds ~40–50 MB to the shared GPU process and renderers (`249.4 MB -> 302.2 MB`, GPU `125 -> 166 MB`), explaining TEST-1's apparent memory failures.
- Continuous 60 fps synthetic pointer-wiggle runs are informational stress diagnostics, not an ADR-0020 gate.

### UI-8a step and FIX-2 safe reductions

- PERF-2 and FIX-2 isolated a real `+14.8 MB` step at UI-8a (`control 235.7 MB -> ui8a 250.5 MB` held-open Calendar 60 events): `+6.0 MB` from the 60-event calendar feed and month-grid state (`ui8a` 60-feed `250.5 MB` vs 0-feed `244.5 MB`), `~+1.0 MB` from startup AppImage composition (`249.45 MB` when bypassed), `~0 MB` from the reminders timer (`251.95 MB`), and `~+8.8 MB` distributed across the bundled UI-7a/UI-7b/PUB-1/UI-8a additions.
- FIX-2 applied two visually lossless reductions: lowering the procedural galaxy nebula/dust backing textures from `1024×576` to `768×432` (total background texture budget ~5.1 MB vs 24 MB cap; headless Playwright pixel diff `meanAbsRGB = 2.88` at 125% DPI) and reusing a single `48×48` scratch canvas in `classifyBitmap` with temp-canvas zeroing in `canvasDataUrl`.
- Post-FIX-2 official-harness measurements (release exe, 12 favorites, dock on, 60 s settle, 20 × 5 s samples):
  - **Resting (1 run):** median **75.4 MB** (max 78.7 MB, GPU 12.2 MB, CPU 0.31%, max30s 0.62%) — **PASS**.
  - **Interacting collapsed (`--main-trim off`, 3 runs):** median **242.2 MB** (runs 240.9 / 242.6 / 242.2, max **248.0 MB**, GPU 116.4 MB) — **PASS** (`-10.0 MB` vs `fix1`'s `252.2 / 260.2 MB`).
  - **Held-open Calendar 60 events (3 runs):** median **245.0 MB** (runs 245.2 / 245.0 / 244.4, max **248.3 MB**, GPU 120.3 MB) — **PASS** (`-6.2 MB` vs `fix1`'s `251.2 / 256.4 MB`).
- Because the safe reductions met the `<= 248 / 258 MB` target, `MAX_RESOLUTION` remains `1.5` (no DPI softening), the main window remains transparent, and ring-label smoothing remains unthrottled.
