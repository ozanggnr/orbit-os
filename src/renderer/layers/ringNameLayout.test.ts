// Geometry test for the canvas ring names and Day hour labels. It builds the exact scene the demo data
// produces (engine + unified layout) at the supported viewports and checks, with its own intersection math,
// that no visible name or hour label touches a planet's reach, the hub, another label, the command bar
// or the window edge. The ring name "FREQUENT" once sat under a planet; see the staleness test below.
import { describe, expect, it } from 'vitest';
import { demoPlanets } from '../../dev/demoPlanets';
import { buildScene, createEngineState, step, updateLayout } from '../../engine';
import type { EngineState, Scene, Viewport } from '../../engine';
import { orbitsForUnified, selectOrbitPlanets } from '../../layout/unified';
import {
  RING_NAME_CHAR_WIDTH_PX,
  hourLabelRects,
  placeRingNames,
  placementSignature,
} from './ringNameLayout';
import type { Rect, RingNamePlacement } from './ringNameLayout';

const VIEWPORTS: ReadonlyArray<readonly [number, number]> = [
  [1024, 640],
  [1280, 720],
  [1366, 768],
  [1440, 900],
  [1536, 864],
  [1920, 1080],
  [2560, 1440],
];
const NOW_MS = Date.UTC(2026, 11, 22, 10, 0, 0);
const SAMPLE_SECONDS = 25;
const SAMPLES = 40;
const PLANET_REACH = 0.68;
const NAME_HEIGHT = 16;

function viewportOf(width: number, height: number): Viewport {
  return { width, height, devicePixelRatio: 1, monitorId: 'primary' };
}

function demoEngine(viewport: Viewport): EngineState {
  const demo = demoPlanets(24, NOW_MS);
  const planets = selectOrbitPlanets(demo.planets, demo.display, demo.orbitApps);
  return createEngineState({ orbits: orbitsForUnified(planets), planets, viewport, clockMs: NOW_MS });
}

/** Settled scenes sampled across about 1000 s of drift, so planets pass the top of every ring. */
function* scenesOver(viewport: Viewport): Generator<Scene> {
  let state = demoEngine(viewport);
  for (let second = 0; second < 3; second += 1) state = step(state, 1);
  for (let sample = 0; sample < SAMPLES; sample += 1) {
    for (let tick = 0; tick < SAMPLE_SECONDS; tick += 1) state = step(state, 1);
    yield buildScene(state, viewport, { focusedId: null });
  }
}

function overlaps(a: Rect, b: Rect): boolean {
  return a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;
}

function touchesCircle(rect: Rect, x: number, y: number, radius: number): boolean {
  const dx = x - Math.min(Math.max(x, rect.left), rect.right);
  const dy = y - Math.min(Math.max(y, rect.top), rect.bottom);
  return dx * dx + dy * dy < radius * radius;
}

function problemsOf(scene: Scene, label: string, rect: Rect, others: readonly Rect[]): string[] {
  const found: string[] = [];
  for (const planet of scene.planets) {
    if (planet.presence > 0 && touchesCircle(rect, planet.x, planet.y, planet.size * PLANET_REACH)) found.push(`${label} hits planet ${planet.id}`);
  }
  if (touchesCircle(rect, scene.hub.x, scene.hub.y, scene.hub.radius)) found.push(`${label} hits hub`);
  if (overlaps(rect, { left: 0, top: scene.height - 80, right: 368, bottom: scene.height })) found.push(`${label} hits command bar`);
  if (rect.left < 0 || rect.top < 0 || rect.right > scene.width || rect.bottom > scene.height) found.push(`${label} leaves the window`);
  others.forEach((other, index) => {
    if (overlaps(rect, other)) found.push(`${label} hits label ${index}`);
  });
  return found;
}

function placementsFor(scene: Scene, previous: Map<string, number>): RingNamePlacement[] {
  const placements = placeRingNames({ scene, widthOf: (id) => id.length * RING_NAME_CHAR_WIDTH_PX, previous });
  for (const placement of placements) previous.set(placement.id, placement.offsetDeg);
  return placements;
}

describe('ring names and hour labels', () => {
  for (const [width, height] of VIEWPORTS) {
    const viewport = viewportOf(width, height);

    it(`keep clear of planets, hub, each other and the command bar at ${width}x${height}`, () => {
      const previous = new Map<string, number>();
      const problems = new Set<string>();
      for (const scene of scenesOver(viewport)) {
        const placements = placementsFor(scene, previous);
        const shown = placements.filter((placement) => !placement.hidden);
        const hours = hourLabelRects(scene);
        for (const placement of shown) {
          const others = [...shown.filter((other) => other.id !== placement.id).map((other) => other.rect), ...hours];
          for (const problem of problemsOf(scene, `name ${placement.id}`, placement.rect, others)) problems.add(problem);
          expect(placement.rect.bottom - placement.rect.top).toBe(NAME_HEIGHT);
        }
        hours.forEach((rect, index) => {
          for (const problem of problemsOf(scene, `hour ${index}`, rect, shown.map((placement) => placement.rect))) problems.add(problem);
        });
      }
      expect([...problems]).toEqual([]);
    });

    it(`never hides a ring name at ${width}x${height}`, () => {
      if (width < 1280) return;
      const previous = new Map<string, number>();
      for (const scene of scenesOver(viewport)) {
        const hidden = placementsFor(scene, previous).filter((placement) => placement.hidden).map((placement) => placement.id);
        expect(hidden).toEqual([]);
      }
    });
  }

  it('changes signature when planets arrive after the first frame, so the names are placed again', () => {
    const viewport = viewportOf(1536, 864);
    const demo = demoPlanets(24, NOW_MS);
    const all = selectOrbitPlanets(demo.planets, demo.display, demo.orbitApps);
    const few = all.filter((planet) => planet.orbitId === 'favorites');
    let state = createEngineState({ orbits: orbitsForUnified(few), planets: few, viewport, clockMs: NOW_MS });
    state = updateLayout(state, viewport, all, orbitsForUnified(all));
    const arriving = buildScene(state, viewport, { focusedId: null });
    const arrived = buildScene(step(state, 0.1), viewport, { focusedId: null });
    expect(arriving.planets.some((planet) => planet.orbitId === 'frequent' && planet.presence > 0)).toBe(false);
    expect(arrived.planets.some((planet) => planet.orbitId === 'frequent' && planet.presence > 0)).toBe(true);
    expect(placementSignature(arriving)).not.toBe(placementSignature(arrived));
  });
});
