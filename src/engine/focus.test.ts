import { describe, expect, it } from 'vitest';
import { moveFocus, reconcileFocus } from './focus';
import type { Scene, SceneOrbit, ScenePlanet } from './types';

function orbit(id: string, ringIndex: number): SceneOrbit {
  return { id, ringIndex, radius: 100 + ringIndex * 100, positioning: 'slots' };
}

function planet(id: string, orbitId: string, slot: number, angle: number): ScenePlanet {
  return { id, orbitId, slot, x: 0, y: 0, size: 44, angle, state: 'idle', presence: 1 };
}

function sceneOf(planets: ScenePlanet[], orbits: SceneOrbit[] = [orbit('now', 0), orbit('projects', 1), orbit('tools', 2)]): Scene {
  return {
    monitorId: 'primary',
    width: 800,
    height: 600,
    hub: { x: 400, y: 300, radius: 56 },
    orbits,
    planets,
    overflowIds: [],
    clockMarkers: [],
    clockArcs: [],
  };
}

/** now: slots 0,10,20. projects: angles 0.9 and 2.5. tools: one planet at angle 6.2. */
function sampleScene(): Scene {
  return sceneOf([
    planet('n0', 'now', 0, 0.1),
    planet('n10', 'now', 10, 1.0),
    planet('n20', 'now', 20, 2.0),
    planet('p-near', 'projects', 12, 0.9),
    planet('p-far', 'projects', 40, 2.5),
    planet('t-wrap', 'tools', 60, 6.2),
  ]);
}

describe('moveFocus with no focused planet', () => {
  it('focuses the first planet by ring then slot', () => {
    expect(moveFocus(sampleScene(), null, 'ArrowRight')).toBe('n0');
  });

  it('returns null for an empty scene', () => {
    expect(moveFocus(sceneOf([]), null, 'ArrowDown')).toBeNull();
  });

  it('falls back to the first planet when the focused id is not in the scene', () => {
    expect(moveFocus(sampleScene(), 'gone', 'ArrowLeft')).toBe('n0');
  });
});

describe('moveFocus left and right along the orbit', () => {
  it('moves to the next planet by slot order', () => {
    expect(moveFocus(sampleScene(), 'n10', 'ArrowRight')).toBe('n20');
  });

  it('wraps from the last planet back to the first', () => {
    expect(moveFocus(sampleScene(), 'n20', 'ArrowRight')).toBe('n0');
  });

  it('wraps from the first planet to the last', () => {
    expect(moveFocus(sampleScene(), 'n0', 'ArrowLeft')).toBe('n20');
  });

  it('stays on a lone planet', () => {
    expect(moveFocus(sceneOf([planet('solo', 'tools', 5, 1)]), 'solo', 'ArrowRight')).toBe('solo');
  });
});

describe('moveFocus up and down between orbits', () => {
  it('moves outward to the nearest-angle planet on the adjacent orbit', () => {
    expect(moveFocus(sampleScene(), 'n10', 'ArrowDown')).toBe('p-near');
  });

  it('moves inward to the nearest-angle planet on the inner orbit', () => {
    expect(moveFocus(sampleScene(), 'p-far', 'ArrowUp')).toBe('n20');
  });

  it('uses the short way around the circle when comparing angles', () => {
    expect(moveFocus(sceneOf([planet('a', 'now', 0, 0.05), planet('b', 'projects', 1, 6.25), planet('c', 'projects', 2, 3.0)]), 'a', 'ArrowDown')).toBe('b');
  });

  it('skips empty orbits in the direction of travel', () => {
    const scene = sceneOf([planet('n', 'now', 0, 1), planet('t', 'tools', 4, 1.1)]);
    expect(moveFocus(scene, 'n', 'ArrowDown')).toBe('t');
  });

  it('stays put at the outermost or innermost orbit', () => {
    expect(moveFocus(sampleScene(), 't-wrap', 'ArrowDown')).toBe('t-wrap');
    expect(moveFocus(sampleScene(), 'n10', 'ArrowUp')).toBe('n10');
  });
});

describe('reconcileFocus', () => {
  it('keeps the focused planet when it is still present', () => {
    expect(reconcileFocus(sampleScene(), { id: 'n10', orbitId: 'now', slot: 10 })).toBe('n10');
  });

  it('falls back to the nearest slot on the same orbit when the planet is removed', () => {
    const scene = sceneOf([planet('n0', 'now', 0, 0), planet('n12', 'now', 12, 1.2), planet('p', 'projects', 3, 0)]);
    expect(reconcileFocus(scene, { id: 'gone', orbitId: 'now', slot: 10 })).toBe('n12');
  });

  it('falls back to the first focusable planet when the orbit is empty', () => {
    const scene = sceneOf([planet('p', 'projects', 3, 0)]);
    expect(reconcileFocus(scene, { id: 'gone', orbitId: 'now', slot: 10 })).toBe('p');
  });

  it('starts at the first focusable planet with no previous focus', () => {
    expect(reconcileFocus(sampleScene(), null)).toBe('n0');
  });

  it('returns null when the scene has no planets', () => {
    expect(reconcileFocus(sceneOf([]), null)).toBeNull();
  });
});

describe('focus edge cases', () => {
  it('ranks planets on an orbit missing from the scene as ring 0', () => {
    const scene = sceneOf([planet('ghost', 'ghost-orbit', 0, 0), planet('n', 'now', 0, 0)], [orbit('now', 0)]);
    expect(moveFocus(scene, null, 'ArrowRight')).toBe('ghost');
  });

  it('leaves focus alone when the focused planet orbit is not in the scene', () => {
    const scene = sceneOf([planet('ghost', 'ghost-orbit', 0, 0), planet('n', 'now', 0, 0)], [orbit('now', 0)]);
    expect(moveFocus(scene, 'ghost', 'ArrowDown')).toBe('ghost');
  });
});
