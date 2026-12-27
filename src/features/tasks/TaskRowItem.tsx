// One row of the Tasks tab: checkbox, title, the reminder time (or the due day of a Google task), and delete. A task
// whose reminder has come shows "Due now" with Done and Snooze 10 min; that state does not depend on a toast, so it
// also works while Focus Assist hides them (UI-8a).
import type { ReactElement } from 'react';
import { Trash2 } from '../../ui/icons';
import type { DayKey } from '../calendar/monthModel';
import { TASKS_COPY, taskActionLabel } from './copy';
import { formatReminder, isDueNow } from './reminderModel';
import { dueChip } from './tasksModel';
import type { TaskRow } from './tasksModel';
import styles from './TasksTab.module.css';

export interface TaskRowItemProps {
  readonly row: TaskRow;
  readonly today: DayKey;
  readonly nowMs: number;
  readonly canWrite: boolean;
  readonly canSnooze: boolean;
  readonly onToggle: (row: TaskRow) => void;
  readonly onDelete: (row: TaskRow) => void;
  readonly onSnooze: (row: TaskRow) => void;
}

export function TaskRowItem({ row, today, nowMs, canWrite, canSnooze, onToggle, onDelete, onSnooze }: TaskRowItemProps): ReactElement {
  const chip = dueChip(row.due, today);
  const dueNow = canSnooze && isDueNow(row, nowMs);
  const remindAt = row.remindAt !== null && !row.done ? row.remindAt : null;
  return (
    <li className={styles['row']} data-testid="task-row" data-due-now={dueNow}>
      <label className={styles['checkLabel']}>
        <input
          type="checkbox"
          className={styles['check']}
          checked={row.done}
          disabled={!canWrite}
          onChange={() => onToggle(row)}
        />
        <span className={styles['title']} data-done={row.done} title={row.title}>
          {row.title}
        </span>
      </label>
      {dueNow ? (
        <>
          <span className={styles['chip']} data-tone="now">
            {TASKS_COPY.dueNow}
          </span>
          <button
            type="button"
            className={styles['linkBtn']}
            aria-label={taskActionLabel(TASKS_COPY.doneAction, row.title)}
            onClick={() => onToggle(row)}
          >
            {TASKS_COPY.doneAction}
          </button>
          <button
            type="button"
            className={styles['linkBtn']}
            aria-label={taskActionLabel(TASKS_COPY.snoozeAction, row.title)}
            onClick={() => onSnooze(row)}
          >
            {TASKS_COPY.snoozeAction}
          </button>
        </>
      ) : remindAt !== null ? (
        <span className={styles['chip']} data-tone="reminder">
          {formatReminder(remindAt, nowMs)}
        </span>
      ) : chip ? (
        <span className={styles['chip']} data-tone={chip.tone}>
          {chip.label}
        </span>
      ) : null}
      {canWrite ? (
        <button
          type="button"
          className={styles['iconBtn']}
          aria-label={taskActionLabel(TASKS_COPY.deleteAction, row.title)}
          onClick={() => onDelete(row)}
        >
          <Trash2 size={16} aria-hidden="true" />
        </button>
      ) : null}
    </li>
  );
}
