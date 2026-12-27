// Calendar tab (UI-7b): a month grid on the left, the selected day's events and due tasks on the right. It works
// with no calendar and no Google: the grid and the local tasks with a due day are always there, and the right panel
// says how to add a calendar when nothing is scheduled. It makes no network calls of its own; the events arrive
// with the island's existing 15-minute Google and calendar-link refresh.
import { useCallback, useEffect, useMemo, useState } from 'react';
import type { ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import type { GoogleDataSnapshot, GoogleEventItem, GoogleStatusSnapshot, TodoItem } from '../../ipc/generated';
import { useMinuteNow } from '../../shared/useMinuteNow';
import { ChevronLeft, ChevronRight, RefreshCw } from '../../ui/icons';
import { formatLastUpdated } from '../google/agendaHelpers';
import { AGENDA_COPY, GOOGLE_ERROR_COPY } from '../google/copy';
import { selectAgendaEvents } from '../island/islandMachine';
import type { IslandPlanetItem } from '../island/islandMachine';
import { IslandSkeleton } from '../island/tabs/IslandStates';
import { CalendarEmpty } from './CalendarEmpty';
import { DayPanel, dayHeading } from './DayPanel';
import { MonthGrid } from './MonthGrid';
import { CALENDAR_COPY } from './copy';
import {
  addMonths,
  dayKeyOf,
  dueTasks,
  firstDayOfWeek,
  groupByDay,
  monthMatrix,
  monthTitle,
  parseKey,
} from './monthModel';
import type { DayKey } from './monthModel';
import styles from './Calendar.module.css';

const DAY_MS = 86_400_000;
/// The island holds events from this far back and ahead (Rust: -45 and +75 days).
const WINDOW_BACK_DAYS = 45;
const WINDOW_AHEAD_DAYS = 75;

export interface CalendarTabProps {
  readonly planets: readonly IslandPlanetItem[];
  readonly loading: boolean;
  readonly error: string | null;
  readonly googleStatus: GoogleStatusSnapshot | null;
  readonly googleData: GoogleDataSnapshot | null;
  readonly weekNumbers: boolean;
  readonly onRetry: () => void;
  readonly onRefreshGoogle: () => void;
  readonly onOpenAccounts: () => void;
  readonly onActivate: (planetId: string, actionId?: string | null) => void;
}

function fallbackPlanetEvents(planets: readonly IslandPlanetItem[], today: DayKey): GoogleEventItem[] {
  return selectAgendaEvents(planets).map((p) => ({
    id: p.id,
    planetId: p.id,
    calendarId: 'primary',
    calendarName: p.subtitle ?? 'Calendar',
    title: p.title,
    location: p.subtitle,
    allDay: p.startsAt === null,
    startDate: p.startsAt === null ? today : null,
    endDate: null,
    startsAt: p.startsAt,
    endsAt: p.endsAt,
    declined: false,
    joinable: false,
    timeZoneUnknown: false,
  }));
}

/** Local tasks with a due day, kept current while the tab is open. */
function useLocalTodos(): readonly TodoItem[] {
  const [items, setItems] = useState<readonly TodoItem[]>([]);
  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    const refresh = (): void => {
      void ipc.todos.list().then((res) => {
        if (active && res.ok) setItems(res.value);
      });
    };
    refresh();
    void ipc.events
      .onTodosChanged(refresh)
      .then((fn) => {
        if (active) stop = fn;
        else fn();
      })
      .catch(() => undefined);
    return () => {
      active = false;
      stop?.();
    };
  }, []);
  return items;
}

function isOutsideWindow(month: DayKey, nowMs: number): boolean {
  const first = month;
  const last = addMonths(month, 1);
  const from = dayKeyOf(nowMs - WINDOW_BACK_DAYS * DAY_MS);
  const to = dayKeyOf(nowMs + WINDOW_AHEAD_DAYS * DAY_MS);
  return last < from || first > to;
}

