// Pure model of the Tasks tab (UI-7b): one row shape for local and Google tasks, ordering, the due chip, and the
// optimistic changes the tab applies before the answer arrives. No React, DOM or Tauri imports, so it is unit tested.
import type { GoogleTaskRow, TodoItem } from '../../ipc/generated';
import { compareKeys, parseKey } from '../calendar/monthModel';
import type { DayKey } from '../calendar/monthModel';

export type TaskSource = { readonly kind: 'local' } | { readonly kind: 'google'; readonly listId: string };

export interface TaskRow {
  readonly id: string;
  readonly title: string;
  /** `YYYY-MM-DD` or null. */
  readonly due: DayKey | null;
  readonly done: boolean;
  /** When to remind, UTC milliseconds. Only tasks on this PC have one. */
  readonly remindAt: number | null;
}

export type DueTone = 'overdue' | 'today' | 'later';

export interface DueChip {
  readonly tone: DueTone;
  readonly label: string;
}

/** The day part of a stored due value, or null when it is empty or not a real day. */
export function normalizeDue(value: string | null | undefined): DayKey | null {
  const parsed = parseKey(value);
  if (!parsed) return null;
  const month = String(parsed.month).padStart(2, '0');
  const day = String(parsed.day).padStart(2, '0');
  return `${String(parsed.year).padStart(4, '0')}-${month}-${day}`;
}

export function rowFromTodo(item: TodoItem): TaskRow {
  return { id: item.id, title: item.text, due: normalizeDue(item.due), done: item.done, remindAt: item.remindAt ?? null };
}

export function rowFromGoogle(item: GoogleTaskRow): TaskRow {
  return { id: item.id, title: item.title, due: normalizeDue(item.due), done: item.done, remindAt: null };
}

/**
 * Open tasks first, the ones with a due day by that day, then those without a day in the order they came in.
 * Done tasks follow in their given order. The sort is stable and returns a new array.
 */
export function orderRows(rows: readonly TaskRow[]): TaskRow[] {
  const indexed = rows.map((row, index) => ({ row, index }));
  indexed.sort((a, b) => {
    if (a.row.done !== b.row.done) return a.row.done ? 1 : -1;
    if (!a.row.done) {
      if (a.row.due && b.row.due) {
        const byDay = compareKeys(a.row.due, b.row.due);
        if (byDay !== 0) return byDay;
      } else if (a.row.due || b.row.due) {
        return a.row.due ? -1 : 1;
      }
    }
    return a.index - b.index;
  });
  return indexed.map((entry) => entry.row);
}

export interface SplitRows {
  readonly open: readonly TaskRow[];
  readonly done: readonly TaskRow[];
}

export function splitRows(rows: readonly TaskRow[]): SplitRows {
  const ordered = orderRows(rows);
  return { open: ordered.filter((r) => !r.done), done: ordered.filter((r) => r.done) };
}

/** The label and urgency of a due day against today. Dates read in the user's locale, never as raw ISO text. */
export function dueChip(due: DayKey | null, today: DayKey, locale?: string): DueChip | null {
  const parsed = parseKey(due);
  if (!due || !parsed) return null;
  const date = new Date(Date.UTC(parsed.year, parsed.month - 1, parsed.day));
  const short = new Intl.DateTimeFormat(locale, { timeZone: 'UTC', day: 'numeric', month: 'short' }).format(date);
  const cmp = compareKeys(due, today);
  if (cmp === 0) return { tone: 'today', label: 'Today' };
  if (cmp < 0) return { tone: 'overdue', label: `Overdue, ${short}` };
  return { tone: 'later', label: short };
}

// ---- optimistic changes (each returns a new array, never edits the old one) -------------------------------------

export function withDone(rows: readonly TaskRow[], id: string, done: boolean): TaskRow[] {
  return rows.map((row) => (row.id === id ? { ...row, done } : row));
}

export function withoutRow(rows: readonly TaskRow[], id: string): TaskRow[] {
  return rows.filter((row) => row.id !== id);
}

/** Puts `row` where the server says it belongs: replaces the row with the same id, or appends a new one. */
export function withRow(rows: readonly TaskRow[], row: TaskRow): TaskRow[] {
  const exists = rows.some((r) => r.id === row.id);
  return exists ? rows.map((r) => (r.id === row.id ? row : r)) : [...rows, row];
}

/** What the user typed, cleaned up for sending: trimmed, and empty means "do nothing". */
export function cleanTitle(text: string, maxChars: number): string | null {
  const trimmed = text.trim();
  if (trimmed.length === 0) return null;
  return Array.from(trimmed).slice(0, maxChars).join('');
}

/** True when the title and day differ from the row, so an edit needs saving. */
export function isEdited(row: TaskRow, title: string, due: DayKey | null): boolean {
  return row.title !== title || row.due !== due;
}
