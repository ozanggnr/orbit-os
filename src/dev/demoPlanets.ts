// Demo planets for development and the perf page. Never imported by production code paths:
// useDemoPlanets loads it only in DEV or in a build made with VITE_ORBIT_DEMO set.
import type { EnginePlanet } from '../engine';
import type { OrbitAppsInfo } from '../ipc/generated';
import type { PlanetDisplay } from '../ipc/mapping';

export const DEMO_SMALL_COUNT = 24;
export const DEMO_LARGE_COUNT = 200;
const DEMO_MAX_COUNT = 500;

const APP_ORBITS = ['favorites', 'frequent'] as const;
const GLYPHS = ['orbit', 'rocket', 'plug', 'monitor', 'keyboard', 'palette', 'settings', 'info'] as const;
const NAMES = ['Atlas', 'Beacon', 'Cipher', 'Delta', 'Ember', 'Flux', 'Gamma', 'Helix', 'Ion', 'Joule'] as const;
const WEIGHT_STEPS = 100;
const WEIGHT_STRIDE = 37;
const URGENT_EVERY = 17;
const SOON_EVERY = 11;
const BADGE_EVERY = 5;

export interface DemoPlanets {
  readonly planets: readonly EnginePlanet[];
  readonly display: ReadonlyMap<string, PlanetDisplay>;
  readonly orbitApps: OrbitAppsInfo;
}

interface SeedEntry {
  readonly id: string;
  readonly providerId: string;
  readonly orbitId: string;
  readonly title: string;
  readonly subtitle: string | null;
  readonly glyph: (typeof GLYPHS)[number];
  readonly weight: number;
  readonly urgency: EnginePlanet['urgency'];
  readonly badge: string | number | null;
  readonly primaryAction: string;
  readonly isNew?: boolean;
  readonly startHour?: number;
  readonly startMin?: number;
  readonly durationMin?: number;
  readonly relativeMinutesFromNow?: number;
}

function todayAt(nowMs: number, hour: number, minute: number): number {
  const d = new Date(nowMs);
  d.setHours(hour, minute, 0, 0);
  return d.getTime();
}

