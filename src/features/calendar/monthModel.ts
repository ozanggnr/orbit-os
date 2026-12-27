// Pure calendar model for the island's month view (UI-7b): the six-week matrix, the locale's first day of week,
// which events and tasks fall on which day, and the accessible name of a day. No React, DOM or Tauri imports.
// Days are plain `YYYY-MM-DD` strings; the only zone-aware step is turning an instant into its local day, and
// the zone is an argument (default: the machine's) so that tests can run the same code in several zones.
import type { GoogleEventItem, GoogleTaskItem, TodoItem } from '../../ipc/generated';

export type DayKey = string;
/** 0 = Sunday ... 6 = Saturday, as `Date.getDay()` counts. */
export type WeekdayIndex = 0 | 1 | 2 | 3 | 4 | 5 | 6;

export interface MonthDay {
  readonly key: DayKey;
  readonly day: number;
  readonly inMonth: boolean;
}

const DAY_MS = 86_400_000;
/// A span longer than this is clipped, so a hostile all-day event cannot cost a loop over centuries.
const MAX_SPAN_DAYS = 400;

// ---- day keys ------------------------------------------------------------------------------------------------

function pad(n: number, width = 2): string {
  return String(n).padStart(width, '0');
}

export function makeKey(year: number, month: number, day: number): DayKey {
  return `${pad(year, 4)}-${pad(month)}-${pad(day)}`;
}

/** Parses `YYYY-MM-DD` (or the date part of an ISO string); null when it is not a real calendar date. */
export function parseKey(text: string | null | undefined): { year: number; month: number; day: number } | null {
  if (!text || text.length < 10) return null;
  const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(text);
  if (!match) return null;
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  const check = new Date(Date.UTC(year, month - 1, day));
  if (check.getUTCFullYear() !== year || check.getUTCMonth() !== month - 1 || check.getUTCDate() !== day) return null;
  return { year, month, day };
}

function toUtc(key: DayKey): number {
  const p = parseKey(key);
  if (!p) return Number.NaN;
  return Date.UTC(p.year, p.month - 1, p.day);
}

function fromUtc(ms: number): DayKey {
  const d = new Date(ms);
  return makeKey(d.getUTCFullYear(), d.getUTCMonth() + 1, d.getUTCDate());
}

/** Calendar arithmetic on a day key; immune to clock changes because it never leaves UTC. */
export function addDays(key: DayKey, days: number): DayKey {
  return fromUtc(toUtc(key) + days * DAY_MS);
}

export function addMonths(key: DayKey, months: number): DayKey {
  const p = parseKey(key);
  if (!p) return key;
  const index = p.year * 12 + (p.month - 1) + months;
  const year = Math.floor(index / 12);
  const month = (index % 12) + 1;
  const last = new Date(Date.UTC(year, month, 0)).getUTCDate();
  return makeKey(year, month, Math.min(p.day, last));
}

export function weekdayOf(key: DayKey): WeekdayIndex {
  return new Date(toUtc(key)).getUTCDay() as WeekdayIndex;
}

export function compareKeys(a: DayKey, b: DayKey): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

const formatters = new Map<string, Intl.DateTimeFormat>();

/** The local calendar day of an instant in `zone` (default: the machine's zone). */
export function dayKeyOf(ms: number, zone?: string): DayKey {
  const id = zone ?? '';
  let fmt = formatters.get(id);
  if (!fmt) {
    fmt = new Intl.DateTimeFormat('en-CA', {
      ...(zone ? { timeZone: zone } : {}),
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
    });
    formatters.set(id, fmt);
  }
  const parts = fmt.formatToParts(new Date(ms));
  const get = (type: string): number => Number(parts.find((p) => p.type === type)?.value ?? 'NaN');
  return makeKey(get('year'), get('month'), get('day'));
}

// ---- first day of the week -----------------------------------------------------------------------------------

/// Locales (region part) whose week starts on Saturday or Sunday; every other region starts on Monday. Used only
/// when the engine has no `Intl.Locale` week information (older WebKitGTK builds).
const SATURDAY_START = new Set(['AE', 'AF', 'BH', 'DJ', 'DZ', 'EG', 'IQ', 'IR', 'JO', 'KW', 'LY', 'OM', 'QA', 'SD', 'SY']);
const SUNDAY_START = new Set([
  'AG', 'AS', 'AU', 'BD', 'BR', 'BS', 'BT', 'BW', 'BZ', 'CA', 'CN', 'CO', 'DM', 'DO', 'ET', 'GT', 'GU', 'HK', 'HN', 'ID', 'IL',
  'IN', 'JM', 'JP', 'KE', 'KH', 'KR', 'LA', 'MH', 'MM', 'MO', 'MT', 'MX', 'MZ', 'NI', 'NP', 'PA', 'PE', 'PH', 'PK', 'PR', 'PT',
  'PY', 'SA', 'SG', 'SV', 'TH', 'TT', 'TW', 'UM', 'US', 'VE', 'VI', 'WS', 'YE', 'ZA', 'ZW',
]);

