// The time chip of the Tasks tab (UI-8a): one labelled control for "when should this remind me". A native select keeps
// the keyboard, screen reader and forced-colors behaviour of the system. "Pick date and time" reveals a date-time field
// that refuses a time that has passed, with a message that says what to do.
import type { ReactElement } from 'react';
import { TASKS_COPY } from './copy';
import { localInputMin, presetTimes } from './reminderModel';
import type { PresetId } from './reminderModel';
import styles from './TasksTab.module.css';

export const NO_REMINDER = 'none';
export const CUSTOM_REMINDER = 'custom';
export type ReminderChoice = PresetId | typeof NO_REMINDER | typeof CUSTOM_REMINDER;

export interface ReminderSelectProps {
  readonly nowMs: number;
  readonly choice: ReminderChoice;
  readonly custom: string;
  readonly error: string | null;
  readonly onChoice: (choice: ReminderChoice) => void;
  readonly onCustom: (value: string) => void;
}

export function ReminderSelect({ nowMs, choice, custom, error, onChoice, onCustom }: ReminderSelectProps): ReactElement {
  const presets = presetTimes(nowMs);
  // A choice that has dropped out of the list (the evening went by while the tab was open) falls back to none.
  const shown = choice === NO_REMINDER || choice === CUSTOM_REMINDER || presets.some((p) => p.id === choice) ? choice : NO_REMINDER;
  const errorId = 'task-reminder-error';
  return (
    <>
      <select
        className={styles['reminderSelect']}
        aria-label={TASKS_COPY.reminderLabel}
        value={shown}
        data-set={shown !== NO_REMINDER}
        onChange={(e) => onChoice(e.target.value as ReminderChoice)}
      >
        <option value={NO_REMINDER}>{TASKS_COPY.noReminder}</option>
        {presets.map((preset) => (
          <option key={preset.id} value={preset.id}>
            {preset.label}
          </option>
        ))}
        <option value={CUSTOM_REMINDER}>{TASKS_COPY.pickTime}</option>
      </select>
      {shown === CUSTOM_REMINDER ? (
        <div className={styles['customRow']}>
          <input
            type="datetime-local"
            className={styles['dateInput']}
            aria-label={TASKS_COPY.customTimeLabel}
            aria-invalid={error !== null}
            aria-describedby={error ? errorId : undefined}
            min={localInputMin(nowMs)}
            value={custom}
            onChange={(e) => onCustom(e.target.value)}
          />
          {error ? (
            <span id={errorId} role="alert" className={styles['fieldError']}>
              {error}
            </span>
          ) : null}
        </div>
      ) : null}
    </>
  );
}
