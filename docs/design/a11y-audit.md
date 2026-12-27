# Accessibility audit (M10c-2)

Standard: WCAG 2.2 AA. Date: 2026-12-23. Method: axe-core 4.14 (wcag2a/aa/21a/21aa/22aa and best-practice rules) and a scripted Tab walk on every surface in dark, light and forced-colors mode (`tests/e2e/a11y.spec.ts`, `A11Y_FULL=1` for the full matrix); keyboard-path tests that drive a flow with the keyboard only and check where focus ends up; code reading of the focus and ARIA patterns; screenshots in the maintainers' working screenshots (a curated set is in `docs/screenshots/`). No screen reader was available to the session, so speech is checked through the accessibility tree (ARIA snapshots) and the owner checklist in `docs/design/screen-reader-checklist.md`.

## Surfaces covered

Main window (orbit with the DOM mirror, overlay hub, palette, Settings, onboarding, empty and error states), island (collapsed pill, expanded; Workbench, Agenda, Search, Notes, Todo tabs, empty, loading and error states), dock (items, running-window card, context menu, hover and auto-hide states, thin hint), context menus, toasts.

## What passed with no change

| Area | Result |
|---|---|
| axe-core, all surfaces, all three modes | No violations, before and after the fixes. |
| Planet mirror | `listbox "Planets"` with `aria-activedescendant`; each option is named "Build, favorites, badge 1, urgent": app name and state only, no window titles. |
| Island tab pattern | `tablist`, `tab`, `tabpanel`, roving tabindex, ArrowLeft/Right, Home, End. |
| Palette combobox | `role=combobox`, `aria-controls`, `aria-activedescendant`, listbox options with `aria-selected`, filters with `aria-pressed`. |
| Dock toolbar | One tab stop, arrows and Home/End roving. |
| Toast live regions | Polite `role=status` and `role=alert` regions are always mounted. |
| Target size (2.5.8) | The text-fit spec already enforces 24 px. |
| Contrast (1.4.3, 1.4.11) | Token pairs are checked by `check-tokens`; axe contrast is clean in dark and light. |

## Findings

Severity: **serious** blocks a task for keyboard or screen-reader users; **moderate** makes it hard; **minor** is polish.

| ID | Surface | WCAG | Severity | Finding | Status |
|---|---|---|---|---|---|
| A11Y-01 | Dock | 2.1.1 | serious | The dock toolbar could not be reached with the keyboard at all: the window never takes focus by itself and only the opt-in slot hotkeys (1 to 9) existed. | Fixed: `<prefix>+0` moves the keyboard into the dock (Rust `activate_slot(0)` calls `focus_input`; the toolbar then focuses its current item). Registered with the other slot hotkeys, reported as a conflict if taken. Test: `hotkeys.rs` and the dock keyboard specs. Settings copy updated. |
| A11Y-02 | Island | 2.4.3, 3.2.1 | serious | The island collapsed on pointer leave while keyboard focus was on a tab or button (only text inputs registered focus). | Fixed: focus entering the panel by keyboard calls the existing `focusInput()`, so the island stays open until Esc or the collapse button. Test: "island stays open with focus inside". |
| A11Y-03 | Dock context menu | 2.1.1, 2.4.3, 4.1.2 | serious | Opening the menu with Shift+F10 did not move focus into it, had no arrow-key navigation, and Esc closed the menu and released the dock in one press. | Fixed: first item takes focus, ArrowUp/Down/Home/End/Tab move, Esc closes only the menu and returns focus to the item; a second Esc releases the dock. |
| A11Y-04 | Dock window card | 2.1.1, 2.4.3 | serious | The multi-window card opened without focus and Esc did not return to the item. | Fixed: the first "Focus ..." button takes focus when opened by keyboard; Esc closes the card and refocuses the item. |
| A11Y-05 | Main window | 2.4.3 | serious | After the palette or Settings closed, focus fell to the body instead of the orbit. | Fixed: `ui.store.focusOrbitOnReturn` set by navigating back to the orbit; `OrbitView` focuses the Planets listbox once. Tests: palette Esc, Settings Back. |
| A11Y-06 | Palette | 4.1.3 | moderate | No announcement of the result count while typing. | Fixed: visually hidden `role=status` "N results" or "No matching planets". |
| A11Y-07 | Island pill | 1.4.11, 2.4.13 | moderate | Focus ring measured 1.85:1 in dark because it was drawn outside the pill on a transparent window. | Fixed: ring drawn inside the pill (negative offset), measured against the pill surface. Probe now measures inside rings against the element itself. |
| A11Y-08 | Toasts | 2.2.1 | moderate | Non-error toasts dismissed after 6 s even for keyboard users, who cannot pause by hover. | Fixed: `toastLifetimeMs(tone, keyboardUser)`; errors and every toast shown to a keyboard user persist. Pointer users keep 6 s with hover and focus pause. Unit-tested. |
| A11Y-09 | Whole app | 2.3.3 | moderate | Hover and colour transitions (120 ms) still ran under `prefers-reduced-motion`. | Fixed: one global rule (OS preference and the in-app Motion setting) shortens every transition and animation to 1 ms. Per-window specs assert no CSS motion is left. |
| A11Y-10 | Orbit canvas | 1.4.11, 1.4.3, forced colors | serious | The WebGL canvas ignored forced colors: galaxy background, hue-coded rings. | Fixed: `src/renderer/forcedColors.ts` resolves Canvas, CanvasText, ButtonFace, ButtonText, Highlight, GrayText through a probe element; rings, names, planets in system colors, urgency in Highlight; background is a flat Canvas fill with no galaxy textures built (memory goes down, not up); re-resolved when forced colors or the system colors change. |
| A11Y-11 | Palette results | 1.4.4, 1.4.10 | moderate | At 150% and 200% zoom of the smallest window, long result titles were cut by an ellipsis with no full text. | Fixed: `title` on title and subtitle. |
| A11Y-12 | Orbit hints | 1.4.10 | minor | At 200% zoom of 1024x640 the "Connect Google Calendar" hint sat on the search bar. | Fixed: lifted above the bar under 720 px. |
| A11Y-13 | Orbit hub | 1.4.10 | moderate | At 200% zoom (512x320 CSS px) and 150% (683x427) the hub's meeting rows overlap the overflow badge. | **Deferred**: orbit geometry below the supported 1024x640 window; the surfaces are excluded from the zoom runs (see ADR-0032 known gaps). Content is still reachable through the Planets mirror and the palette. |
| A11Y-14 | Planets mirror | 2.4.7 | none | The probe flagged the visually hidden Planets listbox as having no visible indicator. | By design: the canvas draws the focus ring. The mirror root is marked `data-drawn-focus` and the probe skips it. |
| A11Y-15 | Canvas planets, forced colors | 1.4.1 | minor | Under forced colors the planet glow and status dots use Highlight; hue no longer separates orbits. | Accepted: orbit names are drawn as text and read from the mirror. |

## Counts

Found 14 defects (serious 6, moderate 6, minor 2) plus one by-design note (A11Y-14). Fixed 12 (A11Y-01 to A11Y-12). Deferred 1 (A11Y-13, with reason). Accepted 1 (A11Y-15).
