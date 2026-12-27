import { describe, expect, it } from 'vitest';
import type { GoogleEventItem, GoogleTaskItem, TodoItem } from '../../ipc/generated';
import {
  addDays,
  addMonths,
  dayKeyOf,
  dayLabel,
  daysInMonth,
  dueTasks,
  eventDays,
  firstDayOfWeek,
  groupByDay,
  isoWeekNumber,
  makeKey,
  monthMatrix,
  moveFocus,
  monthTitle,
  parseKey,
  weekdayNames,
  weekdayOf,
} from './monthModel';
import type { WeekdayIndex } from './monthModel';

const NEW_YORK = 'America/New_York';
const BERLIN = 'Europe/Berlin';
const ISTANBUL = 'Europe/Istanbul';

/** The instant at which the wall clock of `zone` reads the given time. Searches around the UTC guess. */
function instant(zone: string, y: number, mo: number, d: number, h: number, mi = 0): number {
  const fmt = new Intl.DateTimeFormat('en-CA', {
    timeZone: zone,
    hourCycle: 'h23',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  });
  const wanted = Date.UTC(y, mo - 1, d, h, mi);
  for (const offsetHours of [-14, -13, -12, -11, -10, -9, -8, -7, -6, -5, -4, -3, -2, -1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]) {
    const guess = wanted - offsetHours * 3_600_000;
    const parts = fmt.formatToParts(new Date(guess));
    const get = (t: string): number => Number(parts.find((p) => p.type === t)?.value);
    if (Date.UTC(get('year'), get('month') - 1, get('day'), get('hour'), get('minute')) === wanted) return guess;
  }
  throw new Error(`no instant for ${y}-${mo}-${d} ${h}:${mi} in ${zone}`);
}

function event(partial: Partial<GoogleEventItem> & { id: string }): GoogleEventItem {
  return {
    planetId: `calendar:${partial.id}`,
    calendarId: 'primary',
    calendarName: 'Work',
    title: partial.id,
    location: null,
    allDay: false,
    startDate: null,
    endDate: null,
    startsAt: null,
    endsAt: null,
    declined: false,
    joinable: false,
    timeZoneUnknown: false,
    ...partial,
  };
}

function allDay(id: string, start: string, end: string | null = null): GoogleEventItem {
  return event({ id, allDay: true, startDate: start, endDate: end });
}

describe('day arithmetic', () => {
  it('adds days across month, year and leap boundaries', () => {
    expect(addDays('2026-12-31', 1)).toBe('2027-01-01');
    expect(addDays('2024-02-28', 1)).toBe('2024-02-29');
    expect(addDays('2024-02-29', 1)).toBe('2024-03-01');
    expect(addDays('2026-02-28', 1)).toBe('2026-03-01');
    expect(addDays('2026-03-01', -1)).toBe('2026-02-28');
  });

  it('is not moved by clock changes because it never leaves UTC', () => {
    expect(addDays('2026-03-08', 1)).toBe('2026-03-09');
    expect(addDays('2026-11-01', 1)).toBe('2026-11-02');
    expect(addDays('2026-03-29', 1)).toBe('2026-03-30');
    expect(addDays('2026-10-25', -1)).toBe('2026-10-24');
  });

  it('adds months and clamps to the length of the target month', () => {
    expect(addMonths('2026-01-31', 1)).toBe('2026-02-28');
    expect(addMonths('2028-01-31', 1)).toBe('2028-02-29');
    expect(addMonths('2026-03-31', -1)).toBe('2026-02-28');
    expect(addMonths('2026-12-15', 1)).toBe('2027-01-15');
    expect(addMonths('2026-01-15', -1)).toBe('2025-12-15');
    expect(addMonths('2026-05-31', 12)).toBe('2027-05-31');
  });

  it('knows the length of every kind of month', () => {
    expect(daysInMonth(2026, 2)).toBe(28);
    expect(daysInMonth(2028, 2)).toBe(29);
    expect(daysInMonth(2100, 2)).toBe(28);
    expect(daysInMonth(2000, 2)).toBe(29);
    expect(daysInMonth(2026, 4)).toBe(30);
    expect(daysInMonth(2026, 12)).toBe(31);
  });

  it('rejects text that is not a real calendar day', () => {
    expect(parseKey('2026-02-30')).toBeNull();
    expect(parseKey('2026-13-01')).toBeNull();
    expect(parseKey('tomorrow')).toBeNull();
    expect(parseKey(null)).toBeNull();
    expect(parseKey('2026-12-24T00:00:00Z')).toEqual({ year: 2026, month: 12, day: 24 });
  });
});

