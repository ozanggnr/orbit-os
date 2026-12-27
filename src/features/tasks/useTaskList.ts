// State of one task list in the Tasks tab (UI-7b): loading, optimistic complete and delete with rollback, a delete
// that waits five seconds so it can be undone, and an error that keeps what the user typed. There is no offline queue:
// a change that fails is rolled back and the user can retry it.
import { useCallback, useEffect, useRef, useState } from 'react';
import type { IpcFailure } from '../../ipc/client';
import type { DayKey } from '../calendar/monthModel';
import type { TaskBackend } from './taskBackends';
import { withDone, withRow, withoutRow } from './tasksModel';
import type { TaskRow } from './tasksModel';

/** How long a deleted task can still be brought back. */
export const UNDO_WINDOW_MS = 5_000;

export type TaskPhase = 'loading' | 'ready' | 'error';

export interface TaskProblem {
  readonly code: IpcFailure['code'];
  readonly message: string;
  /** Runs the change again; absent for a failed load, which has its own reload. */
  readonly retry: (() => void) | null;
}

export interface TaskListState {
  readonly rows: readonly TaskRow[];
  readonly phase: TaskPhase;
  readonly problem: TaskProblem | null;
  /** The task that was just deleted and can still be restored. */
  readonly undoable: TaskRow | null;
  readonly saving: boolean;
  readonly reload: () => void;
  readonly add: (title: string, due: DayKey | null, remindAt?: number | null) => Promise<boolean>;
  readonly edit: (id: string, title: string, due: DayKey | null) => Promise<boolean>;
  readonly toggle: (row: TaskRow) => void;
  readonly snooze: (row: TaskRow) => void;
  readonly remove: (row: TaskRow) => void;
  readonly undoRemove: () => void;
  /** Sends a waiting delete now. Called when the tab closes, the island collapses or the list changes. */
  readonly flush: () => void;
  readonly dismissProblem: () => void;
}

interface Loaded {
  /** The backend these rows belong to; rows of another list are never shown. */
  readonly key: string;
  readonly rows: readonly TaskRow[];
  readonly phase: TaskPhase;
}

interface PendingDelete {
  readonly row: TaskRow;
  readonly timer: number;
  readonly run: () => Promise<void>;
}

interface Actions {
  readonly add: TaskListState['add'];
  readonly edit: TaskListState['edit'];
  readonly toggle: TaskListState['toggle'];
  readonly snooze: TaskListState['snooze'];
  readonly remove: TaskListState['remove'];
}

