// The two places a task can live, behind one interface so that the Tasks tab does not care which it is talking to.
// "On this PC" is the local SQLite list; a Google list is read and, when the user allowed editing, written through
// the Rust core. The frontend never calls Google itself (one typed IPC boundary).
import { ipc } from '../../ipc/client';
import type { IpcResult } from '../../ipc/client';
import type { DayKey } from '../calendar/monthModel';
import { rowFromGoogle, rowFromTodo } from './tasksModel';
import type { TaskRow } from './tasksModel';

export interface TaskBackend {
  /** Stable key, so a hook can tell when the user switched lists. */
  readonly key: string;
  readonly list: (showCompleted: boolean) => Promise<IpcResult<readonly TaskRow[]>>;
  readonly create: (title: string, due: DayKey | null, remindAt: number | null) => Promise<IpcResult<TaskRow>>;
  readonly update: (id: string, title: string, due: DayKey | null) => Promise<IpcResult<TaskRow>>;
  readonly setDone: (id: string, done: boolean) => Promise<IpcResult<TaskRow>>;
  readonly remove: (id: string) => Promise<IpcResult<null>>;
  /** Only the list on this PC has reminders. */
  readonly snooze?: (id: string) => Promise<IpcResult<TaskRow>>;
  readonly supportsReminders: boolean;
  /** Called when the data changed behind the tab's back; returns the way to stop listening. */
  readonly subscribe?: (onChange: () => void) => Promise<() => void>;
}

function mapOk<A, B>(result: IpcResult<A>, map: (value: A) => B): IpcResult<B> {
  return result.ok ? { ok: true, value: map(result.value) } : result;
}

export const LOCAL_BACKEND: TaskBackend = {
  key: 'local',
  list: async () => mapOk(await ipc.todos.list(), (items) => items.map(rowFromTodo)),
  supportsReminders: true,
  create: async (title, due, remindAt) => mapOk(await ipc.todos.create(title, due, remindAt), rowFromTodo),
  snooze: async (id) => mapOk(await ipc.todos.snooze(id), rowFromTodo),
  update: async (id, title, due) => mapOk(await ipc.todos.update(id, title, due), rowFromTodo),
  setDone: async (id, done) => mapOk(await ipc.todos.toggle(id, done), rowFromTodo),
  remove: (id) => ipc.todos.delete(id),
  subscribe: (onChange) => ipc.events.onTodosChanged(onChange),
};

export function googleBackend(listId: string): TaskBackend {
  return {
    key: `google:${listId}`,
    supportsReminders: false,
    list: async (showCompleted) =>
      mapOk(await ipc.googleTasks.list(listId, showCompleted), (items) => items.map(rowFromGoogle)),
    create: async (title, due) => mapOk(await ipc.googleTasks.create(listId, title, due, null), rowFromGoogle),
    update: async (id, title, due) => mapOk(await ipc.googleTasks.update(listId, id, title, due), rowFromGoogle),
    setDone: async (id, done) => mapOk(await ipc.googleTasks.setDone(listId, id, done), rowFromGoogle),
    remove: (id) => ipc.googleTasks.delete(listId, id),
  };
}
