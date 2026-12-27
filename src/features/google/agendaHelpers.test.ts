import { describe, expect, it } from 'vitest';
import type { GoogleEventItem } from '../../ipc/generated';
import { formatLastUpdated, isEventHappeningNow } from './agendaHelpers';

function makeEvent(partial: Partial<GoogleEventItem> & { id: string; title: string }): GoogleEventItem {
  return {
    planetId: `calendar:${partial.id}`,
    calendarId: 'primary',
    calendarName: 'Work',
    location: null,
    allDay: false,
    startDate: null,
    endDate: null,
    timeZoneUnknown: false,
    startsAt: null,
    endsAt: null,
    declined: false,
    joinable: false,
    ...partial,
  };
}

describe('agendaHelpers', () => {
  const now = new Date(2026, 11, 22, 10, 0, 0).getTime();

  it('formats last-updated timestamps deterministically and finds the event in progress', () => {
    expect(formatLastUpdated(null, now)).toBe('Never synced');
    expect(formatLastUpdated(now - 15_000, now)).toBe('Updated just now');
    expect(formatLastUpdated(now - 5 * 60_000, now)).toBe('Updated 5m ago');
    expect(formatLastUpdated(now - 2 * 3_600_000, now)).toBe('Updated 2h ago');
    const running = makeEvent({ id: 'r', title: 'Run', startsAt: now - 60_000, endsAt: now + 60_000 });
    expect(isEventHappeningNow(running, now)).toBe(true);
    expect(isEventHappeningNow(makeEvent({ id: 'a', title: 'A', allDay: true }), now)).toBe(false);
  });
});
