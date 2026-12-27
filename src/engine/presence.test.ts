import { describe, expect, it } from 'vitest';
import {
  PRESENCE_DURATION_SECONDS,
  buildScene,
  createEngineState,
  hasActiveTransitions,
  hitTest,
  moveFocus,
  step,
  updateLayout,
} from './index';
import type { EnginePlanet, OrbitConfig, Viewport } from './types';

const VIEWPORT: Viewport = { width: 1200, height: 800, devicePixelRatio: 1, monitorId: 'primary' };
const ORBITS: readonly OrbitConfig[] = [
  { id: 'now', ringIndex: 0, secondsPerRevolution: 60, direction: 1 },
  { id: 'projects', ringIndex: 1, secondsPerRevolution: 90, direction: -1 },
];

function planet(id: string, orbitId = 'now'): EnginePlanet {
  return { id, orbitId, weight: 0.5, urgency: 'none', pinnedSlot: null, hidden: false };
}

describe('planet presence (enter and exit transitions)', () => {
  it('starts initial planets at full presence with no active transitions', () => {
    const state = createEngineState({ orbits: ORBITS, planets: [planet('apps:a')], viewport: VIEWPORT });
    expect(hasActiveTransitions(state)).toBe(false);
    const scene = buildScene(state, VIEWPORT, { focusedId: null });
    expect(scene.planets[0]?.presence).toBe(1);
  });

  it('animates newly added planets in from 0 to 1 and removed planets out from 1 to 0', () => {
    const initial = createEngineState({ orbits: ORBITS, planets: [planet('apps:a')], viewport: VIEWPORT });
    const switched = updateLayout(initial, VIEWPORT, [planet('apps:b')]);

    expect(hasActiveTransitions(switched)).toBe(true);
    const mid = step(switched, PRESENCE_DURATION_SECONDS / 2);
    const midScene = buildScene(mid, VIEWPORT, { focusedId: null });
    const entering = midScene.planets.find((p) => p.id === 'apps:b');
    const exiting = midScene.planets.find((p) => p.id === 'apps:a');
    expect(entering?.presence).toBeGreaterThan(0);
    expect(entering?.presence).toBeLessThan(1);
    expect(exiting?.presence).toBeGreaterThan(0);
    expect(exiting?.presence).toBeLessThan(1);
    expect(exiting?.exiting).toBe(true);

    // Exiting planets are ignored by hit-test and keyboard focus.
    expect(hitTest(midScene, exiting!.x, exiting!.y)).not.toBe('apps:a');
    expect(moveFocus(midScene, null, 'ArrowRight')).toBe('apps:b');

    // After full duration, entering settles at 1 and exiting is removed.
    let settled = mid;
    for (let i = 0; i < 10; i += 1) settled = step(settled, 0.05);
    expect(hasActiveTransitions(settled)).toBe(false);
    const finalScene = buildScene(settled, VIEWPORT, { focusedId: null });
    expect(finalScene.planets.map((p) => p.id)).toEqual(['apps:b']);
    expect(finalScene.planets[0]?.presence).toBe(1);
  });

  it('switches planets instantly under reduced motion', () => {
    const initial = createEngineState({
      orbits: ORBITS,
      planets: [planet('apps:a')],
      viewport: VIEWPORT,
      reducedMotion: true,
    });
    const switched = updateLayout(initial, VIEWPORT, [planet('apps:b')]);
    expect(hasActiveTransitions(switched)).toBe(false);
    const scene = buildScene(switched, VIEWPORT, { focusedId: null });
    expect(scene.planets.map((p) => p.id)).toEqual(['apps:b']);
    expect(scene.planets[0]?.presence).toBe(1);
  });
});
