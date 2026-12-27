// Tasks tab (UI-7b, simplified in UI-8a): one input, a reminder chip and a list. Tasks on this PC work with no account
// and can remind. Google lists sit in a small source menu that appears only when Google is connected; Google tasks can
// be changed only after the user turned on "Allow editing tasks" in Settings and Google granted it.
import { useCallback, useEffect, useMemo, useState } from 'react';
import type { FormEvent, ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import type { GoogleStatusSnapshot, GoogleTaskList } from '../../ipc/generated';
import { useMinuteNow } from '../../shared/useMinuteNow';
import { CheckSquare, Plus } from '../../ui/icons';
import { MAX_TODO_CHARS } from '../island/islandMachine';
import { IslandErrorState, IslandSkeleton } from '../island/tabs/IslandStates';
import { dayKeyOf } from '../calendar/monthModel';
import type { DayKey } from '../calendar/monthModel';
import type { TaskRow } from './tasksModel';
import { LOCAL_BACKEND, googleBackend } from './taskBackends';
import { TASKS_COPY } from './copy';
import { TaskRowItem } from './TaskRowItem';
import { CUSTOM_REMINDER, NO_REMINDER, ReminderSelect } from './ReminderSelect';
import type { ReminderChoice } from './ReminderSelect';
import { countDueNow, formatReminder, parseLocalInput, presetTimes } from './reminderModel';
import { cleanTitle, splitRows } from './tasksModel';
import { useTaskList } from './useTaskList';
import styles from './TasksTab.module.css';

/** Google accepts titles up to 1024 characters; the local list keeps its own shorter limit. */
const GOOGLE_TITLE_MAX = 1024;
const LOCAL_CHOICE = 'local';

export interface TasksTabProps {
  readonly googleStatus: GoogleStatusSnapshot | null;
  readonly expanded: boolean;
  readonly onFocusInput: () => void;
  readonly onOpenAccounts: () => void;
  readonly onEscapeGuard: (guard: (() => boolean) | null) => void;
}

function useGoogleLists(connected: boolean): { lists: readonly GoogleTaskList[]; failed: boolean } {
  const [lists, setLists] = useState<readonly GoogleTaskList[]>([]);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (!connected) return undefined;
    let active = true;
    void ipc.googleTasks.lists().then((res) => {
      if (!active) return;
      setFailed(!res.ok);
      setLists(res.ok ? res.value : []);
    });
    return () => {
      active = false;
    };
  }, [connected]);
  // Disconnecting hides the lists at once, without a state update inside the effect.
  return connected ? { lists, failed } : { lists: [], failed: false };
}

interface AddBarProps {
  readonly saving: boolean;
  readonly maxChars: number;
  readonly withReminder: boolean;
  readonly onFocusInput: () => void;
  readonly onAdd: (title: string, due: DayKey | null, remindAt: number | null) => Promise<boolean>;
  readonly onAnnounce: (message: string) => void;
}