export function CalendarTab(props: CalendarTabProps): ReactElement {
  const { planets, loading, error, googleStatus, googleData, weekNumbers, onRetry, onRefreshGoogle, onOpenAccounts, onActivate } =
    props;
  const nowMs = useMinuteNow();
  const today = dayKeyOf(nowMs);
  const [focusDay, setFocusDay] = useState<DayKey>(today);
  const [selectedDay, setSelectedDay] = useState<DayKey>(today);
  const [keyboardMoved, setKeyboardMoved] = useState(false);
  const locale = typeof navigator === 'undefined' ? undefined : navigator.language;
  const weekStart = useMemo(() => firstDayOfWeek(locale ?? 'en-US'), [locale]);
  const localTodos = useLocalTodos();

  const googleEvents = googleData?.events;
  const events = useMemo(
    () => (googleEvents && googleEvents.length > 0 ? googleEvents : fallbackPlanetEvents(planets, today)),
    [googleEvents, planets, today],
  );
  const tasks = useMemo(() => dueTasks(localTodos, googleData?.tasks ?? []), [localTodos, googleData]);

  const view = parseKey(focusDay);
  const rows = useMemo(
    () => monthMatrix(view?.year ?? 1970, view?.month ?? 1, weekStart),
    [view?.year, view?.month, weekStart],
  );
  const from = rows[0]?.[0]?.key ?? focusDay;
  const to = rows[rows.length - 1]?.[6]?.key ?? focusDay;
  const content = useMemo(() => groupByDay(events, tasks, from, to), [events, tasks, from, to]);
  const selectedContent = useMemo(
    () => groupByDay(events, tasks, selectedDay, selectedDay).get(selectedDay),
    [events, tasks, selectedDay],
  );

  const title = monthTitle(view?.year ?? 1970, view?.month ?? 1, locale);
  const nothingAtAll = events.length === 0 && tasks.length === 0;
  const dayCount = (selectedContent?.events.length ?? 0) + (selectedContent?.tasks.length ?? 0);

  const moveFocus = useCallback((day: DayKey, byKeyboard: boolean): void => {
    setFocusDay(day);
    setKeyboardMoved(byKeyboard);
  }, []);
  const goToday = (): void => {
    setFocusDay(today);
    setSelectedDay(today);
    setKeyboardMoved(false);
  };

  const statusError = googleStatus?.error ? GOOGLE_ERROR_COPY[googleStatus.error] : null;
  const activeError = error ?? (googleStatus?.state === 'error' ? statusError : null);
  const isStale = Boolean(googleData?.stale || googleStatus?.stale);
  const lastUpdated = googleData?.lastUpdatedMs ?? googleStatus?.lastUpdatedMs ?? null;
  const connected = googleStatus?.state === 'connected';

  return (
    <div className={styles['body']} data-testid="island-tab-agenda">
      <div className={styles['left']}>
        <div className={styles['monthBar']}>
          <button
            type="button"
            className={styles['navBtn']}
            aria-label={CALENDAR_COPY.previousMonth}
            onClick={() => moveFocus(addMonths(focusDay, -1), false)}
          >
            <ChevronLeft size={16} aria-hidden="true" />
          </button>
          <span className={styles['monthTitle']}>{title}</span>
          <button
            type="button"
            className={styles['navBtn']}
            aria-label={CALENDAR_COPY.nextMonth}
            onClick={() => moveFocus(addMonths(focusDay, 1), false)}
          >
            <ChevronRight size={16} aria-hidden="true" />
          </button>
          <button type="button" className={styles['todayBtn']} onClick={goToday}>
            {CALENDAR_COPY.today}
          </button>
        </div>
        <p role="status" className={styles['srOnly']}>
          {CALENDAR_COPY.monthAnnouncement(title)}
        </p>
        <MonthGrid
          focusDay={focusDay}
          selectedDay={selectedDay}
          today={today}
          weekStart={weekStart}
          weekNumbers={weekNumbers}
          content={content}
          locale={locale}
          keyboardMoved={keyboardMoved}
          onFocusDay={moveFocus}
          onSelectDay={setSelectedDay}
        />
      </div>

      <section className={styles['right']} aria-label={dayHeading(selectedDay, locale)}>
        <div className={styles['panelHead']}>
          <h2 className={styles['panelTitle']}>{dayHeading(selectedDay, locale)}</h2>
          {connected ? (
            <button
              type="button"
              className={styles['navBtn']}
              aria-label={AGENDA_COPY.refreshButton}
              title={formatLastUpdated(lastUpdated, nowMs)}
              onClick={onRefreshGoogle}
            >
              <RefreshCw size={14} aria-hidden="true" />
            </button>
          ) : null}
        </div>
        {isStale && !nothingAtAll ? (
          <div role="status" className={styles['banner']} data-tone="warning" data-testid="agenda-stale-banner">
            <span>{AGENDA_COPY.staleHint}</span>
            <button type="button" className={styles['bannerBtn']} onClick={onRefreshGoogle}>
              {AGENDA_COPY.refreshButton}
            </button>
          </div>
        ) : null}
        {activeError ? (
          <div role="alert" className={styles['banner']} data-tone="danger">
            <span>{activeError}</span>
            <button type="button" className={styles['bannerBtn']} onClick={onRetry}>
              Retry
            </button>
          </div>
        ) : null}
        <div className={styles['panelScroll']}>
          {loading && nothingAtAll && googleStatus === null ? (
            <IslandSkeleton label={AGENDA_COPY.loadingLabel} rows={2} />
          ) : dayCount > 0 ? (
            <DayPanel day={selectedDay} content={selectedContent} nowMs={nowMs} locale={locale} onActivate={onActivate} />
          ) : nothingAtAll ? (
            <CalendarEmpty status={googleStatus} onOpenAccounts={onOpenAccounts} onRefreshGoogle={onRefreshGoogle} />
          ) : (
            <div className={styles['quiet']} data-testid="calendar-day-empty">
              <p className={styles['quietTitle']}>{CALENDAR_COPY.nothingPlanned}</p>
              <p className={styles['quietHint']}>
                {isOutsideWindow(`${selectedDay.slice(0, 7)}-01`, nowMs)
                  ? CALENDAR_COPY.outsideWindow
                  : CALENDAR_COPY.nothingPlannedHint}
              </p>
            </div>
          )}
        </div>
      </section>
    </div>
  );
}

export default CalendarTab;
