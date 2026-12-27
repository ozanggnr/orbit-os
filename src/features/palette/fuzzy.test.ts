import { describe, expect, it } from 'vitest';
import { rankPlanets, scoreMatch } from './fuzzy';
import type { PaletteItem } from './fuzzy';

function item(id: string, title: string, orbitId = 'tools', subtitle: string | null = null, weight = 0.5): PaletteItem {
  return { id, title, subtitle, orbitId, weight };
}

describe('palette fuzzy scorer', () => {
  it('returns null when characters do not appear in order', () => {
    expect(scoreMatch('xyz', 'Visual Studio Code')).toBeNull();
    expect(scoreMatch('dc', 'Code')).toBeNull();
  });

  it('ranks exact and prefix matches above loose subsequences', () => {
    const exact = scoreMatch('code', 'Code')!;
    const prefix = scoreMatch('code', 'Code Insiders')!;
    const wordStart = scoreMatch('code', 'Visual Studio Code')!;
    const scattered = scoreMatch('code', 'Cloud Object Data Engine')!;

    expect(exact).toBeGreaterThan(prefix);
    expect(prefix).toBeGreaterThan(wordStart);
    expect(wordStart).toBeGreaterThan(scattered);
  });

  it('filters by orbit and ranks matching planets including overflow items', () => {
    const all = [
      item('apps:term', 'Windows Terminal', 'tools', null, 0.4),
      item('apps:code', 'Visual Studio Code', 'tools', null, 0.7),
      item('git:orbit', 'orbit-os', 'projects', 'main · changes', 0.9),
      item('skills:code', 'code-review', 'skills', '/code-review', 0.5),
    ];

    const global = rankPlanets(all, 'code', null);
    expect(global.map((i) => i.id)).toEqual(['skills:code', 'apps:code']);

    const toolsOnly = rankPlanets(all, 'code', 'tools');
    expect(toolsOnly.map((i) => i.id)).toEqual(['apps:code']);

    // Empty query returns all items in the orbit sorted by weight then title.
    const emptyProjects = rankPlanets(all, '', 'projects');
    expect(emptyProjects.map((i) => i.id)).toEqual(['git:orbit']);
  });
});