describe('the month matrix', () => {
  const starts: readonly WeekdayIndex[] = [0, 1, 6];

  it('always has six rows of seven days that start on the week start', () => {
    for (const weekStart of starts) {
      for (const [year, month] of [
        [2026, 2],
        [2028, 2],
        [2026, 4],
        [2026, 12],
        [2026, 3],
        [2027, 1],
      ] as const) {
        const rows = monthMatrix(year, month, weekStart);
        expect(rows).toHaveLength(6);
        for (const row of rows) expect(row).toHaveLength(7);
        expect(weekdayOf(rows[0]![0]!.key)).toBe(weekStart);
        const flat = rows.flat();
        expect(flat.filter((d) => d.inMonth)).toHaveLength(daysInMonth(year, month));
        // Consecutive days, no gaps and no repeats.
        for (let i = 1; i < flat.length; i += 1) expect(flat[i]!.key).toBe(addDays(flat[i - 1]!.key, 1));
      }
    }
  });

  it('shows a February that starts on the first column as one clean block', () => {
    // 2026-02-01 is a Sunday.
    const sunday = monthMatrix(2026, 2, 0);
    expect(sunday[0]![0]!.key).toBe('2026-02-01');
    expect(sunday[0]![0]!.inMonth).toBe(true);
    expect(sunday[3]![6]!.key).toBe('2026-02-28');
    expect(sunday[4]![0]!.inMonth).toBe(false);
    const monday = monthMatrix(2026, 2, 1);
    expect(monday[0]![0]!.key).toBe('2026-01-26');
    expect(monday[0]![0]!.inMonth).toBe(false);
  });

  it('puts the leap day in the grid', () => {
    const flat = monthMatrix(2028, 2, 1).flat();
    expect(flat.find((d) => d.key === '2028-02-29')?.inMonth).toBe(true);
  });

  it('names the weekdays from the week start', () => {
    expect(weekdayNames(1, 'en-US')).toEqual(['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']);
    expect(weekdayNames(0, 'en-US')[0]).toBe('Sun');
  });
});

describe('the first day of the week', () => {
  it('follows the locale', () => {
    expect(firstDayOfWeek('en-US')).toBe(0);
    expect(firstDayOfWeek('en-GB')).toBe(1);
    expect(firstDayOfWeek('de-DE')).toBe(1);
    expect(firstDayOfWeek('tr-TR')).toBe(1);
    expect(firstDayOfWeek('fr-FR')).toBe(1);
    expect(firstDayOfWeek('ja-JP')).toBe(0);
    expect(firstDayOfWeek('ar-EG')).toBe(6);
  });

  it('falls back to Monday for a locale it cannot read', () => {
    expect(firstDayOfWeek('not a locale!!')).toBe(1);
  });
});

describe('ISO week numbers', () => {
  it('counts weeks that hold the first Thursday', () => {
    expect(isoWeekNumber('2026-01-01')).toBe(1);
    expect(isoWeekNumber('2026-01-04')).toBe(1);
    expect(isoWeekNumber('2026-01-05')).toBe(2);
    expect(isoWeekNumber('2020-12-31')).toBe(53);
    expect(isoWeekNumber('2021-01-03')).toBe(53);
    expect(isoWeekNumber('2021-01-04')).toBe(1);
    expect(isoWeekNumber('2026-12-31')).toBe(53);
    expect(isoWeekNumber('2027-01-01')).toBe(53);
    expect(isoWeekNumber('2024-12-30')).toBe(1);
  });
});