interface WeekInfoLike {
  readonly firstDay: number;
}
interface LocaleWithWeek {
  readonly weekInfo?: WeekInfoLike;
  getWeekInfo?: () => WeekInfoLike;
  readonly region?: string;
  maximize(): LocaleWithWeek;
}

/** First day of the week for a locale: `Intl.Locale` week info when present, else a table by region. */
export function firstDayOfWeek(locale: string): WeekdayIndex {
  let loc: LocaleWithWeek;
  try {
    loc = new Intl.Locale(locale) as unknown as LocaleWithWeek;
  } catch {
    return 1;
  }
  const info = typeof loc.getWeekInfo === 'function' ? loc.getWeekInfo() : loc.weekInfo;
  if (info && Number.isInteger(info.firstDay)) {
    // Intl counts Monday = 1 ... Sunday = 7.
    return (info.firstDay % 7) as WeekdayIndex;
  }
  let region = loc.region;
  if (!region) {
    try {
      region = loc.maximize().region;
    } catch {
      region = undefined;
    }
  }
  if (region && SATURDAY_START.has(region)) return 6;
  if (region && SUNDAY_START.has(region)) return 0;
  return 1;
}

// ---- the month matrix ----------------------------------------------------------------------------------------

/** Six rows of seven days that cover `month` (1-12), starting on `weekStart`. */
export function monthMatrix(year: number, month: number, weekStart: WeekdayIndex): readonly (readonly MonthDay[])[] {
  const first = makeKey(year, month, 1);
  const lead = (weekdayOf(first) - weekStart + 7) % 7;
  const gridStart = addDays(first, -lead);
  const rows: MonthDay[][] = [];
  for (let r = 0; r < 6; r += 1) {
    const row: MonthDay[] = [];
    for (let c = 0; c < 7; c += 1) {
      const key = addDays(gridStart, r * 7 + c);
      const p = parseKey(key);
      row.push({ key, day: p?.day ?? 0, inMonth: p?.month === month && p.year === year });
    }
    rows.push(row);
  }
  return rows;
}

/** ISO 8601 week number (Monday-based weeks, week 1 holds the first Thursday) of a day. */
export function isoWeekNumber(key: DayKey): number {
  const utc = toUtc(key);
  const thursday = utc + (3 - ((weekdayOf(key) + 6) % 7)) * DAY_MS;
  const yearStart = Date.UTC(new Date(thursday).getUTCFullYear(), 0, 1);
  return Math.floor((thursday - yearStart) / (7 * DAY_MS)) + 1;
}

// ---- what falls on which day ---------------------------------------------------------------------------------

/** Every day an event covers, clipped to `[from, to]`. All-day end dates are exclusive. */
function eventSpan(event: GoogleEventItem, zone?: string): { first: DayKey; last: DayKey } | null {
  if (event.allDay) {
    if (!parseKey(event.startDate)) return null;
    const first = (event.startDate as string).slice(0, 10);
    const end = parseKey(event.endDate);
    const last = end ? addDays((event.endDate as string).slice(0, 10), -1) : first;
    return { first, last: compareKeys(last, first) < 0 ? first : last };
  }
  if (event.startsAt == null) return null;
  const endMs = event.endsAt != null && event.endsAt > event.startsAt ? event.endsAt - 1 : event.startsAt;
  return { first: dayKeyOf(event.startsAt, zone), last: dayKeyOf(endMs, zone) };
}

export function eventDays(event: GoogleEventItem, from: DayKey, to: DayKey, zone?: string): DayKey[] {
  const span = eventSpan(event, zone);
  if (span === null) return [];
  const { first, last } = span;
  const start = compareKeys(first, from) < 0 ? from : first;
  const stop = compareKeys(last, to) > 0 ? to : last;
  const days: DayKey[] = [];
  let cursor = start;
  for (let i = 0; i <= MAX_SPAN_DAYS && compareKeys(cursor, stop) <= 0; i += 1) {
    days.push(cursor);
    cursor = addDays(cursor, 1);
  }
  return days;
}

export interface DueTask {
  readonly id: string;
  readonly title: string;
  readonly done: boolean;
  readonly due: DayKey;
  readonly source: 'local' | 'google';
  /** Name of the Google list; null for local tasks. */
  readonly listTitle: string | null;
  /** Opaque id the Rust core opens through its link allowlist; null for local tasks. */
  readonly planetId: string | null;
  readonly openable: boolean;
}

/** Tasks that have a due day, from the local list and from Google. */
export function dueTasks(local: readonly TodoItem[], google: readonly GoogleTaskItem[]): DueTask[] {
  const out: DueTask[] = [];
  for (const t of local) {
    const due = t.due ? parseKey(t.due) : null;
    if (due) {
      out.push({
        id: t.id,
        title: t.text,
        done: t.done,
        due: makeKey(due.year, due.month, due.day),
        source: 'local',
        listTitle: null,
        planetId: null,
        openable: false,
      });
    }
  }
  for (const t of google) {
    const due = parseKey(t.due);
    if (due) {
      out.push({
        id: t.id,
        title: t.title,
        done: t.done,
        due: makeKey(due.year, due.month, due.day),
        source: 'google',
        listTitle: t.listTitle,
        planetId: t.planetId,
        openable: t.openable,
      });
    }
  }
  return out;
}

