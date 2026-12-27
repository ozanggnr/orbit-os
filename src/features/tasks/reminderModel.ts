// Pure model of task reminders (UI-8a): the time-chip presets, the custom time check, how a time reads, and when a
// task counts as "due now". Times are UTC milliseconds; presets are worked out in the user's local time zone, so
// "Tomorrow morning" is 09:00 on the wall clock even across a daylight saving change. No React, DOM or IPC.

export const MINUTE_MS = 60_000;
export const SNOOZE_MINUTES = 10;

export type PresetId = 'in10' | 'in1h' | 'evening' | 'tomorrow';

export interface ReminderPreset {
  readonly id: PresetId;
  readonly label: string;
  readonly at: number;
}

export type CustomTime = { readonly ok: true; readonly at: number } | { readonly ok: false; readonly reason: 'empty' | 'invalid' | 'past' };

const EVENING_HOUR = 18;
const MORNING_HOUR = 9;

function atLocalHour(base: Date, dayOffset: number, hour: number): number {
  return new Date(base.getFullYear(), base.getMonth(), base.getDate() + dayOffset, hour, 0, 0, 0).getTime();
}

/** The quick choices, soonest first. "This evening" is left out once 18:00 is (almost) here or gone. */
export function presetTimes(nowMs: number): readonly ReminderPreset[] {
  const now = new Date(nowMs);
  const presets: ReminderPreset[] = [
    { id: 'in10', label: 'In 10 minutes', at: nowMs + 10 * MINUTE_MS },
    { id: 'in1h', label: 'In 1 hour', at: nowMs + 60 * MINUTE_MS },
  ];
  const evening = atLocalHour(now, 0, EVENING_HOUR);
  if (evening - nowMs > MINUTE_MS) presets.push({ id: 'evening', label: 'This evening', at: evening });
  presets.push({ id: 'tomorrow', label: 'Tomorrow morning', at: atLocalHour(now, 1, MORNING_HOUR) });
  return presets;
}

/** Reads the value of a `datetime-local` field (`YYYY-MM-DDTHH:mm`, local time) and refuses a time that has passed. */
export function parseLocalInput(value: string, nowMs: number): CustomTime {
  if (value.trim() === '') return { ok: false, reason: 'empty' };
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})$/.exec(value);
  if (!match) return { ok: false, reason: 'invalid' };
  const [year, month, day, hour, minute] = match.slice(1).map(Number) as [number, number, number, number, number];
  const date = new Date(year, month - 1, day, hour, minute, 0, 0);
  const real =
    date.getFullYear() === year && date.getMonth() === month - 1 && date.getDate() === day && date.getHours() === hour;
  // A time inside the skipped hour of a spring-forward day moves; that is not a real time on the wall clock.
  if (!real || Number.isNaN(date.getTime())) return { ok: false, reason: 'invalid' };
  const at = date.getTime();
  return at <= nowMs ? { ok: false, reason: 'past' } : { ok: true, at };
}

/** A value for the `min` of a `datetime-local` field: the current minute, local. */
export function localInputMin(nowMs: number): string {
  const d = new Date(nowMs);
  const pad = (n: number): string => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function dayNumber(ms: number): number {
  const d = new Date(ms);
  return Math.floor(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) / 86_400_000);
}

/** "18:00" today, "Tomorrow 09:00", or "Mon 5 Jan, 09:00". Always the user's locale and local time. */
export function formatReminder(atMs: number, nowMs: number, locale?: string): string {
  const time = new Intl.DateTimeFormat(locale, { hour: '2-digit', minute: '2-digit' }).format(atMs);
  const gap = dayNumber(atMs) - dayNumber(nowMs);
  if (gap === 0) return time;
  if (gap === 1) return `Tomorrow ${time}`;
  const day = new Intl.DateTimeFormat(locale, { weekday: 'short', day: 'numeric', month: 'short' }).format(atMs);
  return `${day}, ${time}`;
}

export interface Remindable {
  readonly done: boolean;
  readonly remindAt: number | null;
}

/** An open task whose reminder time has come. It stays "due now" until it is done, snoozed or its time is cleared. */
export function isDueNow(row: Remindable, nowMs: number): boolean {
  return !row.done && row.remindAt !== null && row.remindAt <= nowMs;
}

export function countDueNow(rows: readonly Remindable[], nowMs: number): number {
  return rows.filter((row) => isDueNow(row, nowMs)).length;
}

/** Milliseconds until the soonest reminder that has not come yet, or null when none waits. */
export function nextReminderIn(rows: readonly Remindable[], nowMs: number): number | null {
  let soonest: number | null = null;
  for (const row of rows) {
    if (row.done || row.remindAt === null || row.remindAt <= nowMs) continue;
    const wait = row.remindAt - nowMs;
    if (soonest === null || wait < soonest) soonest = wait;
  }
  return soonest;
}