describe('turning an instant into a local day', () => {
  it('reads the wall clock of the zone, not of the machine', () => {
    const t = Date.UTC(2026, 11, 24, 23, 30);
    expect(dayKeyOf(t, NEW_YORK)).toBe('2026-12-24');
    expect(dayKeyOf(t, BERLIN)).toBe('2026-12-25');
    expect(dayKeyOf(t, ISTANBUL)).toBe('2026-12-25');
  });

  it('survives the day the clocks change', () => {
    expect(dayKeyOf(instant(NEW_YORK, 2026, 3, 8, 12), NEW_YORK)).toBe('2026-03-08');
    expect(dayKeyOf(instant(NEW_YORK, 2026, 3, 8, 3), NEW_YORK)).toBe('2026-03-08');
    expect(dayKeyOf(instant(NEW_YORK, 2026, 11, 1, 1), NEW_YORK)).toBe('2026-11-01');
    expect(dayKeyOf(instant(BERLIN, 2026, 3, 29, 3), BERLIN)).toBe('2026-03-29');
    expect(dayKeyOf(instant(BERLIN, 2026, 10, 25, 2, 30), BERLIN)).toBe('2026-10-25');
  });
});

describe('which days an event covers', () => {
  it('puts an all-day event with no end on one day', () => {
    expect(eventDays(allDay('a', '2026-12-24'), '2026-12-01', '2026-12-31')).toEqual(['2026-12-24']);
  });

  it('treats the all-day end date as exclusive', () => {
    expect(eventDays(allDay('a', '2026-12-24', '2026-12-27'), '2026-12-01', '2026-12-31')).toEqual([
      '2026-12-24',
      '2026-12-25',
      '2026-12-26',
    ]);
  });

  it('clips a long event to the window and keeps a trip that crosses a month', () => {
    const trip = allDay('trip', '2026-12-29', '2027-01-03');
    expect(eventDays(trip, '2026-12-01', '2026-12-31')).toEqual(['2026-12-29', '2026-12-30', '2026-12-31']);
    expect(eventDays(trip, '2027-01-01', '2027-01-31')).toEqual(['2027-01-01', '2027-01-02']);
  });

  it('ignores an all-day event with a broken date and bounds a runaway span', () => {
    expect(eventDays(allDay('bad', 'soon'), '2026-01-01', '2026-12-31')).toEqual([]);
    expect(eventDays(allDay('long', '2026-01-01', '2036-01-01'), '2026-01-01', '2035-12-31').length).toBeLessThanOrEqual(401);
  });

  it('spreads a timed event over midnight and not past it', () => {
    const late = event({
      id: 'late',
      startsAt: instant(NEW_YORK, 2026, 12, 24, 23),
      endsAt: instant(NEW_YORK, 2026, 12, 25, 1),
    });
    expect(eventDays(late, '2026-12-01', '2026-12-31', NEW_YORK)).toEqual(['2026-12-24', '2026-12-25']);
    const ends = event({
      id: 'ends',
      startsAt: instant(NEW_YORK, 2026, 12, 24, 22),
      endsAt: instant(NEW_YORK, 2026, 12, 25, 0),
    });
    expect(eventDays(ends, '2026-12-01', '2026-12-31', NEW_YORK)).toEqual(['2026-12-24']);
  });

  it('keeps an event across the New York spring-forward on the right days', () => {
    const overnight = event({
      id: 'dst',
      startsAt: instant(NEW_YORK, 2026, 3, 7, 23),
      endsAt: instant(NEW_YORK, 2026, 3, 8, 10),
    });
    expect(eventDays(overnight, '2026-03-01', '2026-03-31', NEW_YORK)).toEqual(['2026-03-07', '2026-03-08']);
    const sameDay = event({
      id: 'dst2',
      startsAt: instant(NEW_YORK, 2026, 3, 8, 0, 30),
      endsAt: instant(NEW_YORK, 2026, 3, 8, 23, 30),
    });
    expect(eventDays(sameDay, '2026-03-01', '2026-03-31', NEW_YORK)).toEqual(['2026-03-08']);
  });

  it('keeps an event across the New York fall-back on the right days', () => {
    const night = event({
      id: 'fall',
      startsAt: instant(NEW_YORK, 2026, 10, 31, 22),
      endsAt: instant(NEW_YORK, 2026, 11, 1, 3),
    });
    expect(eventDays(night, '2026-10-01', '2026-11-30', NEW_YORK)).toEqual(['2026-10-31', '2026-11-01']);
  });

  it('keeps a Berlin event on the days the clocks change', () => {
    const spring = event({
      id: 'b1',
      startsAt: instant(BERLIN, 2026, 3, 28, 22),
      endsAt: instant(BERLIN, 2026, 3, 29, 4),
    });
    expect(eventDays(spring, '2026-03-01', '2026-03-31', BERLIN)).toEqual(['2026-03-28', '2026-03-29']);
    const autumn = event({
      id: 'b2',
      startsAt: instant(BERLIN, 2026, 10, 25, 1),
      endsAt: instant(BERLIN, 2026, 10, 25, 4),
    });
    expect(eventDays(autumn, '2026-10-01', '2026-10-31', BERLIN)).toEqual(['2026-10-25']);
  });

  it('reads Istanbul as a fixed offset', () => {
    const t = event({
      id: 'ist',
      startsAt: instant(ISTANBUL, 2026, 6, 15, 23, 30),
      endsAt: instant(ISTANBUL, 2026, 6, 16, 0, 30),
    });
    expect(eventDays(t, '2026-06-01', '2026-06-30', ISTANBUL)).toEqual(['2026-06-15', '2026-06-16']);
    // The same instant is one day earlier in New York.
    expect(eventDays(t, '2026-06-01', '2026-06-30', NEW_YORK)).toEqual(['2026-06-15']);
  });

  it('puts an event with no end on its start day and skips one with no start', () => {
    const start = instant(BERLIN, 2026, 5, 5, 9);
    expect(eventDays(event({ id: 'x', startsAt: start }), '2026-05-01', '2026-05-31', BERLIN)).toEqual(['2026-05-05']);
    expect(eventDays(event({ id: 'y' }), '2026-05-01', '2026-05-31', BERLIN)).toEqual([]);
  });
});

