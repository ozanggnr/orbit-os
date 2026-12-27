// Surfaces and hostile-text fixtures shared by the text-fit and accessibility specs. Each surface opens one
// screen of the app against the mocked IPC and leaves it in a settled state.
import { expect } from '@playwright/test';
import type { Page } from '@playwright/test';
import { FIXTURE_PLANETS, installMockIpc } from './mockIpc';
import { LONG_WORD, hubNowPlanets, longPlanets } from './textFitFixtures';

export type Theme = 'dark' | 'light';

// ---------------------------------------------------------------- fixtures

const LONG_NOTES = [
  { id: 'n1', body: `${LONG_WORD} release checklist\nVerify island tabs and a second line that is long enough to need wrapping in the list`, createdAt: 1000, updatedAt: 3000 },
  { id: 'n2', body: '東京都渋谷区の非常に長いノートのタイトル\nÇalışma notları', createdAt: 1000, updatedAt: 2000 },
];
const LONG_TODOS = [
  { id: 't1', text: `Verify that focus returns to the planet that opened the island, ${LONG_WORD}`, done: false, createdAt: 3000, source: 'local' as const },
  { id: 't2', text: '東京都渋谷区の非常に長いタスク名をここに入力して折り返しを確認する', done: false, createdAt: 2000, source: 'local' as const },
  { id: 't3', text: 'Tamamlanmış çok uzun bir görev başlığı', done: true, createdAt: 1000, source: 'local' as const },
];

function longGoogle() {
  const now = Date.now();
  const day = new Date();
  const iso = (d: Date): string => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
  const later = new Date(day.getFullYear(), day.getMonth(), day.getDate() + 4);
  const ev = (id: string, title: string, extra: Record<string, unknown>) => ({
    id, planetId: `calendar:primary-${id}`, calendarId: 'primary', calendarName: 'Work and personal calendar with a long name',
    title, location: 'Conference room 4B, second floor, east wing of the main office building', allDay: false, startDate: null, startsAt: null, endsAt: null, declined: false, joinable: true, ...extra,
  });
  return {
    events: [
      ev('a', 'All hands planning offsite with the whole company and partners', { allDay: true, startDate: iso(day), joinable: false }),
      ev('b', 'Architecture review: center composition and label collision avoidance', { startsAt: now - 10 * 60_000, endsAt: now + 25 * 60_000 }),
      ev('c', LONG_WORD, { startsAt: now + 75 * 60_000, endsAt: now + 120 * 60_000 }),
      ev('d', 'Gün sonu değerlendirme toplantısı ve haftalık planlama', { startsAt: now + 26 * 3_600_000, endsAt: now + 27 * 3_600_000 }),
      ev('e', '東京都渋谷区の非常に長い会議のタイトル', { allDay: true, startDate: iso(later), joinable: false }),
    ],
    tasks: [
      { id: 'g1', planetId: 'tasks:g1', listId: 'l1', listTitle: 'My tasks with a rather long list title', title: `Review the quarterly report and send comments to everyone, ${LONG_WORD}`, due: iso(later), notes: 'Notes that run on and on about what needs to happen before the due date so they must be truncated somewhere.', done: false, openable: true },
      { id: 'g2', planetId: 'tasks:g2', listId: 'l1', listTitle: 'My tasks with a rather long list title', title: '東京都渋谷区のタスク', due: null, notes: null, done: false, openable: true },
    ],
    lastUpdatedMs: now - 5 * 60_000,
    stale: false,
  };
}

const LONG_GOOGLE_STATUS = {
  state: 'connected' as const,
  accountLabel: 'someone.with.a.very.long.address.for.testing@example-company-with-long-name.example',
  calendars: [
    { id: 'primary', name: 'Work and personal calendar with a long name', color: null, primary: true },
    { id: 'c2', name: 'Doğum günleri ve resmî tatiller takvimi (Türkiye)', color: null, primary: false },
    { id: 'c3', name: '東京都渋谷区のチームカレンダー', color: null, primary: false },
  ],
  selectedCalendarIds: ['primary'],
  showDeclined: false,
  lastUpdatedMs: Date.now() - 120_000,
};