function AddBar({ saving, maxChars, withReminder, onFocusInput, onAdd, onAnnounce }: AddBarProps): ReactElement {
  const [text, setText] = useState('');
  const [choice, setChoice] = useState<ReminderChoice>(NO_REMINDER);
  const [custom, setCustom] = useState('');
  const [error, setError] = useState<string | null>(null);
  const nowMs = useMinuteNow();

  const reminderTime = (): { readonly ok: true; readonly at: number | null } | { readonly ok: false } => {
    // The time is worked out when the task is added, so "In 10 minutes" means ten minutes from the click.
    const now = Date.now();
    if (!withReminder || choice === NO_REMINDER) return { ok: true, at: null };
    if (choice === CUSTOM_REMINDER) {
      const parsed = parseLocalInput(custom, now);
      if (parsed.ok) return { ok: true, at: parsed.at };
      setError(parsed.reason === 'past' ? TASKS_COPY.pastTime : parsed.reason === 'empty' ? TASKS_COPY.emptyTime : TASKS_COPY.pastTime);
      return { ok: false };
    }
    const preset = presetTimes(now).find((p) => p.id === choice);
    return { ok: true, at: preset ? preset.at : null };
  };

  const submit = async (event: FormEvent): Promise<void> => {
    event.preventDefault();
    const title = cleanTitle(text, maxChars);
    if (title === null) return;
    const when = reminderTime();
    if (!when.ok) return;
    setError(null);
    // What was typed stays in the field until the task is really saved, so a failure loses nothing.
    if (await onAdd(title, null, when.at)) {
      setText('');
      setChoice(NO_REMINDER);
      setCustom('');
      if (when.at !== null) onAnnounce(TASKS_COPY.remindersSet(formatReminder(when.at, Date.now())));
    }
  };
  return (
    <form className={styles['addBar']} noValidate onSubmit={(e) => void submit(e)}>
      <input
        type="text"
        className={styles['textInput']}
        aria-label={TASKS_COPY.addLabel}
        placeholder={TASKS_COPY.addPlaceholder}
        maxLength={maxChars}
        value={text}
        onFocus={onFocusInput}
        onClick={onFocusInput}
        onChange={(e) => setText(e.target.value)}
      />
      {withReminder ? (
        <ReminderSelect
          nowMs={nowMs}
          choice={choice}
          custom={custom}
          error={error}
          onChoice={(next) => {
            setChoice(next);
            setError(null);
          }}
          onCustom={(value) => {
            setCustom(value);
            setError(null);
          }}
        />
      ) : null}
      <button type="submit" className={styles['addBtn']} disabled={saving}>
        <Plus size={16} aria-hidden="true" />
        <span>{TASKS_COPY.addButton}</span>
      </button>
    </form>
  );
}

