# ADR-0019: Unified orbital layout without modes

- **Status:** accepted
- **Date:** 2026-12-17
- **Supersedes:** Modes design in `the project plan §1.3` (Engineer / Business mode switch)

## Context

Orbit OS originally separated work into Engineer and Business modes, switching active provider sets, orbit lists, and hub readouts via a `mode` setting, a `mode_set` IPC command, and a tray submenu. In practice, engineers attend meetings and check tasks while coding, and switching modes hides half of the desktop context behind a manual toggle.

## Decision

Orbit OS has **no modes**. A single unified layout (`src/layout/unified.ts`) replaces `src/modes/`:

1. **Five center-out orbits:** `Now` (live sessions), `Projects` (git repos & folders), `Day` (calendar events & tasks, clock-positioned), `Tools` (apps), and `Skills`.
2. **Per-provider enablement only:** providers that are absent or not yet connected are skipped; empty orbits collapse and configurable empty orbits show a one-line setup hint linking to Settings (for example `"Connect Google Calendar"` on `Day`).
3. **Three-zone desktop shell (`src/features/shell/`):** left `Agenda` panel (Day timeline, next-up countdown, tasks), center orbit with clock-positioned Day ring, right `Workbench` panel (live Claude sessions, repositories, quick actions), plus a top status strip and bottom command bar. Side panels are controlled by a `panels` setting (`both | left | right | none`, automatically collapsing to orbit-only below `1100px` width).
4. **Backwards-compatible settings:** the removed `mode` setting key is listed as a legacy key in `src-tauri/src/store/settings.rs` and silently ignored on load so existing SQLite databases upgrade cleanly without crashing or raising warnings.

## Consequences

- `mode_set`, `src-tauri/src/mode.rs`, the tray Mode submenu, `src/modes/`, and `src/state/mode.store.ts` are removed.
- The hub displays both the next meeting with countdown and the active project with git state at once.
- `PlanetSpec` and `EnginePlanet` gain optional `startsAt` and `endsAt` (epoch ms) for clock-positioned orbits, with duration arcs and a `now` marker driven by injected wall-clock time.
