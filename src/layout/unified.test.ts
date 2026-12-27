import { describe, expect, it } from 'vitest';
import type { EnginePlanet } from '../engine';
import {
  UNIFIED_ORBITS,
  collapsedSetupHints,
  orbitLabel,
  orbitsForUnified,
  selectOrbitPlanets,
} from './unified';

function planet(
  id: string,
  orbitId: string,
  hidden = false,
  startsAt: number | null = null,
  endsAt: number | null = null,
): EnginePlanet {
  return { id, orbitId, weight: 0.5, urgency: 'none', pinnedSlot: null, hidden, startsAt, endsAt };
}

describe('unified app-only layout (ADR-0022)', () => {
  it('defines Favorites, Frequent, and arcs-only Day from the center out', () => {
    expect(UNIFIED_ORBITS.map((o) => o.id)).toEqual(['favorites', 'frequent', 'day']);
    expect(UNIFIED_ORBITS.map((o) => o.label)).toEqual(['Favorites', 'Frequent', 'Day']);
    const day = UNIFIED_ORBITS.find((o) => o.id === 'day');
    expect(day?.positioning).toBe('clock');
    expect(day?.arcsOnly).toBe(true);
    expect(UNIFIED_ORBITS.filter((o) => o.id !== 'day').every((o) => o.positioning === 'slots')).toBe(true);
  });

  it('filters orbit membership to selected apps plus timed Day arcs only', () => {
    const t0 = Date.UTC(2026, 5, 15, 10, 0);
    const t1 = Date.UTC(2026, 5, 15, 11, 0);
    const planets = [
      planet('apps:fav', 'tools'),
      planet('apps:freq', 'tools'),
      planet('apps:other', 'tools'),
      planet('apps:hidden', 'tools', true),
      planet('git:repo', 'projects'),
      planet('claude-sessions:1', 'now'),
      planet('skills:review', 'skills'),
      planet('calendar:meet', 'day', false, t0, t1),
      planet('tasks:todo', 'day', false, null, null),
    ];
    const display = new Map([
      ['apps:fav', { providerId: 'apps' }],
      ['apps:freq', { providerId: 'apps' }],
      ['apps:other', { providerId: 'apps' }],
      ['apps:hidden', { providerId: 'apps' }],
      ['git:repo', { providerId: 'git' }],
      ['claude-sessions:1', { providerId: 'claude-sessions' }],
      ['skills:review', { providerId: 'skills' }],
      ['calendar:meet', { providerId: 'calendar' }],
      ['tasks:todo', { providerId: 'tasks' }],
    ]);

    const filtered = selectOrbitPlanets(planets, display, {
      favorites: ['apps:fav', 'apps:hidden'],
      frequent: ['apps:freq'],
      newlyAdded: ['apps:freq'],
    });
    expect(filtered.map((p) => [p.id, p.orbitId])).toEqual([
      ['apps:fav', 'favorites'],
      ['apps:freq', 'frequent'],
      ['calendar:meet', 'day'],
    ]);
  });

  it('collapses empty orbits and includes arcs-only Day ring when apps are present', () => {
    const configs = orbitsForUnified([planet('apps:code', 'favorites')]);
    expect(configs.map((c) => [c.id, c.ringIndex])).toEqual([
      ['favorites', 0],
      ['day', 1],
    ]);
    expect(configs[1]?.positioning).toBe('clock');
    expect(configs[1]?.arcsOnly).toBe(true);
    expect(orbitsForUnified([])).toEqual([]);
  });

  it('appends unknown custom orbits cleanly after known orbits', () => {
    const configs = orbitsForUnified([planet('apps:1', 'favorites'), planet('custom:1', 'notes')]);
    expect(configs.map((c) => c.id)).toEqual(['favorites', 'day', 'notes']);
    expect(configs[2]?.ringIndex).toBe(2);
  });

  it('returns setup hints for collapsed Day ring and formats orbit labels', () => {
    const hints = collapsedSetupHints([planet('apps:code', 'favorites')]);
    expect(hints.map((h) => h.orbitId)).toEqual(['day']);
    expect(hints[0]?.text).toBe('Add a calendar');
    expect(orbitLabel('favorites')).toBe('Favorites');
    expect(orbitLabel('frequent')).toBe('Frequent');
    expect(orbitLabel('day')).toBe('Day');
    expect(orbitLabel('projects')).toBe('Projects');
    expect(orbitLabel('notes')).toBe('Notes');
  });
});
