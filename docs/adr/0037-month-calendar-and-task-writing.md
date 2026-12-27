# ADR-0037: Month calendar, local and Google tasks, opt-in Google Tasks writing

**Date**: 2026-12-25
**Status**: accepted (real Google consent and writes are manual verification checks)
**Deciders**: owner
**Source**: UI-7b brief, ADR-0027 (extended here), ADR-0036, the UI-7b design options (maintainer working notes)

## Context

ADR-0027 made the Google providers strictly read-only. The island's Agenda was a grouped list and the Todo tab handled
local items only, with Google tasks shown read-only. Users want a month view and to manage Google tasks without leaving
Orbit OS, and everything must still work with no Google account.

## Decision

- **Tabs.** Agenda is now labelled Calendar and Todo is labelled Tasks. The stored tab ids (`agenda`, `todo`) and test
  ids do not change, so saved settings keep working. No new tabs. Both tabs are lazy-loaded.
- **Calendar.** A month grid (role grid, roving tab index, arrows, PageUp/PageDown, Home/End, Enter, cell names that say
  what is on the day) with the selected day's events and due tasks beside it. The date logic is pure TypeScript
  (`monthModel.ts`) with no network calls of its own. The event window stays -45/+75 days; a month outside it says so.
- **Local tasks** gain an optional due date (migration `0007_todo_due.sql`) and an update command.
- **Google Tasks writing is opt-in.** The setting `google_task_editing` ("Allow editing tasks") is off by default.
  Turning it on makes Orbit OS request the `tasks` scope with `include_granted_scopes`, so existing read access is
  kept. The scope string Google returned is the truth (`google_scopes` setting): a write needs Connected, the switch on
  and the write scope granted. Google lets the user untick the scope; then the UI stays read-only and says why.
- **Write rules (Rust only).** Pinned endpoints on `tasks.googleapis.com`; list and task ids must match
  `[A-Za-z0-9_-]{1,128}`; title at most 1024 and notes at most 8192 characters; due dates are date-only; at most 30
  writes per minute; 429 and 5xx pause writing; a 403 maps to `needsScope`. Titles, notes and ids are never logged.
  The frontend still never calls Google; it uses six new commands, allowed only in the island and main windows.
- **Going back.** Turning the switch off stops writes at once. Because Google keeps the broader grant on the token, the
  Settings page offers "Reconnect with read-only access" (disconnect, then connect with read scopes only).
- **Undo.** Delete is optimistic with a five-second undo; the real delete runs when the window closes, the island
  collapses, the list changes or the view unmounts. A failed write rolls the row back and shows a retryable message.

## Consequences

- Release builds still hold no Google client (ADR-0036); the new scope is requested only after the user opts in.
- ADR-0027's "strictly read-only" now reads: read-only by default; Tasks writing only after opt-in and consent.
  Calendar stays read-only with no option to change that.
- Automated tests use a fake local server through a `cfg(test)` base URL; there is no runtime bypass. Real Google
  writes are manual checks in the maintainers' handoff notes.
