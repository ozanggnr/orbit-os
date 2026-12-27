// Sample data for `pnpm dev` in a plain browser (no Tauri). Called only from src/main.tsx behind
// `import.meta.env.DEV`, a build-time constant, so a release bundle contains neither this file nor mockBackend.
import { FIXTURE_PLANETS, installMockBackend } from './mockBackend';
import type { MockOptions } from './mockBackend';

const HOUR_MS = 3_600_000;
const DAY_MS = 86_400_000;

type SampleEvent = NonNullable<MockOptions['googleData']>['events'][number];
type SampleTask = NonNullable<MockOptions['googleData']>['tasks'][number];

function localIsoDay(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number): string => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

function atHour(dayOffset: number, hour: number, now: number): number {
  const d = new Date(now + dayOffset * DAY_MS);
  d.setHours(hour, 0, 0, 0);
  return d.getTime();
}

function sampleEvent(id: string, title: string, start: number, hours: number): SampleEvent {
  return {
    id,
    planetId: `google_calendar:${id}`,
    calendarId: 'work',
    calendarName: 'Work',
    title,
    location: null,
    allDay: false,
    startDate: null,
    startsAt: start,
    endsAt: start + hours * HOUR_MS,
    declined: false,
    joinable: false,
  };
}

function sampleTask(id: string, title: string, due: string | null, done = false): SampleTask {
  return {
    id,
    planetId: `google_tasks:${id}`,
    listId: 'main',
    listTitle: 'My tasks',
    title,
    due,
    notes: null,
    done,
    openable: true,
  };
}

/** Plausible data for every surface, relative to `now`. Not real people, calendars or accounts. */
export function devMockOptions(now: number): MockOptions {
  const day = (offset: number): string => localIsoDay(now + offset * DAY_MS);
  return {
    planets: FIXTURE_PLANETS,
    islandTabs: ['workbench', 'agenda', 'search', 'notes', 'todo', 'controls', 'music', 'widgets'],
    googleStatus: {
      state: 'connected',
      accountLabel: 'Connected',
      calendars: [{ id: 'work', name: 'Work', color: '#4f8cff', primary: true }],
      selectedCalendarIds: ['work'],
      lastUpdatedMs: now,
      taskEditing: true,
      tasksWriteGranted: true,
    },
    googleClient: { clientId: 'sample-client.apps.googleusercontent.com', hasSecret: true, source: 'saved' },
    feeds: [{ id: 'feed-1', name: 'Team calendar', maskedUrl: 'https://calendar.example.com/…', lastUpdatedMs: now, eventCount: 12 }],
    googleData: {
      events: [
        sampleEvent('e1', 'Planning', atHour(0, 10, now), 1),
        sampleEvent('e2', 'Design review', atHour(0, 15, now), 1),
        sampleEvent('e3', 'Retro', atHour(2, 11, now), 1),
        sampleEvent('e4', 'Release check', atHour(5, 9, now), 2),
      ],
      tasks: [sampleTask('t1', 'Send the report', day(0)), sampleTask('t2', 'Book travel', day(3)), sampleTask('t3', 'Old chore', null, true)],
      lastUpdatedMs: now,
    },
    googleTaskLists: [{ id: 'main', title: 'My tasks' }],
    googleTaskRows: [
      { id: 't1', listId: 'main', title: 'Send the report', due: day(0) },
      { id: 't2', listId: 'main', title: 'Book travel', due: day(3) },
      { id: 't3', listId: 'main', title: 'Old chore', done: true },
    ],
    todos: [{ id: 'l1', text: 'Water the plants', done: false, createdAt: now, source: 'local', due: null }],
    notes: [{ id: 'n1', body: 'Sample note', createdAt: now, updatedAt: now }],
  };
}

/** Installs the mocked backend when the page runs outside Tauri. Never called in a release build. */
export function installDevMock(): void {
  installMockBackend(devMockOptions(Date.now()));
}
