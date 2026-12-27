// @vitest-environment jsdom
// Behaviour under test: positionFavoriteLabels in favoriteLabelFrame.ts. A Favorites label that has no free
// side stays hidden, except while its planet has keyboard focus; hover leaves it to the tooltip.
// No other test covers this module (FavoriteLabels.test.tsx covers the component that renders the spans).
import { describe, expect, it } from 'vitest';
import type { RefObject } from 'react';
import type { Scene, ScenePlanet } from '../../engine';
import { createLabelFrameState, positionFavoriteLabels } from './favoriteLabelFrame';

function planet(state: ScenePlanet['state']): ScenePlanet {
  return { id: 'apps:a', orbitId: 'favorites', slot: 0, x: 300, y: 200, size: 48, angle: 0, state, presence: 1 };
}

function sceneWith(state: ScenePlanet['state']): Scene {
  return {
    monitorId: 'primary',
    width: 800,
    height: 600,
    hub: { x: 400, y: 300, radius: 72 },
    orbits: [],
    planets: [planet(state)],
    overflowIds: [],
    clockMarkers: [],
    clockArcs: [],
  };
}

function setup(): { label: HTMLSpanElement; run: (state: ScenePlanet['state'], hoverId: string | null) => void } {
  const label = document.createElement('span');
  label.dataset['label'] = 'Code Editor';
  const stateRef: RefObject<ReturnType<typeof createLabelFrameState>> = { current: createLabelFrameState() };
  const labelsRef: RefObject<Map<string, HTMLSpanElement>> = { current: new Map([['apps:a', label]]) };
  // Frame 0 means the next call does not re-solve, so the "no free side" answer below stays in force.
  stateRef.current.frame = 0;
  stateRef.current.sides.set('apps:a', null);
  return {
    label,
    run: (state, hoverId) => positionFavoriteLabels(stateRef, labelsRef, sceneWith(state), hoverId),
  };
}

describe('Favorites label with no free side', () => {
  it('stays hidden while idle', () => {
    const { label, run } = setup();
    run('idle', null);
    expect(label.style.opacity).toBe('0');
    expect(label.dataset['revealed']).toBe('false');
  });

  it('shows, marked as revealed, while its planet has keyboard focus', () => {
    const { label, run } = setup();
    run('focus', null);
    expect(label.style.opacity).toBe('1');
    expect(label.dataset['revealed']).toBe('true');
  });

  it('leaves hover to the tooltip and hides again once focus moves away', () => {
    const { label, run } = setup();
    run('focus', null);
    run('hover', 'apps:a');
    expect(label.style.opacity).toBe('0');
    expect(label.dataset['revealed']).toBe('false');
    run('idle', null);
    expect(label.style.opacity).toBe('0');
  });
});