export function useTaskList(backend: TaskBackend, showCompleted: boolean): TaskListState {
  const [data, setData] = useState<Loaded>({ key: '', rows: [], phase: 'loading' });
  const [problem, setProblem] = useState<TaskProblem | null>(null);
  const [undoable, setUndoable] = useState<TaskRow | null>(null);
  const [saving, setSaving] = useState(false);
  const pending = useRef<PendingDelete | null>(null);
  const alive = useRef(true);
  const generation = useRef(0);
  const actions = useRef<Actions | null>(null);

  const current: Loaded = data.key === backend.key ? data : { key: backend.key, rows: [], phase: 'loading' };

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const patchRows = useCallback(
    (change: (rows: readonly TaskRow[]) => readonly TaskRow[]): void => {
      setData((d) => (d.key === backend.key ? { ...d, rows: change(d.rows) } : d));
    },
    [backend.key],
  );

  const fail = useCallback((error: IpcFailure, retry: (() => void) | null): void => {
    if (alive.current) setProblem({ code: error.code, message: error.message, retry });
  }, []);

  const load = useCallback((): Promise<void> => {
    generation.current += 1;
    const mine = generation.current;
    return backend.list(showCompleted).then((res) => {
      if (!alive.current || mine !== generation.current) return;
      if (!res.ok) {
        setData((d) => ({ key: backend.key, rows: d.key === backend.key ? d.rows : [], phase: 'error' }));
        fail(res.error, null);
        return;
      }
      const waiting = pending.current?.row.id;
      setData({ key: backend.key, rows: waiting ? withoutRow(res.value, waiting) : res.value, phase: 'ready' });
      setProblem(null);
    });
  }, [backend, showCompleted, fail]);

  const flush = useCallback((): void => {
    const waiting = pending.current;
    if (!waiting) return;
    window.clearTimeout(waiting.timer);
    pending.current = null;
    if (alive.current) setUndoable(null);
    void waiting.run();
  }, []);

  useEffect(() => {
    void load();
    let stop: (() => void) | undefined;
    let active = true;
    void backend
      .subscribe?.(() => void load())
      .then((off) => {
        if (active) stop = off;
        else off();
      })
      .catch(() => undefined);
    return () => {
      active = false;
      stop?.();
      flush();
    };
  }, [backend, load, flush]);

  const add = useCallback(
    async (title: string, due: DayKey | null, remindAt: number | null = null): Promise<boolean> => {
      setSaving(true);
      const res = await backend.create(title, due, remindAt);
      if (!alive.current) return false;
      setSaving(false);
      if (!res.ok) {
        fail(res.error, () => void actions.current?.add(title, due, remindAt));
        return false;
      }
      patchRows((rows) => withRow(rows, res.value));
      setProblem(null);
      return true;
    },
    [backend, fail, patchRows],
  );

  const edit = useCallback(
    async (id: string, title: string, due: DayKey | null): Promise<boolean> => {
      setSaving(true);
      const res = await backend.update(id, title, due);
      if (!alive.current) return false;
      setSaving(false);
      if (!res.ok) {
        fail(res.error, () => void actions.current?.edit(id, title, due));
        return false;
      }
      patchRows((rows) => withRow(rows, res.value));
      setProblem(null);
      return true;
    },
    [backend, fail, patchRows],
  );

  const toggle = useCallback(
    (row: TaskRow): void => {
      const next = !row.done;
      setProblem(null);
      patchRows((rows) => withDone(rows, row.id, next));
      void backend.setDone(row.id, next).then((res) => {
        if (!alive.current) return;
        if (res.ok) {
          patchRows((rows) => withRow(rows, res.value));
          return;
        }
        patchRows((rows) => withDone(rows, row.id, row.done));
        fail(res.error, () => actions.current?.toggle(row));
      });
    },
    [backend, fail, patchRows],
  );

  const snooze = useCallback(
    (row: TaskRow): void => {
      if (!backend.snooze) return;
      setProblem(null);
      void backend.snooze(row.id).then((res) => {
        if (!alive.current) return;
        if (res.ok) patchRows((rows) => withRow(rows, res.value));
        else fail(res.error, () => actions.current?.snooze(row));
      });
    },
    [backend, fail, patchRows],
  );

  const remove = useCallback(
    (row: TaskRow): void => {
      flush();
      setProblem(null);
      patchRows((rows) => withoutRow(rows, row.id));
      setUndoable(row);
      const run = async (): Promise<void> => {
        const res = await backend.remove(row.id);
        if (res.ok || !alive.current) return;
        patchRows((rows) => withRow(rows, row));
        fail(res.error, () => actions.current?.remove(row));
      };
      const timer = window.setTimeout(() => {
        pending.current = null;
        if (alive.current) setUndoable(null);
        void run();
      }, UNDO_WINDOW_MS);
      pending.current = { row, timer, run };
    },
    [backend, fail, flush, patchRows],
  );

  useEffect(() => {
    actions.current = { add, edit, toggle, snooze, remove };
  }, [add, edit, toggle, snooze, remove]);

  const undoRemove = useCallback((): void => {
    const waiting = pending.current;
    if (!waiting) return;
    window.clearTimeout(waiting.timer);
    pending.current = null;
    setUndoable(null);
    patchRows((rows) => withRow(rows, waiting.row));
  }, [patchRows]);

  const dismissProblem = useCallback((): void => setProblem(null), []);
  const reload = useCallback((): void => {
    setData((d) => ({ ...d, key: backend.key, phase: 'loading' }));
    void load();
  }, [backend.key, load]);

  return {
    rows: current.rows,
    phase: current.phase,
    problem,
    undoable,
    saving,
    reload,
    add,
    edit,
    toggle,
    snooze,
    remove,
    undoRemove,
    flush,
    dismissProblem,
  };
}
