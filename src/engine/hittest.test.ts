import { describe, expect, it } from 'vitest';
import { hitTest, hitTestClockArc } from './hittest';
import type { Scene, SceneClockArc, ScenePlanet } from './types';

function scenePlanet(id: string, x: number, y: number, size: number): ScenePlanet {
  return { id, orbitId: 'projects', slot: 0, x, y, size, angle: 0, state: 'idle', presence: 1 };
}

function sceneWith(planets: ScenePlanet[]): Scene {
  return {
    monitorId: 'primary',
    width: 800,
    height: 600,
    hub: { x: 400, y: 300, radius: 56 },
    orbits: [],
    planets,
    overflowIds: [],
    clockMarkers: [],
    clockArcs: [],
  };
}

describe('hitTest', () => {
  it('returns the planet id when the point is inside its circle', () => {
    const scene = sceneWith([scenePlanet('a', 100, 100, 44)]);
    expect(hitTest(scene, 110, 100)).toBe('a');
  });

  it('returns null when the point is outside every circle', () => {
    const scene = sceneWith([scenePlanet('a', 100, 100, 44)]);
    expect(hitTest(scene, 130, 100)).toBeNull();
  });

  it('returns null for an empty scene', () => {
    expect(hitTest(sceneWith([]), 0, 0)).toBeNull();
  });

  it('honors the 44px minimum hit area even for a smaller visual size', () => {
    const scene = sceneWith([scenePlanet('small', 0, 0, 30)]);
    expect(hitTest(scene, 21, 0)).toBe('small');
    expect(hitTest(scene, 23, 0)).toBeNull();
  });

  it('prefers the topmost planet by size when circles overlap', () => {
    const scene = sceneWith([scenePlanet('small', 0, 0, 44), scenePlanet('large', 10, 0, 64)]);
    expect(hitTest(scene, 5, 0)).toBe('large');
  });

  it('breaks size ties by the smaller id', () => {
    const scene = sceneWith([scenePlanet('zeta', 0, 0, 44), scenePlanet('alpha', 5, 0, 44)]);
    expect(hitTest(scene, 2, 0)).toBe('alpha');
  });
});

describe('hitTestClockArc', () => {
  const arc: SceneClockArc = {
    planetId: 'cal:standup',
    orbitId: 'day',
    radius: 200,
    startAngle: 0,
    endAngle: Math.PI / 2,
    presence: 1,
  };

  it('hits a point along the arc within radial tolerance and angle span', () => {
    const scene: Scene = { ...sceneWith([]), clockArcs: [arc] };
    // Hub is at (400, 300); angle PI/4 at radius 200 is (400 + 141.4, 300 + 141.4).
    const hit = hitTestClockArc(scene, 400 + 200 * Math.cos(Math.PI / 4), 300 + 200 * Math.sin(Math.PI / 4));
    expect(hit?.planetId).toBe('cal:standup');
  });

  it('returns null outside angle span or radial tolerance', () => {
    const scene: Scene = { ...sceneWith([]), clockArcs: [arc] };
    // Wrong angle (PI)
    expect(hitTestClockArc(scene, 200, 300)).toBeNull();
    // Right angle, wrong radius (150 vs 200)
    expect(hitTestClockArc(scene, 400 + 150 * Math.cos(Math.PI / 4), 300 + 150 * Math.sin(Math.PI / 4))).toBeNull();
  });
});
