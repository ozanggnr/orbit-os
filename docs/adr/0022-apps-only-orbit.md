# ADR-0022: Apps-only orbital rings, favorites, and auto-add

- **Status:** accepted
- **Date:** 2026-12-19
- **Builds on:** ADR-0019 (Unified orbital layout without modes)

## Context

In M8b-1/M8b-2 the unified orbital layout placed every provider (Claude sessions, Git repos, folders, Calendar events, tasks, local apps, and 591 skills) onto five orbital rings. In real use, mixing transient text lists (dozens of sessions, repos, and hundreds of skills) onto circular icon rings creates visual clutter and turns the orbit into an uncurated dump rather than a fast visual launcher.

## Decision

1. **Orbit planets are apps only (`providerId === "apps"`).**
   - Center-out orbits in `src/layout/unified.ts`:
     - **`Favorites`** (`slots`): user-selected apps that always take priority on the inner ring.
     - **`Frequent`** (`slots`): apps automatically promoted by launch frequency from Orbit.
     - **`Day`** (`clock`, `arcsOnly: true`): an arcs-only clock ring rendering hour ticks, the luminous `now` marker, and timed event duration arcs with hover tooltips — **zero planets** are placed on `Day`.
   - Non-app planets (Git repos, Claude sessions, skills, folders, Calendar events, Tasks) remain in the Zustand store (`usePlanetsStore`) so the command palette (`/`), the dual-readout Hub, and optional side panels keep full access to them. A pure membership filter (`selectOrbitPlanets` in `src/layout/unified.ts`) ensures only selected app planets reach the orbit engine; overflow `"+N"` indicators apply only to app orbits.

2. **Storage (`0003_orbit_apps.sql`, `src-tauri/src/store/orbit_apps.rs`).**
   - Dedicated tables (`app_favorites`, `app_launches`, `app_auto_added`) rather than overloading `planet_pins`.
   - Justification: slot pinning and hiding (`planet_pins`) are orthogonal to ring membership. Separating them allows a user to pin a Favorite or Frequent app to a specific slot, hide an app without losing its launch history semantics, or run `layout_reset` without wiping Favorites.
   - All three tables enforce `planet_id GLOB 'apps:?*'` via SQLite `CHECK` constraints, mirrored by Rust input validation (`validate_app_id`).
   - IPC commands: `planet_favorite`, `planet_unfavorite`, `orbit_set_favorites`, `orbit_reset_auto_apps`, and `planet_mark_seen`. All validate input in Rust and accept no paths or launch arguments from the frontend.

3. **Auto-add rules, cap, and explicit limitations.**
   - Settings keys: `maxPlanets` (integer, default `24`, valid range `8..=40`) and `autoAdd` (boolean, default `true`).
   - Promotion: an app joins `Frequent` when it has **at least 3 launches from Orbit within the last 14 days**, counted on `planet_activate` (from the orbit, command palette, or panels).
   - Eviction: an auto-added app leaves `Frequent` after **30 days unused**.
   - Priority & cap: Favorites count toward `maxPlanets` and always win. If Favorites fill or exceed `maxPlanets`, zero auto-added apps appear, and Settings → Orbit apps displays an explicit explanation.
   - Ranking: eligible auto-added candidates are ranked by the existing usage weight with recency decay (`usage::weight`), deterministically tie-broken by `last_used` and `planet_id` using an injected clock in pure tests (`select_orbit_apps`).
   - One-time `"new"` marker: newly auto-added apps enter using the existing presence animation and display a small violet dot until the user hovers them (`planet_mark_seen`).
   - Hiding: hiding an app via `planet_hide` removes it from the orbit using the existing hide semantics (and excludes it from `Favorites`/`Frequent` until unhidden in Settings).
   - **Known limitation:** launches made outside Orbit OS (Start Menu, taskbar, desktop shortcuts, terminal) are invisible to Orbit and do not increment `app_launches`. This is documented directly in the Settings description.

4. **First-run onboarding and Settings.**
   - First-run onboarding adds Step 2 after autostart consent: **"Choose your apps"**, a searchable multi-select grid of detected apps with lazy-loaded icons for visible rows only (showing placeholders while icon extraction runs) and a **Skip** option (an empty orbit displays the hub empty state and auto-add begins automatically).
   - Settings adds an **"Orbit apps"** section with the `maxPlanets` range slider (`8–40`), `autoAdd` toggle, cap-reached notice, Favorites add/remove list, and **"Reset auto-added apps"** button (which clears `app_auto_added` and `app_launches` while preserving Favorites).

5. **Side panels default to `none` (island tabs upcoming).**
   - The `panels` setting default changes from `both` to `none` so the desktop opens onto the clean app-only orbit and interactive galaxy.
   - The `AgendaPanel` and `WorkbenchPanel` components and the `panels` setting remain intact for now; **island tabs in the upcoming UI-2 milestone will replace the side panels.** The hub retains both readouts (Next meeting + Active project) until that change.

## Consequences

- The orbit scene carries at most `maxPlanets` (default 24, max 40) app planets plus Day ring duration arcs, keeping layout uncluttered and frame times well within budget.
- Every other provider item remains one `/` keystroke away in the command palette and in the Hub/panels.
- All new SQLite tables migrate inside a transaction (`0003_orbit_apps.sql`, idempotent from fresh DB and from `0002`), and existing databases upgrade seamlessly.