describe('grouping by day', () => {
  const todo = (id: string, due: string | null, done = false): TodoItem => ({
    id,
    text: `task ${id}`,
    done,
    createdAt: 1,
    source: 'local',
    due,
  });
  const gtask = (id: string, due: string | null): GoogleTaskItem => ({
    id,
    planetId: `tasks:${id}`,
    listId: 'L1',
    listTitle: 'My list',
    title: `g ${id}`,
    due,
    notes: null,
    done: false,
    openable: true,
  });

  it('collects the tasks that have a real due day', () => {
    const tasks = dueTasks(
      [todo('a', '2026-12-24'), todo('b', null), todo('c', 'junk')],
      [gtask('g1', '2026-12-24T00:00:00.000Z'), gtask('g2', null)],
    );
    expect(tasks.map((t) => [t.id, t.due, t.source])).toEqual([
      ['a', '2026-12-24', 'local'],
      ['g1', '2026-12-24', 'google'],
    ]);
  });

  it('lists all-day events before timed ones, timed ones by start, and counts multi-day events on each day', () => {
    const events = [
      event({ id: 'late', startsAt: instant(BERLIN, 2026, 12, 24, 15), endsAt: instant(BERLIN, 2026, 12, 24, 16) }),
      allDay('holiday', '2026-12-24', '2026-12-26'),
      event({ id: 'early', startsAt: instant(BERLIN, 2026, 12, 24, 9), endsAt: instant(BERLIN, 2026, 12, 24, 10) }),
    ];
    const map = groupByDay(events, dueTasks([todo('a', '2026-12-24')], []), '2026-12-01', '2026-12-31', BERLIN);
    expect(map.get('2026-12-24')?.events.map((e) => e.id)).toEqual(['holiday', 'early', 'late']);
    expect(map.get('2026-12-24')?.tasks).toHaveLength(1);
    expect(map.get('2026-12-25')?.events.map((e) => e.id)).toEqual(['holiday']);
    expect(map.has('2026-12-26')).toBe(false);
  });

  it('leaves out tasks outside the window', () => {
    const map = groupByDay([], dueTasks([todo('a', '2027-02-01')], []), '2026-12-01', '2026-12-31');
    expect(map.size).toBe(0);
  });
});