export interface DayContent {
  readonly events: readonly GoogleEventItem[];
  readonly tasks: readonly DueTask[];
}

function sortDayEvents(a: GoogleEventItem, b: GoogleEventItem): number {
  if (a.allDay !== b.allDay) return a.allDay ? -1 : 1;
  const sa = a.startsAt ?? Number.MAX_SAFE_INTEGER;
  const sb = b.startsAt ?? Number.MAX_SAFE_INTEGER;
  return sa - sb || a.title.localeCompare(b.title);
}

/** Groups events and due tasks by day inside `[from, to]`. Days with nothing are absent from the map. */
export function groupByDay(
  events: readonly GoogleEventItem[],
  tasks: readonly DueTask[],
  from: DayKey,
  to: DayKey,
  zone?: string,
): ReadonlyMap<DayKey, DayContent> {
  const eventMap = new Map<DayKey, GoogleEventItem[]>();
  for (const event of events) {
    for (const day of eventDays(event, from, to, zone)) {
      const list = eventMap.get(day);
      if (list) list.push(event);
      else eventMap.set(day, [event]);
    }
  }
  const taskMap = new Map<DayKey, DueTask[]>();
  for (const task of tasks) {
    if (compareKeys(task.due, from) < 0 || compareKeys(task.due, to) > 0) continue;
    const list = taskMap.get(task.due);
    if (list) list.push(task);
    else taskMap.set(task.due, [task]);
  }
  const out = new Map<DayKey, DayContent>();
  for (const day of new Set([...eventMap.keys(), ...taskMap.keys()])) {
    out.set(day, { events: (eventMap.get(day) ?? []).sort(sortDayEvents), tasks: taskMap.get(day) ?? [] });
  }
  return out;
}

// ---- display -------------------------------------------------------------------------------------------------

/** Month length in days. */
export function daysInMonth(year: number, month: number): number {
  return new Date(Date.UTC(year, month, 0)).getUTCDate();
}

/** Accessible name of a day cell, for example "Thursday 24 December 2026, 3 events, 1 task due". */
export function dayLabel(key: DayKey, content: DayContent | undefined, locale?: string): string {
  const p = parseKey(key);
  if (!p) return key;
  const date = new Date(Date.UTC(p.year, p.month - 1, p.day));
  const base = new Intl.DateTimeFormat(locale, {
    timeZone: 'UTC',
    weekday: 'long',
    day: 'numeric',
    month: 'long',
    year: 'numeric',
  }).format(date);
  const events = content?.events.length ?? 0;
  const tasks = content?.tasks.filter((t) => !t.done).length ?? 0;
  const parts = [base];
  if (events > 0) parts.push(`${events} ${events === 1 ? 'event' : 'events'}`);
  if (tasks > 0) parts.push(`${tasks} ${tasks === 1 ? 'task' : 'tasks'} due`);
  if (events === 0 && tasks === 0) parts.push('nothing planned');
  return parts.join(', ');
}

/** Month title, for example "December 2026". */
export function monthTitle(year: number, month: number, locale?: string): string {
  return new Intl.DateTimeFormat(locale, { timeZone: 'UTC', month: 'long', year: 'numeric' }).format(
    new Date(Date.UTC(year, month - 1, 1)),
  );
}

/** Narrow weekday names starting at `weekStart`, from the locale. */
export function weekdayNames(weekStart: WeekdayIndex, locale?: string, width: 'short' | 'narrow' = 'short'): string[] {
  const fmt = new Intl.DateTimeFormat(locale, { timeZone: 'UTC', weekday: width });
  // 2023-01-01 was a Sunday.
  return Array.from({ length: 7 }, (_, i) => fmt.format(new Date(Date.UTC(2023, 0, 1 + ((weekStart + i) % 7)))));
}

/** Keyboard moves in the grid: arrows by day and week, PageUp/PageDown by month, Home/End to the week's ends. */
export function moveFocus(key: DayKey, press: string, weekStart: WeekdayIndex, shift = false): DayKey | null {
  const offset = (weekdayOf(key) - weekStart + 7) % 7;
  switch (press) {
    case 'ArrowLeft':
      return addDays(key, -1);
    case 'ArrowRight':
      return addDays(key, 1);
    case 'ArrowUp':
      return addDays(key, -7);
    case 'ArrowDown':
      return addDays(key, 7);
    case 'PageUp':
      return addMonths(key, shift ? -12 : -1);
    case 'PageDown':
      return addMonths(key, shift ? 12 : 1);
    case 'Home':
      return addDays(key, -offset);
    case 'End':
      return addDays(key, 6 - offset);
    default:
      return null;
  }
}