export const DOCK_LONG = {
  items: [
    { key: 'apps:code', planetId: 'apps:code', label: 'Visual Studio Code with a long product name', iconKey: null, pinned: true, running: true, active: true, windows: [
      { id: 'w1', title: `orbit-os - ${LONG_WORD} - Visual Studio Code`, active: true, minimized: false },
      { id: 'w2', title: '東京都渋谷区の非常に長いウィンドウタイトル - Visual Studio Code', active: false, minimized: false },
    ] },
    { key: 'apps:term', planetId: 'apps:term', label: 'Terminal', iconKey: null, pinned: true, running: true, active: false, windows: [{ id: 'w3', title: 'PowerShell - orbit-os', active: false, minimized: false }] },
    { key: 'apps:browser', planetId: 'apps:browser', label: 'Çok uzun bir tarayıcı uygulaması adı', iconKey: null, pinned: true, running: false, active: false, windows: [] },
    { key: 'exe:0123456789abcdef', planetId: null, label: 'Notepad', iconKey: null, pinned: false, running: true, active: false, windows: [{ id: 'w4', title: 'Release notes.txt - Notepad', active: false, minimized: false }] },
  ],
  separatorIndex: 3,
  battery: { percent: 100, charging: true },
};

// ---------------------------------------------------------------- surfaces
export interface Surface { readonly name: string; readonly key?: boolean; readonly run: (page: Page, theme: Theme) => Promise<void> }

/** Hovering the pill expands the island after a 250 ms dwell; this drops that one timer so the collapsed state stays put. */
const holdCollapsed = (page: Page): Promise<void> =>
  page.evaluate(() => {
    const original = window.setTimeout.bind(window);
    window.setTimeout = ((handler: TimerHandler, ms?: number, ...args: unknown[]) => (ms === 250 ? 0 : original(handler, ms, ...args))) as typeof window.setTimeout;
  });

export const settle = (page: Page, ms = 500): Promise<void> => page.waitForTimeout(ms);
export const hubReady = async (page: Page): Promise<void> => {
  await page.goto('/');
  await expect(page.getByRole('option').first()).toBeVisible();
  await settle(page, 900);
};