describe('labels', () => {
  it('names a day with its events and open tasks', () => {
    const content = {
      events: [allDay('a', '2026-12-24'), allDay('b', '2026-12-24'), allDay('c', '2026-12-24')],
      tasks: [
        { id: 't', title: 'x', done: false, due: '2026-12-24', source: 'local' as const, listTitle: null, planetId: null, openable: false },
        { id: 'd', title: 'y', done: true, due: '2026-12-24', source: 'local' as const, listTitle: null, planetId: null, openable: false },
      ],
    };
    expect(dayLabel('2026-12-24', content, 'en-GB')).toBe('Thursday, 24 December 2026, 3 events, 1 task due');
    expect(dayLabel('2026-12-25', undefined, 'en-GB')).toBe('Friday, 25 December 2026, nothing planned');
    expect(dayLabel('2026-12-24', { events: [allDay('a', '2026-12-24')], tasks: [] }, 'en-GB')).toBe(
      'Thursday, 24 December 2026, 1 event',
    );
  });

  it('titles the month', () => {
    expect(monthTitle(2026, 12, 'en-GB')).toBe('December 2026');
    expect(makeKey(2026, 1, 5)).toBe('2026-01-05');
  });
});

describe('moving focus with the keyboard', () => {
  it('moves by day and week', () => {
    expect(moveFocus('2026-12-24', 'ArrowRight', 1)).toBe('2026-12-25');
    expect(moveFocus('2026-12-24', 'ArrowLeft', 1)).toBe('2026-12-23');
    expect(moveFocus('2026-12-24', 'ArrowDown', 1)).toBe('2026-12-31');
    expect(moveFocus('2026-12-24', 'ArrowUp', 1)).toBe('2026-12-17');
    expect(moveFocus('2026-12-31', 'ArrowRight', 1)).toBe('2027-01-01');
  });

  it('moves by month and clamps the day', () => {
    expect(moveFocus('2026-01-31', 'PageDown', 1)).toBe('2026-02-28');
    expect(moveFocus('2026-03-31', 'PageUp', 1)).toBe('2026-02-28');
    expect(moveFocus('2026-03-15', 'PageDown', 1, true)).toBe('2027-03-15');
  });

  it('goes to the ends of the week the grid shows', () => {
    // 2026-12-24 is a Thursday.
    expect(moveFocus('2026-12-24', 'Home', 1)).toBe('2026-12-21');
    expect(moveFocus('2026-12-24', 'End', 1)).toBe('2026-12-27');
    expect(moveFocus('2026-12-24', 'Home', 0)).toBe('2026-12-20');
    expect(moveFocus('2026-12-24', 'End', 0)).toBe('2026-12-26');
    expect(moveFocus('2026-12-24', 'Tab', 0)).toBeNull();
  });
});
