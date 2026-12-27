# ADR-0038: App imagery fallback and local reminders

**Date**: 2026-12-25
**Status**: accepted (live Windows toast header, Focus Assist and sleep/resume remain manual verification checks)
**Deciders**: owner
**Source**: UI-8a brief, ADR-0028, ADR-0035, ADR-0037

## Context

Two things in the shell were weak. App icons looked wrong on some themes (black silhouettes on a dark ring, near-empty
tiles, a tiny generic glyph while an icon loaded) and the planets had no fallback when an icon was missing. The Tasks tab
had a due-date field but nothing that told the user when a task was due.

## Decision

### App imagery

- **One path.** `src/shared/appImage/` classifies an icon from its pixels, picks a backing disc, and when the icon is
  unusable (or the user asks) draws a deterministic generated planet. Every surface that shows an app uses it: the orbit
  planets (through the Pixi atlas), the bottom dock, the active-app pill, the first-run picker and Settings > Orbit apps.
  The island Workbench and Search lists show glyph icons only and do not use app images.
- **Diagnosis.** A read-only survey of 350 installed apps found 344 usable icons, 4 bitmaps with no alpha channel and 2
  near-uniform tiles, and no extraction failure. The extractor was mostly fine. The black and uniform results came from
  the renderer tinting every app icon with the text colour, and from dark or light silhouettes with no backing. Fixes:
  no tint or filter on icon sprites, a backing disc chosen from mean luminance so the icon keeps at least 3:1 against it,
  and in `apps.rs` a black-background clean-up for opaque bitmaps (flood fill from the border, only when the border is
  nearly all black) plus un-premultiplying and treating all-zero alpha as opaque.
- **Planets.** Ten archetypes at 128 px, seeded from the stable app id, cached in the atlas. 100 apps cost 6.5 MB, under
  the 24 MB background-texture budget (a test holds the number).
- **Setting.** `appImages`: Auto (default), Always icons, Always planets, in Settings > Appearance.
- **Not built.** An `SHGetFileInfo` fallback and packaged-app manifest logo resolution. The survey showed no extraction
  failures, so neither was needed and both remain deferred.

### Local reminders

- **Data.** Migration `0008_todo_reminders.sql` adds `remind_at` and `notified_at` (UTC milliseconds, nullable, checked
  positive) to local tasks, plus a partial index of waiting reminders. Only tasks on this PC have reminders; Google lists
  do not, and the Tasks tab says so.
- **Scheduler.** `src-tauri/src/reminders/plan.rs` is a pure function from (now, waiting reminders, cause) to what to
  deliver and how long to wait. `service.rs` reads the database, delivers and records, and arms **one** timer for the
  next reminder; nothing polls. It re-plans when the task list changes, after a wake or unlock (a hook in the shell's
  `refresh_after_wake`), at start, and at least once an hour so a changed system clock is noticed. A reminder that is more
  than two minutes late at a start, wake or clock change is "missed" and counted in one summary ("2 reminders were
  missed") instead of a burst. At most five alerts show at once; the rest join one summary. The clock, database and
  notifier are injected; the tests use a fake clock and a fake notifier, so no test can fire a real notification.
- **Delivery.** Two channels. (1) A Windows toast, through the `windows` crate's `UI_Notifications` (features added:
  `Data_Xml_Dom`, `UI_Notifications`; no new dependency, so `cargo deny` and the notices are unchanged). The tauri
  notification plugin was not chosen: it is another dependency and capability to review, and on Windows it shows the
  toast through the same API. A release build registers the app's name under
  `HKCU\Software\Classes\AppUserModelId\app.orbitos.shell` (a display name only, no path) so the toast reads "Orbit OS".
  A debug build is not installed, so its toasts use PowerShell's id and show that name. (2) An in-island alert that does
  not depend on the toast: the pill gets a heavier edge and a "N due" badge, the Tasks row shows "Due now" with Done and
  Snooze 10 min, and the change is announced politely. This works while Focus Assist hides toasts. Linux has a stub
  notifier (the in-island alert still works); a freedesktop notification is not built.
- **Privacy.** A task title may appear in a toast and in the island. It is never logged: logs carry counts only.
- **IPC.** Two new commands, `todos_set_reminder` and `todos_snooze`, and a `remindAt` argument on `todos_create`, all in
  the island window's capability only, behind the window-label guard. The allowlist snapshot test is updated on purpose
  (99 commands: main 52, island 42, dock 13).
- **Time.** Presets are worked out in the user's local zone when the task is added ("Tomorrow morning" is 09:00 on the
  wall clock across a daylight saving change); stored times are instants. The UI refuses a time that has passed, and so
  does the core.

## Consequences

- A user who turns off toasts in Windows still sees every reminder in the island.
- Reminders are lost if the app is not running when they come due, but they are reported once as missed at the next start.
- The scheduler holds one timer and wakes at most hourly when idle with waiting reminders; with none it sleeps until
  something changes.
- Per-frame solving of ring names costs slightly more CPU than the old every-12-frames cadence and is verified against
  the frame and resting CPU budgets via `pnpm perf:orbit` and `scripts/measure-release.mjs`.

## Addendum (FIX-1, 2026-12-26)

TEST-1 revealed that every icon on the bottom dock rendered as a broken-image placeholder in release builds on both themes
while the orbit icons rendered normally.

- **Root cause.** `src-tauri/tauri.conf.json` sets CSP `img-src 'self' data:` (excluding `blob:`). The orbit draws
  `composeAppImage().canvas` directly into a PixiJS texture, whereas `src/shared/appImage/appImageUrl.ts` previously
  encoded DOM surfaces via `canvas.toBlob` + `URL.createObjectURL` (`blob:` URLs), which WebView2 blocked under CSP.
  Additionally, `DockApp` and `DockCard` rendered raw `<img>` elements via `useDockIcons` rather than the shared
  `AppImage` component and had no `onError` fallback.
- **Fix.** `appImageUrl.ts` now produces `data:image/png;base64,...` URLs via `canvas.toDataURL('image/png')` (matching
  the existing strict CSP with zero CSP loosening and zero capability changes; `dock.json` already held `allow-icon-get`
  and `allow-settings-get`). `AppImage` now handles `onError` by swapping immediately to a deterministic generated planet
  `data:` URL (`planetFallbackUrl`), and `DockApp`/`DockCard` now render through `AppImage` directly so orbit, dock,
  window cards, active-app pill, onboarding and Settings share one path. Unit tests in `capabilities.test.ts` assert both
  CSP `img-src` compatibility and per-window capability coverage for every `AppImage` consumer.
