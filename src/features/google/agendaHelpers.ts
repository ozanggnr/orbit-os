// Pure now-marker, last-updated and event-time formatting for the Calendar tab (M9, UI-7b).
// Zero React, DOM, Pixi, or Tauri imports; injected clock for deterministic tests.
import type { GoogleEventItem } from '../../ipc/generated';

/** True when a timed event is currently in progress at `nowMs`. */
export function isEventHappeningNow(event: GoogleEventItem, nowMs: number): boolean {
  if (event.allDay || event.startsAt == null) return false;
  const end = event.endsAt ?? event.startsAt + 30 * 60_000;
  return nowMs >= event.startsAt && nowMs <= end;
}

/** Formats a short relative update label from `lastUpdatedMs` and injected `nowMs`. */
export function formatLastUpdated(lastUpdatedMs: number | null | undefined, nowMs: number): string {
  if (lastUpdatedMs == null) return 'Never synced';
  const diffSec = Math.max(0, Math.floor((nowMs - lastUpdatedMs) / 1_000));
  if (diffSec < 60) return 'Updated just now';
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `Updated ${diffMin}m ago`;
  const diffHr = Math.floor(diffMin / 60);
  if (diffHr < 24) return `Updated ${diffHr}h ago`;
  return `Updated ${Math.floor(diffHr / 24)}d ago`;
}

/** Formats a timed event's range in local time, or `All day`. */
export function formatEventTime(event: GoogleEventItem): string {
  if (event.allDay || event.startsAt == null) return 'All day';
  const opts: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit' };
  const start = new Date(event.startsAt).toLocaleTimeString([], opts);
  if (event.endsAt == null) return start;
  return `${start} – ${new Date(event.endsAt).toLocaleTimeString([], opts)}`;
}
