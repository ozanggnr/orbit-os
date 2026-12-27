import { describe, expect, it } from 'vitest';
import type { GoogleTaskRow, TodoItem } from '../../ipc/generated';
import {
  cleanTitle,
  dueChip,
  isEdited,
  normalizeDue,
  orderRows,
  rowFromGoogle,
  rowFromTodo,
  splitRows,
  withDone,
  withRow,
  withoutRow,
} from './tasksModel';
import type { TaskRow } from './tasksModel';

const row = (id: string, due: string | null = null, done = false): TaskRow => ({ id, title: `t ${id}`, due, done, remindAt: null });

describe('rows from the two sources', () => {
  it('maps a local task and drops a due value that is not a day', () => {
    const todo: TodoItem = { id: 'a', text: 'Buy milk', done: false, createdAt: 1, source: 'local', due: '2026-12-24', remindAt: null, notifiedAt: null };
    expect(rowFromTodo(todo)).toEqual({ id: 'a', title: 'Buy milk', due: '2026-12-24', done: false, remindAt: null });
    expect(rowFromTodo({ ...todo, due: 'junk' }).due).toBeNull();
    expect(rowFromTodo({ ...todo, due: null }).due).toBeNull();
    expect(rowFromTodo({ ...todo, remindAt: 5 }).remindAt).toBe(5);
  });

  it('maps a Google task and keeps only the day of its due timestamp', () => {
    const google: GoogleTaskRow = {
      id: 'g',
      listId: 'L',
      title: 'Call',
      notes: null,
      due: '2026-12-24T00:00:00.000Z',
      done: true,
    };
    expect(rowFromGoogle(google)).toEqual({ id: 'g', title: 'Call', due: '2026-12-24', done: true, remindAt: null });
    expect(normalizeDue('2026-02-30')).toBeNull();
  });
});

describe('ordering', () => {
  it('puts open tasks first, dated ones by day, then undated in their given order', () => {
    const rows = [row('none1'), row('late', '2026-12-30'), row('done', '2026-01-01', true), row('none2'), row('soon', '2026-12-24')];
    expect(orderRows(rows).map((r) => r.id)).toEqual(['soon', 'late', 'none1', 'none2', 'done']);
  });

  it('does not change the array it was given and splits open from done', () => {
    const rows = [row('b', null, true), row('a')];
    const copy = [...rows];
    const split = splitRows(rows);
    expect(rows).toEqual(copy);
    expect(split.open.map((r) => r.id)).toEqual(['a']);
    expect(split.done.map((r) => r.id)).toEqual(['b']);
  });
});

describe('the due chip', () => {
  it('says Today, Overdue with the day, or the day', () => {
    expect(dueChip('2026-12-25', '2026-12-25', 'en-GB')).toEqual({ tone: 'today', label: 'Today' });
    expect(dueChip('2026-12-20', '2026-12-25', 'en-GB')).toEqual({ tone: 'overdue', label: 'Overdue, 20 Dec' });
    expect(dueChip('2026-12-31', '2026-12-25', 'en-GB')).toEqual({ tone: 'later', label: '31 Dec' });
    expect(dueChip(null, '2026-12-25')).toBeNull();
  });
});

describe('optimistic changes', () => {
  it('flips done on one row without touching the others or the original', () => {
    const rows = [row('a'), row('b')];
    const next = withDone(rows, 'a', true);
    expect(next.map((r) => r.done)).toEqual([true, false]);
    expect(rows[0]!.done).toBe(false);
  });

  it('removes a row and puts a returned row back where its id says', () => {
    const rows = [row('a'), row('b')];
    expect(withoutRow(rows, 'a').map((r) => r.id)).toEqual(['b']);
    expect(withRow(rows, { ...row('b'), title: 'new' }).map((r) => r.title)).toEqual(['t a', 'new']);
    expect(withRow(rows, row('c')).map((r) => r.id)).toEqual(['a', 'b', 'c']);
  });
});

describe('typed text', () => {
  it('trims, ignores blank input and cuts at the limit by characters, not bytes', () => {
    expect(cleanTitle('   ', 200)).toBeNull();
    expect(cleanTitle('  hi  ', 200)).toBe('hi');
    expect(cleanTitle('abcdef', 3)).toBe('abc');
    expect(cleanTitle('😀😀😀', 2)).toBe('😀😀');
  });

  it('knows when an edit changes something', () => {
    const base = row('a', '2026-12-24');
    expect(isEdited(base, 't a', '2026-12-24')).toBe(false);
    expect(isEdited(base, 't b', '2026-12-24')).toBe(true);
    expect(isEdited(base, 't a', null)).toBe(true);
  });
});