function seedEntries(): readonly SeedEntry[] {
  return [
    // Favorites (apps)
    { id: 'apps:editor', providerId: 'apps', orbitId: 'favorites', title: 'Code Editor', subtitle: 'Editor', glyph: 'monitor', weight: 0.94, urgency: 'none', badge: null, primaryAction: 'open' },
    { id: 'apps:terminal', providerId: 'apps', orbitId: 'favorites', title: 'Terminal', subtitle: 'Shell', glyph: 'keyboard', weight: 0.88, urgency: 'none', badge: null, primaryAction: 'open' },
    { id: 'apps:browser', providerId: 'apps', orbitId: 'favorites', title: 'Browser', subtitle: 'Web', glyph: 'orbit', weight: 0.84, urgency: 'none', badge: null, primaryAction: 'open' },
    { id: 'apps:sketchpad', providerId: 'apps', orbitId: 'favorites', title: 'Sketchpad', subtitle: 'Design', glyph: 'palette', weight: 0.78, urgency: 'none', badge: null, primaryAction: 'open' },
    { id: 'apps:chat', providerId: 'apps', orbitId: 'favorites', title: 'Team Chat', subtitle: 'Comms', glyph: 'plug', weight: 0.74, urgency: 'now', badge: 3, primaryAction: 'open' },
    { id: 'apps:notebook', providerId: 'apps', orbitId: 'favorites', title: 'Notebook', subtitle: 'Notes', glyph: 'info', weight: 0.68, urgency: 'none', badge: null, primaryAction: 'open' },

    // Frequent (auto-added apps)
    { id: 'apps:containers', providerId: 'apps', orbitId: 'frequent', title: 'Containers', subtitle: 'Services', glyph: 'rocket', weight: 0.72, urgency: 'none', badge: null, primaryAction: 'open' },
    { id: 'apps:music', providerId: 'apps', orbitId: 'frequent', title: 'Music', subtitle: 'Audio', glyph: 'orbit', weight: 0.65, urgency: 'none', badge: null, primaryAction: 'open' },
    { id: 'apps:issues', providerId: 'apps', orbitId: 'frequent', title: 'Issue Tracker', subtitle: 'Issues', glyph: 'settings', weight: 0.62, urgency: 'soon', badge: 2, primaryAction: 'open', isNew: true },
    { id: 'apps:docs', providerId: 'apps', orbitId: 'frequent', title: 'Docs', subtitle: 'Docs', glyph: 'info', weight: 0.56, urgency: 'none', badge: null, primaryAction: 'open' },
    { id: 'apps:requests', providerId: 'apps', orbitId: 'frequent', title: 'API Client', subtitle: 'Requests', glyph: 'plug', weight: 0.52, urgency: 'none', badge: null, primaryAction: 'open' },
    { id: 'apps:explorer', providerId: 'apps', orbitId: 'frequent', title: 'Files', subtitle: 'Explorer', glyph: 'monitor', weight: 0.48, urgency: 'none', badge: null, primaryAction: 'open' },

    // Day (timed calendar events -> arcs on the arcs-only Day ring, plus Agenda panel & palette)
    { id: 'calendar:standup', providerId: 'calendar', orbitId: 'day', title: 'Morning Standup', subtitle: 'Meet · Core Team', glyph: 'monitor', weight: 0.75, urgency: 'none', badge: null, primaryAction: 'open', startHour: 9, startMin: 30, durationMin: 30 },
    { id: 'calendar:next', providerId: 'calendar', orbitId: 'day', title: 'Architecture Sync', subtitle: 'Room 4B', glyph: 'monitor', weight: 0.88, urgency: 'soon', badge: 'next', primaryAction: 'open', relativeMinutesFromNow: 25, durationMin: 45 },
    { id: 'calendar:design', providerId: 'calendar', orbitId: 'day', title: 'Design Review', subtitle: 'Zoom · Galaxy UI', glyph: 'palette', weight: 0.7, urgency: 'none', badge: null, primaryAction: 'open', startHour: 14, startMin: 0, durationMin: 45 },
    { id: 'calendar:overlap', providerId: 'calendar', orbitId: 'day', title: 'Security Triage', subtitle: 'Meet · Rust Core', glyph: 'settings', weight: 0.66, urgency: 'none', badge: null, primaryAction: 'open', startHour: 14, startMin: 15, durationMin: 45 },
    { id: 'calendar:oneonone', providerId: 'calendar', orbitId: 'day', title: '1:1 with Alex', subtitle: 'Coffee chat', glyph: 'info', weight: 0.6, urgency: 'none', badge: null, primaryAction: 'open', startHour: 16, startMin: 30, durationMin: 30 },

    // Non-app items (in store for palette, hub, and optional panels; never drawn on the orbit)
    { id: 'claude-sessions:1', providerId: 'claude-sessions', orbitId: 'now', title: 'Galaxy renderer pass', subtitle: 'orbit-os · active', glyph: 'orbit', weight: 0.92, urgency: 'now', badge: 'live', primaryAction: 'open' },
    { id: 'claude-sessions:2', providerId: 'claude-sessions', orbitId: 'now', title: 'Auto-add ranking tests', subtitle: 'orbit-os · 4m ago', glyph: 'orbit', weight: 0.78, urgency: 'none', badge: null, primaryAction: 'open' },
    { id: 'git:orbit-os', providerId: 'git', orbitId: 'projects', title: 'orbit-os', subtitle: 'v2 · 4 modified', glyph: 'rocket', weight: 0.95, urgency: 'none', badge: 4, primaryAction: 'open' },
    { id: 'git:skills-mcp', providerId: 'git', orbitId: 'projects', title: 'skills-mcp', subtitle: 'main · clean', glyph: 'rocket', weight: 0.72, urgency: 'none', badge: null, primaryAction: 'open' },
    { id: 'tasks:ui1', providerId: 'tasks', orbitId: 'day', title: 'Verify UI-1 exit criteria', subtitle: 'Due today', glyph: 'keyboard', weight: 0.7, urgency: 'soon', badge: null, primaryAction: 'open' },
    { id: 'skills:code-reviewer', providerId: 'skills', orbitId: 'skills', title: 'code-reviewer', subtitle: 'Quality review', glyph: 'settings', weight: 0.7, urgency: 'none', badge: null, primaryAction: 'open' },
    { id: 'skills:security-reviewer', providerId: 'skills', orbitId: 'skills', title: 'security-reviewer', subtitle: 'Security audit', glyph: 'settings', weight: 0.68, urgency: 'none', badge: null, primaryAction: 'open' },
  ];
}

function pick<T>(items: readonly T[], index: number): T {
  return items[index % items.length] as T;
}