export const MAIN_SURFACES: readonly Surface[] = [
  { name: 'orbit-hub-empty', key: true, run: async (p, theme) => { await installMockIpc(p, { planets: FIXTURE_PLANETS, theme }); await hubReady(p); } },
  { name: 'orbit-hub-filled', key: true, run: async (p, theme) => { await installMockIpc(p, { planets: longPlanets(), theme }); await hubReady(p); } },
  { name: 'orbit-hub-now', key: true, run: async (p, theme) => { await installMockIpc(p, { planets: hubNowPlanets(), theme }); await hubReady(p); } },
  { name: 'palette-long', key: true, run: async (p, theme) => {
    await installMockIpc(p, { planets: longPlanets(), theme }); await hubReady(p);
    await p.getByRole('listbox', { name: 'Planets' }).focus();
    await p.keyboard.press('/');
    await expect(p.getByRole('combobox', { name: 'Search planets' })).toBeVisible();
    await p.keyboard.type('e');
    await settle(p, 500);
  } },
  { name: 'onboarding-1', run: async (p, theme) => { await installMockIpc(p, { planets: longPlanets(), theme, onboardingCompleted: false }); await p.goto('/'); await settle(p, 800); } },
  { name: 'onboarding-2', run: async (p, theme) => {
    await installMockIpc(p, { planets: longPlanets(), theme, onboardingCompleted: false }); await p.goto('/'); await settle(p, 500);
    await p.getByRole('button', { name: 'Use Orbit as my desktop' }).click();
    await expect(p.getByRole('heading', { name: 'Choose your apps' })).toBeVisible();
    await settle(p, 500);
  } },
  { name: 'settings', key: true, run: async (p, theme) => {
    await installMockIpc(p, { planets: longPlanets(), theme, googleStatus: LONG_GOOGLE_STATUS, googleData: longGoogle() });
    await hubReady(p);
    await p.getByRole('button', { name: 'Settings' }).click();
    await expect(p.getByRole('heading', { level: 1 })).toBeVisible();
    await settle(p, 700);
  } },
  { name: 'onboarding-3', run: async (p, theme) => {
    await installMockIpc(p, { planets: longPlanets(), theme, onboardingCompleted: false }); await p.goto('/'); await settle(p, 500);
    await p.getByRole('button', { name: 'Use Orbit as my desktop' }).click();
    await p.getByRole('button', { name: 'Skip' }).click();
    await expect(p.getByRole('heading', { name: 'Add a calendar' })).toBeVisible();
    await settle(p, 500);
  } },
  { name: 'settings-connections-empty', key: true, run: async (p, theme) => {
    await installMockIpc(p, { planets: longPlanets(), theme, googleStatus: { state: 'notConfigured' } });
    await hubReady(p);
    await p.getByRole('button', { name: 'Settings' }).click();
    await p.getByRole('button', { name: 'Connections', exact: true }).click();
    await p.getByRole('button', { name: 'Show setup steps' }).click();
    await expect(p.getByTestId('feeds-empty')).toBeVisible();
    await settle(p, 700);
  } },
  { name: 'settings-connections-filled', key: true, run: async (p, theme) => {
    await installMockIpc(p, {
      planets: longPlanets(), theme, googleStatus: { state: 'reauthNeeded', error: 'invalidGrant' },
      googleClient: { clientId: 'a-rather-long-client-identifier-1234567890.apps.example.test', hasSecret: true, source: 'saved' },
      feeds: [
        { id: 'f1', name: 'A shared team calendar with a really long display name for the whole department', eventCount: 12, lastUpdatedMs: Date.now() - 120_000, maskedUrl: 'calendar.a-very-long-host-name.example.com/••••' },
        { id: 'f2', name: 'Takvim', lastError: 'notFound' },
        { id: 'f3', name: 'Disabled', enabled: false },
      ],
    });
    await hubReady(p);
    await p.getByRole('button', { name: 'Settings' }).click();
    await p.getByRole('button', { name: 'Connections', exact: true }).click();
    await expect(p.getByTestId('feed-row')).toHaveCount(3);
    await settle(p, 700);
  } },
];

export const ISLAND_TABS = ['Workbench', 'Calendar', 'Search', 'Notes', 'Tasks', 'Controls', 'Music', 'Widgets'] as const;

