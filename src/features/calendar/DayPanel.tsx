// The selected day's events and due tasks, beside the month grid (UI-7b). All-day events come first, then timed ones
// with their start and end, each with the name of the calendar it came from. Due tasks follow. Join keeps the
// existing allowlisted behaviour: it asks the Rust core to open the link by planet id.
import type { ReactElement } from 'react';
import type { GoogleEventItem } from '../../ipc/generated';
import { Calendar, CheckSquare, ExternalLink, Video } from '../../ui/icons';
import { formatEventTime, isEventHappeningNow } from '../google/agendaHelpers';
import { AGENDA_COPY, GOOGLE_TASKS_COPY } from '../google/copy';
import { CALENDAR_COPY } from './copy';
import type { DayContent, DayKey } from './monthModel';
import { parseKey } from './monthModel';
import styles from './Calendar.module.css';

export interface DayPanelProps {
  readonly day: DayKey;
  readonly content: DayContent | undefined;
  readonly nowMs: number;
  readonly locale?: string | undefined;
  readonly onActivate: (planetId: string, actionId?: string | null) => void;
}

export function dayHeading(day: DayKey, locale?: string): string {
  const p = parseKey(day);
  if (!p) return day;
  return new Intl.DateTimeFormat(locale, { timeZone: 'UTC', weekday: 'long', day: 'numeric', month: 'long' }).format(
    new Date(Date.UTC(p.year, p.month - 1, p.day)),
  );
}

function sourceName(event: GoogleEventItem): string {
  return event.calendarName;
}

function EventRow({
  event,
  nowMs,
  onActivate,
}: {
  readonly event: GoogleEventItem;
  readonly nowMs: number;
  readonly onActivate: DayPanelProps['onActivate'];
}): ReactElement {
  const happeningNow = isEventHappeningNow(event, nowMs);
  const when = event.allDay ? AGENDA_COPY.allDayLabel : formatEventTime(event);
  return (
    <li className={styles['item']} data-now={happeningNow || undefined} data-testid="calendar-event">
      <span className={styles['itemIcon']} aria-hidden="true">
        <Calendar size={16} />
      </span>
      <span className={styles['itemText']}>
        <span className={styles['itemTitle']} data-declined={event.declined || undefined} title={event.title}>
          {event.title}
        </span>
        <span className={styles['itemSub']}>
          <span>{when}</span>
          {happeningNow ? <span className={styles['badge']}>{AGENDA_COPY.nowBadge}</span> : null}
          <span className={styles['source']} title={sourceName(event)}>
            {sourceName(event)}
          </span>
          {event.timeZoneUnknown ? <span className={styles['source']}>{CALENDAR_COPY.zoneGuess}</span> : null}
        </span>
      </span>
      {event.joinable ? (
        <button
          type="button"
          className={styles['joinBtn']}
          aria-label={`${AGENDA_COPY.joinAction} ${event.title}`}
          onClick={() => onActivate(event.planetId, 'join')}
        >
          <Video size={14} aria-hidden="true" />
          <span>{AGENDA_COPY.joinAction}</span>
        </button>
      ) : null}
    </li>
  );
}

export function DayPanel({ day, content, nowMs, locale, onActivate }: DayPanelProps): ReactElement | null {
  const events = content?.events ?? [];
  const tasks = content?.tasks ?? [];
  if (events.length === 0 && tasks.length === 0) return null;
  return (
    <div className={styles['dayList']} data-testid="calendar-day" data-day={day} aria-label={dayHeading(day, locale)} role="group">
      {events.length > 0 ? (
        <ul className={styles['items']} aria-label={CALENDAR_COPY.eventsLabel}>
          {events.map((event) => (
            <EventRow key={`${event.id}`} event={event} nowMs={nowMs} onActivate={onActivate} />
          ))}
        </ul>
      ) : null}
      {tasks.length > 0 ? (
        <section aria-label={CALENDAR_COPY.tasksLabel}>
          <div className={styles['subHeading']}>{CALENDAR_COPY.tasksLabel}</div>
          <ul className={styles['items']}>
            {tasks.map((task) => (
              <li key={`${task.source}:${task.id}`} className={styles['item']} data-testid="calendar-task">
                <span className={styles['itemIcon']} aria-hidden="true">
                  <CheckSquare size={16} />
                </span>
                <span className={styles['itemText']}>
                  <span className={styles['itemTitle']} data-done={task.done || undefined} title={task.title}>
                    {task.title}
                  </span>
                  <span className={styles['itemSub']}>
                    <span>{task.done ? CALENDAR_COPY.taskDone : CALENDAR_COPY.taskDue}</span>
                    <span className={styles['source']}>{task.listTitle ?? CALENDAR_COPY.localTasks}</span>
                  </span>
                </span>
                {task.openable && task.planetId ? (
                  <button
                    type="button"
                    className={styles['navBtn']}
                    aria-label={`${GOOGLE_TASKS_COPY.openAction}: ${task.title}`}
                    title={GOOGLE_TASKS_COPY.openAction}
                    onClick={() => onActivate(task.planetId as string, 'open')}
                  >
                    <ExternalLink size={14} aria-hidden="true" />
                  </button>
                ) : null}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </div>
  );
}