export function demoPlanets(count: number, nowMs: number = Math.floor(Date.now() / 60_000) * 60_000): DemoPlanets {
  const planets: EnginePlanet[] = [];
  const display = new Map<string, PlanetDisplay>();
  const favorites: string[] = [];
  const frequent: string[] = [];
  const newlyAdded: string[] = [];
  const seeds = seedEntries();

  const limit = Math.min(count, seeds.length);
  for (let index = 0; index < limit; index += 1) {
    const seed = seeds[index]!;
    let startsAt: number | null = null;
    let endsAt: number | null = null;
    if (seed.relativeMinutesFromNow !== undefined) {
      startsAt = nowMs + seed.relativeMinutesFromNow * 60_000;
      endsAt = seed.durationMin !== undefined ? startsAt + seed.durationMin * 60_000 : null;
    } else if (seed.startHour !== undefined) {
      startsAt = todayAt(nowMs, seed.startHour, seed.startMin ?? 0);
      endsAt = seed.durationMin !== undefined ? startsAt + seed.durationMin * 60_000 : null;
    }
    planets.push({
      id: seed.id,
      orbitId: seed.orbitId,
      weight: seed.weight,
      urgency: seed.urgency,
      pinnedSlot: null,
      hidden: false,
      startsAt,
      endsAt,
    });
    display.set(seed.id, {
      id: seed.id,
      providerId: seed.providerId,
      title: seed.title,
      subtitle: seed.subtitle,
      icon: { kind: 'glyph', id: seed.glyph },
      badge: seed.badge,
      primaryAction: seed.primaryAction,
    });
    if (seed.providerId === 'apps') {
      if (seed.orbitId === 'favorites') favorites.push(seed.id);
      else if (seed.orbitId === 'frequent') {
        frequent.push(seed.id);
        if (seed.isNew === true) newlyAdded.push(seed.id);
      }
    }
  }

  for (let index = seeds.length; index < count; index += 1) {
    const id = `apps:demo-${index}`;
    const orbitId = pick(APP_ORBITS, index);
    const urgency = index % URGENT_EVERY === URGENT_EVERY - 1 ? 'now' : index % SOON_EVERY === SOON_EVERY - 1 ? 'soon' : 'none';
    planets.push({
      id,
      orbitId,
      weight: ((index * WEIGHT_STRIDE) % WEIGHT_STEPS) / WEIGHT_STEPS,
      urgency,
      pinnedSlot: null,
      hidden: false,
      startsAt: null,
      endsAt: null,
    });
    display.set(id, {
      id,
      providerId: 'apps',
      title: `${pick(NAMES, index)} ${index + 1}`,
      subtitle: `App ${index + 1}`,
      icon: { kind: 'glyph', id: pick(GLYPHS, index) },
      badge: index % BADGE_EVERY === 0 ? (index % 9) + 1 : null,
      primaryAction: 'open',
    });
    if (orbitId === 'favorites') favorites.push(id);
    else frequent.push(id);
  }

  return { planets, display, orbitApps: { favorites, frequent, newlyAdded } };
}

/** App-only demo set of exact `appCount` apps (Favorites + Frequent) plus Day ring arcs for benchmarks. */
export function demoOrbitApps(appCount: number, nowMs: number = Math.floor(Date.now() / 60_000) * 60_000): DemoPlanets {
  const planets: EnginePlanet[] = [];
  const display = new Map<string, PlanetDisplay>();
  const favorites: string[] = [];
  const frequent: string[] = [];
  const favCount = Math.min(8, Math.ceil(appCount / 3));

  for (let i = 0; i < appCount; i += 1) {
    const id = `apps:bench-${i}`;
    const orbitId = i < favCount ? 'favorites' : 'frequent';
    planets.push({
      id,
      orbitId,
      weight: 0.35 + ((i * 23) % 60) / 100,
      urgency: i === 0 ? 'now' : 'none',
      pinnedSlot: null,
      hidden: false,
      startsAt: null,
      endsAt: null,
    });
    display.set(id, {
      id,
      providerId: 'apps',
      title: `${pick(NAMES, i)} ${i + 1}`,
      subtitle: orbitId === 'favorites' ? 'Favorite' : 'Frequent',
      icon: { kind: 'glyph', id: pick(GLYPHS, i) },
      badge: i % 6 === 0 ? 2 : null,
      primaryAction: 'open',
    });
    if (orbitId === 'favorites') favorites.push(id);
    else frequent.push(id);
  }

  const dayEvents: ReadonlyArray<readonly [string, string, number, number]> = [
    ['calendar:b1', 'Morning Standup', 9.5, 10],
    ['calendar:b2', 'Design Review', 14, 15],
    ['calendar:b3', 'Sync', 16.5, 17],
  ];
  for (const [id, title, startH, endH] of dayEvents) {
    const startsAt = todayAt(nowMs, Math.floor(startH), Math.round((startH % 1) * 60));
    const endsAt = todayAt(nowMs, Math.floor(endH), Math.round((endH % 1) * 60));
    planets.push({ id, orbitId: 'day', weight: 0.7, urgency: 'none', pinnedSlot: null, hidden: false, startsAt, endsAt });
    display.set(id, { id, providerId: 'calendar', title, subtitle: 'Meeting', icon: { kind: 'glyph', id: 'monitor' }, badge: null, primaryAction: 'open' });
  }

  return { planets, display, orbitApps: { favorites, frequent, newlyAdded: [] } };
}

/** `?demo` or `?demo=24` -> 24, `?demo=200` -> 200, no flag -> null. */
export function demoCountFromSearch(search: string): number | null {
  const value = new URLSearchParams(search).get('demo');
  if (value === null) return null;
  const count = Number.parseInt(value, 10);
  if (!Number.isFinite(count) || count <= 1) return DEMO_SMALL_COUNT;
  return Math.min(count, DEMO_MAX_COUNT);
}