const LONG_SESSIONS = [
  { id: 'a', source: 'A player with a rather long application name', title: 'A very long track title that must be clipped instead of pushing the controls out of the card', artist: 'An artist with a long name, featuring another artist with a long name', state: 'playing' as const, canPlayPause: true, canNext: true, canPrevious: true, thumbnail: null },
  { id: 'b', source: 'Browser', title: 'Short', artist: 'Someone', state: 'paused' as const, canPlayPause: true, canNext: false, canPrevious: false, thumbnail: null },
];
const LONG_ZONES = ['America/Argentina/Buenos_Aires', 'Asia/Kolkata', 'Pacific/Honolulu', 'Europe/Istanbul'];
export async function openIsland(page: Page, theme: Theme, opts: { empty?: boolean; delay?: number; error?: string; activeApp?: string } = {}): Promise<void> {
  await installMockIpc(page, {
    planets: opts.empty ? FIXTURE_PLANETS : longPlanets(),
    theme,
    notes: opts.empty ? [] : LONG_NOTES,
    todos: opts.empty ? [] : LONG_TODOS,
    googleStatus: opts.empty ? { state: 'disconnected' } : LONG_GOOGLE_STATUS,
    googleData: opts.empty ? { events: [], tasks: [] } : longGoogle(),
    islandTabs: ['workbench', 'agenda', 'search', 'notes', 'todo', 'controls', 'music', 'widgets'],
    islandWorldClocks: opts.empty ? [] : LONG_ZONES,
    media: { sessions: opts.empty ? [] : LONG_SESSIONS, current: opts.empty ? null : 'a' },
    controls: { power: 'available', volume: { level: 64, muted: false }, launchers: true },
    ...(opts.activeApp === undefined ? {} : { islandActiveApp: true, activeApp: { name: opts.activeApp, iconKey: null } }),
    ...(opts.delay === undefined ? {} : { planetsDelayMs: opts.delay }),
    ...(opts.error === undefined ? {} : { planetsError: opts.error }),
  });
  await page.goto('/?surface=island');
  await expect(page.getByTestId('island-pill')).toBeVisible();
}
export const ISLAND_SURFACES: Surface[] = [
  { name: 'island-collapsed', run: async (p, t) => { await openIsland(p, t); await settle(p, 400); } },
  { name: 'island-collapsed-app', key: true, run: async (p, t) => { await openIsland(p, t, { activeApp: 'A program with a very long display name indeed' }); await holdCollapsed(p); await p.getByTestId('island-pill').hover(); await expect(p.getByTestId('island-active-app')).toBeVisible(); await settle(p, 400); } },
  ...[false, true].flatMap((empty) => ISLAND_TABS.map<Surface>((tab) => ({
    name: `island-${tab.toLowerCase()}-${empty ? 'empty' : 'filled'}`,
    key: !empty,
    run: async (p, t) => {
      await openIsland(p, t, { empty });
      await p.getByTestId('island-pill').click();
      await expect(p.getByTestId('island-expanded')).toHaveAttribute('data-open', 'true');
      await p.getByRole('tab', { name: tab }).click();
      await settle(p, 700);
      await p.evaluate(() => { for (const b of document.querySelectorAll('[class*="panelBody"]')) b.scrollTop = b.scrollHeight; });
      await settle(p, 100);
    },
  }))),
  { name: 'island-workbench-loading', run: async (p, t) => { await openIsland(p, t, { delay: 20000 }); await p.getByTestId('island-pill').click(); await settle(p, 800); } },
  { name: 'island-workbench-error', run: async (p, t) => { await openIsland(p, t, { error: 'Provider refresh failed with a rather long diagnostic message' }); await p.getByTestId('island-pill').click(); await settle(p, 800); } },
];

export const DOCK_SURFACES: readonly Surface[] = [
  { name: 'dock-states', key: true, run: async (p, theme) => {
    await installMockIpc(p, { planets: [], theme, dockSnapshot: DOCK_LONG });
    await p.goto('/?surface=dock');
    await expect(p.getByTestId('dock-bar')).toBeVisible();
    await settle(p, 600);
  } },
  { name: 'dock-card', run: async (p, theme) => {
    await installMockIpc(p, { planets: [], theme, dockSnapshot: DOCK_LONG });
    await p.goto('/?surface=dock');
    await expect(p.getByTestId('dock-bar')).toBeVisible();
    await settle(p, 500);
    await p.getByTestId('dock-item-apps:code').click();
    await expect(p.getByTestId('dock-window-card')).toBeVisible();
    await settle(p, 500);
  } },
  { name: 'dock-menu', run: async (p, theme) => {
    await installMockIpc(p, { planets: [], theme, dockSnapshot: DOCK_LONG });
    await p.goto('/?surface=dock');
    await expect(p.getByTestId('dock-bar')).toBeVisible();
    await settle(p, 500);
    await p.getByTestId('dock-item-apps:browser').click({ button: 'right' });
    await settle(p, 500);
  } },
  { name: 'dock-empty', run: async (p, theme) => {
    await installMockIpc(p, { planets: [], theme, dockSnapshot: { items: [], separatorIndex: null, battery: null } });
    await p.goto('/?surface=dock');
    await expect(p.getByTestId('dock-bar')).toBeVisible();
    await settle(p, 500);
  } },
];

