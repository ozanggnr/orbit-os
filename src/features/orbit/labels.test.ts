import { describe, expect, it } from 'vitest';
import { describePlanetChanges, planetLabel } from './labels';
import type { MirrorPlanet } from './labels';

function planet(overrides: Partial<MirrorPlanet> = {}): MirrorPlanet {
  return { id: 'p1', title: 'Terminal', subtitle: null, badge: null, urgency: 'none', ...overrides };
}

describe('planetLabel', () => {
  it('is just the title for a plain planet', () => {
    expect(planetLabel(planet())).toBe('Terminal');
  });

  it('adds subtitle, badge and urgency in that order', () => {
    expect(planetLabel(planet({ subtitle: 'Windows Terminal', badge: 3, urgency: 'now' }))).toBe(
      'Terminal, Windows Terminal, badge 3, urgent',
    );
  });

  it('says soon for upcoming items and accepts a text badge', () => {
    expect(planetLabel(planet({ badge: 'new', urgency: 'soon' }))).toBe('Terminal, badge new, due soon');
  });

  it('skips an empty subtitle and a zero or empty badge', () => {
    expect(planetLabel(planet({ subtitle: '', badge: 0 }))).toBe('Terminal');
    expect(planetLabel(planet({ badge: '' }))).toBe('Terminal');
  });
});

describe('describePlanetChanges', () => {
  it('says nothing when nothing changed', () => {
    expect(describePlanetChanges([planet()], [planet()])).toBe('');
  });

  it('says nothing for the first list (no previous)', () => {
    expect(describePlanetChanges(null, [planet()])).toBe('');
  });

  it('reports added and removed planets by title', () => {
    const before = [planet({ id: 'a', title: 'Alpha' }), planet({ id: 'b', title: 'Beta' })];
    const after = [planet({ id: 'b', title: 'Beta' }), planet({ id: 'c', title: 'Gamma' })];
    expect(describePlanetChanges(before, after)).toBe('Gamma added. Alpha removed.');
  });

  it('summarizes long lists of changes instead of reading all of them', () => {
    const after = Array.from({ length: 8 }, (_, index) => planet({ id: `n${index}`, title: `N${index}` }));
    expect(describePlanetChanges([], after)).toBe('8 planets added.');
  });

  it('reports a planet that became urgent', () => {
    expect(describePlanetChanges([planet()], [planet({ urgency: 'now' })])).toBe('Terminal is now urgent.');
  });

  it('reports a badge change', () => {
    expect(describePlanetChanges([planet({ badge: 1 })], [planet({ badge: 4 })])).toBe('Terminal badge 4.');
  });
});