export function TasksTab({ googleStatus, expanded, onFocusInput, onOpenAccounts }: TasksTabProps): ReactElement {
  const nowMs = useMinuteNow();
  const today = dayKeyOf(nowMs);
  const connected = googleStatus?.state === 'connected';
  const { lists, failed: listsFailed } = useGoogleLists(connected);
  const [choice, setChoice] = useState(LOCAL_CHOICE);
  const [showCompleted, setShowCompleted] = useState(false);
  const [announcement, setAnnouncement] = useState('');

  const activeChoice = choice === LOCAL_CHOICE || lists.some((l) => l.id === choice) ? choice : LOCAL_CHOICE;
  const isLocal = activeChoice === LOCAL_CHOICE;
  const backend = useMemo(() => (isLocal ? LOCAL_BACKEND : googleBackend(activeChoice)), [isLocal, activeChoice]);
  const state = useTaskList(backend, showCompleted);
  const canWrite = isLocal || Boolean(googleStatus?.taskEditing && googleStatus.tasksWriteGranted);
  const maxChars = isLocal ? MAX_TODO_CHARS : GOOGLE_TITLE_MAX;
  const { open, done } = useMemo(() => splitRows(state.rows), [state.rows]);
  const { flush } = state;
  const dueCount = isLocal ? countDueNow(open, nowMs) : 0;

  // A delete that is still waiting for its undo window is sent when the island collapses.
  useEffect(() => {
    if (!expanded) flush();
  }, [expanded, flush]);

  const choose = (value: string): void => {
    setChoice(value);
    state.dismissProblem();
  };
  const clearCompleted = useCallback((): void => {
    void ipc.todos.clearCompleted();
  }, []);

  const needsScope = state.problem?.code === 'needsScope';
  const empty = state.phase === 'ready' && open.length === 0 && (!showCompleted || done.length === 0);
  const renderRow = (row: TaskRow): ReactElement => (
    <TaskRowItem
      key={row.id}
      row={row}
      today={today}
      nowMs={nowMs}
      canWrite={canWrite}
      canSnooze={isLocal}
      onToggle={state.toggle}
      onDelete={state.remove}
      onSnooze={state.snooze}
    />
  );

  return (
    <div className={styles['body']} data-testid="island-tab-todo">
      <div className={styles['toolbar']}>
        {connected ? (
          <>
            <select
              className={styles['select']}
              aria-label={TASKS_COPY.sourceLabel}
              value={activeChoice}
              onChange={(e) => choose(e.target.value)}
            >
              <option value={LOCAL_CHOICE}>{TASKS_COPY.localListName}</option>
              {lists.map((list) => (
                <option key={list.id} value={list.id}>
                  {list.title}
                </option>
              ))}
            </select>
            <span className={styles['sourceNote']}>{TASKS_COPY.sourceNote}</span>
          </>
        ) : (
          <span className={styles['spacer']} />
        )}
        <button
          type="button"
          className={styles['toggleBtn']}
          aria-pressed={showCompleted}
          onClick={() => setShowCompleted((v) => !v)}
        >
          {showCompleted ? TASKS_COPY.hideCompleted : TASKS_COPY.showCompleted}
        </button>
      </div>

      {canWrite ? (
        <AddBar
          saving={state.saving}
          maxChars={maxChars}
          withReminder={isLocal}
          onFocusInput={onFocusInput}
          onAdd={state.add}
          onAnnounce={setAnnouncement}
        />
      ) : (
        <p className={styles['note']} data-testid="tasks-readonly-note">
          <span>{TASKS_COPY.readOnlyNote}</span>
          <button type="button" className={styles['linkBtn']} onClick={onOpenAccounts}>
            {TASKS_COPY.openConnections}
          </button>
        </p>
      )}
      {listsFailed ? <p className={styles['note']}>{TASKS_COPY.listsUnavailable}</p> : null}

      {state.problem && state.phase !== 'error' ? (
        <div role="alert" className={styles['problem']} data-testid="tasks-problem">
          <span>{state.problem.message}</span>
          {needsScope ? (
            <button type="button" className={styles['linkBtn']} onClick={onOpenAccounts}>
              {TASKS_COPY.openConnections}
            </button>
          ) : state.problem.retry ? (
            <button type="button" className={styles['linkBtn']} onClick={state.problem.retry}>
              {TASKS_COPY.retry}
            </button>
          ) : null}
          <button type="button" className={styles['linkBtn']} onClick={state.dismissProblem}>
            {TASKS_COPY.dismiss}
          </button>
        </div>
      ) : null}

      <div className={styles['scroll']}>
        {state.phase === 'error' ? (
          <IslandErrorState
            title={TASKS_COPY.loadErrorTitle}
            hint={state.problem?.message ?? TASKS_COPY.loadErrorHint}
            onRetry={state.reload}
          />
        ) : state.phase === 'loading' ? (
          <IslandSkeleton label={TASKS_COPY.loading} rows={3} />
        ) : empty ? (
          <div className={styles['empty']}>
            <CheckSquare size={20} aria-hidden="true" />
            <p className={styles['emptyTitle']}>{isLocal ? TASKS_COPY.emptyTitle : TASKS_COPY.emptyGoogleTitle}</p>
            <p className={styles['emptyHint']}>{isLocal ? TASKS_COPY.emptyHint : TASKS_COPY.emptyGoogleHint}</p>
          </div>
        ) : (
          <>
            <ul className={styles['list']} aria-label="Tasks">
              {open.map(renderRow)}
            </ul>
            {showCompleted && done.length > 0 ? (
              <section aria-label={TASKS_COPY.completedHeading}>
                <div className={styles['sectionHeader']}>
                  <span>
                    {TASKS_COPY.completedHeading} ({done.length})
                  </span>
                  {isLocal ? (
                    <button type="button" className={styles['linkBtn']} onClick={clearCompleted}>
                      {TASKS_COPY.clearCompleted}
                    </button>
                  ) : null}
                </div>
                <ul className={styles['list']}>{done.map(renderRow)}</ul>
              </section>
            ) : null}
          </>
        )}
      </div>

      {state.undoable ? (
        <div role="status" className={styles['undoBar']} data-testid="tasks-undo">
          <span>{TASKS_COPY.deleted}</span>
          <button type="button" className={styles['linkBtn']} onClick={state.undoRemove}>
            {TASKS_COPY.undo}
          </button>
        </div>
      ) : null}

      {/* Polite announcements for the reminder that was set and for reminders that came due. */}
      <div role="status" aria-live="polite" className={styles['srOnly']} data-testid="tasks-live">
        {dueCount > 0 ? TASKS_COPY.dueAnnouncement(dueCount) : announcement}
      </div>
    </div>
  );
}

export default TasksTab;
