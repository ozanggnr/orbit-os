# ADR-0032: Accessibility (M10c-2)

- **Status:** accepted (proposed by the M10c-2 session; the owner has not yet ratified it)
- **Date:** 2026-12-23
- **Milestone:** M10c-2
- **Related:** ADR-0014 (safe mode), ADR-0024 (island), ADR-0026 (dock), ADR-0028 (visual system), ADR-0029 (text fit)

## Context

Orbit OS draws its main view on a canvas and runs two windows (island, dock) that do not take focus by themselves. Both facts make keyboard and screen-reader use harder than in an ordinary page. M10c-2 audited every surface against WCAG 2.2 AA (`docs/design/a11y-audit.md`), fixed what the audit found, and added a guard (`tests/e2e/a11y.spec.ts`).

## Decisions

### 1. Keyboard model

- **Orbit:** one tab stop, the visually hidden `listbox "Planets"` (the DOM mirror). The canvas draws the focus ring; the mirror is exempt from the indicator check by the `data-drawn-focus` marker. Arrow keys move, Enter launches, Shift+F10 opens the planet menu, `/` opens the palette.
- **Layers close one at a time.** Esc closes the topmost layer (menu, card, palette, Settings) and returns focus to the control that opened it. Leaving the palette or Settings focuses the Planets list (`ui.store.focusOrbitOnReturn`).
- **Island** is entered with its hotkey. Keyboard focus inside the panel counts as input focus, so the island does not collapse on pointer leave. Tabs use a roving tabindex with arrows, Home, End.
- **Dock** is entered with `<prefix>+0` (new, with the optional slot hotkeys `+1..9`). The toolbar is one tab stop with arrows, Home, End; Shift+F10 or the menu key opens the item menu, which takes focus and walks with arrows; Esc closes only the menu or card, a second Esc releases the dock and returns the keyboard to the previous app.
- The pure helper `src/ui/a11y/roving.ts` holds the roving rules for new widgets.

### 2. Semantics

Names carry app name and state only, never window titles or process names of other apps. Palette results announce their count through a polite status. Toasts use always-mounted polite status and alert regions. Decorative icons are hidden, icon-only buttons are named (axe enforces it).

### 3. Timing

Non-error toasts dismiss after 6 s for pointer users and pause on hover and focus. Errors, and every toast while the last input was the keyboard, stay until dismissed (`src/ui/a11y/toastTiming.ts`).

### 4. Motion

One global rule shortens every CSS transition and animation to 1 ms when the OS asks for reduced motion or the in-app Motion setting is "reduced". The canvas tiers already stop drift. Per-window specs assert nothing is left running.

### 5. Forced colors (Windows high contrast)

CSS follows the browser's system colors. The WebGL canvas cannot, so `src/renderer/forcedColors.ts` builds a `RenderPalette` from Canvas, CanvasText, ButtonFace, ButtonText, Highlight and GrayText, resolved through a probe element. In this mode the palette is `flat`: the background layer draws one Canvas-colored texel and builds none of the galaxy textures (less memory, no motion), rings and names use CanvasText, urgency and focus use Highlight. The palette is rebuilt when forced colors, the color scheme or the contrast preference change. Hue never carries meaning alone: orbit names are text and are read from the mirror.

### 6. Zoom and text size

Supported: browser or WebView zoom to 200% of the smallest window (1024x640, so 512x320 CSS px) for Settings, palette, onboarding, island and dock: no clipped or overlapping text, scrolling allowed, scroll containers reachable (axe `scrollable-region-focusable`). Covered by `text-fit.spec.ts` (683x427@1.5 and 512x320@2) and the zoom tests in `a11y.spec.ts`.

### 7. Regression guard

`tests/e2e/a11y.spec.ts` (about 45 s in the normal run): axe and a Tab walk (names, visible focus, 3:1 indicator contrast, no positive tabindex) on 13 key surfaces in dark, light and forced colors; keyboard-path, reduced-motion and zoom tests. `A11Y_FULL=1` runs every surface; `A11Y_JSON=<dir>` writes findings and ARIA trees; `A11Y_SHOTS=<dir>` saves screenshots; `A11Y_AUDIT=1` reports instead of failing. Pure logic is unit-tested (`roving.test.ts`, `toastTiming.test.ts`, `forcedColors.test.ts`).

## Known gaps

- **Orbit hub at 150% to 200% zoom** (below 720 px wide): meeting rows overlap the overflow badge. The hub surfaces are excluded from the zoom runs. Content stays reachable through the Planets mirror and the palette. Fix needs a narrow-width hub layout.
- **Forced colors on the canvas** are verified in Chromium's emulation (screenshots in the maintainers' working screenshots (a curated set is in `docs/screenshots/`)), not on a real Windows contrast theme.
- **Real screen readers** were not run by the session; the owner checklist `docs/design/screen-reader-checklist.md` covers Narrator and NVDA.
- **Dock slot 0** can collide with another app's hotkey; it is reported like the other slot conflicts and the dock stays reachable by pointer.
- Linux (AT-SPI, high contrast) is M12.

## Consequences

Every action is keyboard reachable in all three windows; focus always has a place to return to; the canvas follows system colors; regressions in names, focus indicators and motion fail the Playwright run.
