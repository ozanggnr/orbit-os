// The month grid of the Calendar tab (UI-7b). A WAI-ARIA grid with one tab stop (roving tabindex): arrows move by day
// and week, PageUp and PageDown by month (Shift: by year), Home and End to the ends of the week, Enter or Space
// selects. Events show as a filled dot and due tasks as a ring (shapes, never colour alone, and never a number).
import { useEffect, useMemo, useRef } from 'react';
import type { KeyboardEvent, ReactElement } from 'react';
import { dayLabel, isoWeekNumber, monthMatrix, moveFocus, parseKey, weekdayNames } from './monthModel';
import type { DayContent, DayKey, WeekdayIndex } from './monthModel';
import styles from './Calendar.module.css';

export interface MonthGridProps {
  readonly focusDay: DayKey;
  readonly selectedDay: DayKey;
  readonly today: DayKey;
  readonly weekStart: WeekdayIndex;
  readonly weekNumbers: boolean;
  readonly content: ReadonlyMap<DayKey, DayContent>;
  readonly locale?: string | undefined;
  /** Set when the last move came from the keyboard, so focus follows it. Mouse clicks and mounts must not steal focus. */
  readonly keyboardMoved: boolean;
  readonly onFocusDay: (day: DayKey, byKeyboard: boolean) => void;
  readonly onSelectDay: (day: DayKey) => void;
}

/**
 * At most two markers under the day number: a filled dot when the day has events and a ring when tasks are due.
 * Never a number. The counts live in the cell's accessible name and in the day panel.
 */
function Markers({ content }: { readonly content: DayContent | undefined }): ReactElement | null {
  if (!content) return null;
  const hasEvents = content.events.length > 0;
  const hasTasks = content.tasks.some((task) => !task.done);
  if (!hasEvents && !hasTasks) return null;
  return (
    <span className={styles['markers']} aria-hidden="true">
      {hasEvents ? <span className={styles['dot']} data-kind="event" /> : null}
      {hasTasks ? <span className={styles['dot']} data-kind="task" /> : null}
    </span>
  );
}

export function MonthGrid(props: MonthGridProps): ReactElement {
  const { focusDay, selectedDay, today, weekStart, weekNumbers, content, locale, keyboardMoved, onFocusDay, onSelectDay } =
    props;
  const parsed = parseKey(focusDay);
  const year = parsed?.year ?? 1970;
  const month = parsed?.month ?? 1;
  const rows = useMemo(() => monthMatrix(year, month, weekStart), [year, month, weekStart]);
  const names = useMemo(() => weekdayNames(weekStart, locale), [weekStart, locale]);
  const cells = useRef(new Map<DayKey, HTMLButtonElement>());

  useEffect(() => {
    if (keyboardMoved) cells.current.get(focusDay)?.focus();
  }, [focusDay, keyboardMoved]);

  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>, day: DayKey): void => {
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      onSelectDay(day);
      return;
    }
    const next = moveFocus(day, event.key, weekStart, event.shiftKey);
    if (next === null) return;
    event.preventDefault();
    onFocusDay(next, true);
  };

  return (
    <div className={styles['grid']} role="grid" aria-label="Month" data-week-numbers={weekNumbers || undefined}>
      <div role="row" className={styles['weekdays']}>
        {weekNumbers ? <span role="columnheader" className={styles['weekNumberHead']} aria-label="Week" /> : null}
        {names.map((name, i) => (
          <span key={`${name}-${i}`} role="columnheader" className={styles['weekday']}>
            {name}
          </span>
        ))}
      </div>
      {rows.map((row) => {
        const weekNo = isoWeekNumber(row[0]?.key ?? focusDay);
        return (
          <div key={row[0]?.key} role="row" className={styles['week']}>
            {weekNumbers ? (
              <span role="rowheader" className={styles['weekNumber']} aria-label={`Week ${weekNo}`}>
                {weekNo}
              </span>
            ) : null}
            {row.map((cell) => {
              const dayContent = content.get(cell.key);
              const isToday = cell.key === today;
              return (
                <div key={cell.key} role="gridcell" aria-selected={cell.key === selectedDay} className={styles['cell']}>
                  <button
                    type="button"
                    ref={(el) => {
                      if (el) cells.current.set(cell.key, el);
                      else cells.current.delete(cell.key);
                    }}
                    className={styles['day']}
                    data-day={cell.key}
                    tabIndex={cell.key === focusDay ? 0 : -1}
                    aria-label={dayLabel(cell.key, dayContent, locale)}
                    aria-current={isToday ? 'date' : undefined}
                    data-selected={cell.key === selectedDay || undefined}
                    data-today={isToday || undefined}
                    data-outside={!cell.inMonth || undefined}
                    data-past={cell.key < today || undefined}
                    onClick={() => {
                      onFocusDay(cell.key, false);
                      onSelectDay(cell.key);
                    }}
                    onKeyDown={(e) => onKeyDown(e, cell.key)}
                  >
                    <span className={styles['dayNumber']}>{cell.day}</span>
                    <Markers content={dayContent} />
                  </button>
                </div>
              );
            })}
          </div>
        );
      })}
    </div>
  );
}
