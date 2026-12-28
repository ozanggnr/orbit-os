import { describe, expect, it, vi } from 'vitest';
import { makePlanet, makePlanets, makeViewport } from '../../engine/fixtures';
import type { Scene } from '../../engine';
import { INTERACTION_DECAY_MS, OrbitController, RESTING_FREEZE_MS } from './OrbitController';
import type { OrbitIntent } from './OrbitController';

interface Harness {
  readonly controller: OrbitController;
  readonly intents: OrbitIntent[];
  readonly wakes: { count: number };
  readonly focusChanges: Array<string | null>;
  readonly clock: { now: number };
}

function setup(options: { planets?: ReturnType<typeof makePlanets>; reducedMotion?: boolean } = {}): Harness {
  const intents: OrbitIntent[] = [];
  const focusChanges: Array<string | null> = [];
  const wakes = { count: 0 };
  const clock = { now: 1000 };
  const controller = new OrbitController({
    planets: options.planets ?? makePlanets(9),
    viewport: makeViewport(),
    reducedMotion: options.reducedMotion ?? false,
    now: () => clock.now,
    onIntent: (intent) => intents.push(intent),
    onFocusChange: (id) => focusChanges.push(id),
    onWake: () => {
      wakes.count += 1;
    },
  });
  return { controller, intents, wakes, focusChanges, clock };
}

function sceneOf(controller: OrbitController): Scene {
  return controller.getScene();
}

function pointOf(scene: Scene, id: string): { x: number; y: number } {
  const planet = scene.planets.find((candidate) => candidate.id === id);
  if (planet === undefined) throw new Error(`no planet ${id}`);
  return { x: planet.x, y: planet.y };
}

describe('visibility', () => {
  it('wakes the ticker after a covered window is visible again, also without a tick in between', () => {
    const { controller, wakes } = setup();
    controller.requestRedraw();
    controller.tick(); // the loop runs in the resting tier
    const before = wakes.count;
    controller.setVisible(false); // the pending frame sees that nothing is needed and ends the loop
    controller.setVisible(true);
    expect(wakes.count).toBe(before + 1);
  });
});

describe('tiers', () => {
  it('rests at 20fps when visible, motion is on and nothing is happening', () => {
    const { controller } = setup();
    expect(controller.tier()).toBe('resting');
    expect(controller.frameIntervalMs()).toBeCloseTo(50);
  });

  it('is interacting at 60fps while the pointer is over the orbit, and rests after it leaves and the decay passes', () => {
    const { controller, clock } = setup();
    controller.pointerMove(5, 5);
    expect(controller.tier()).toBe('interacting');
    expect(controller.frameIntervalMs()).toBeCloseTo(1000 / 60);
    controller.pointerLeave();
    expect(controller.tier()).toBe('interacting');
    clock.now += INTERACTION_DECAY_MS - 1;
    expect(controller.tier()).toBe('interacting');
    clock.now += 2;
    expect(controller.tier()).toBe('resting');
  });

  it('is interacting for the decay window after a key press', () => {
    const { controller, clock } = setup();
    controller.handleKey({ key: 'ArrowRight' });
    expect(controller.tier()).toBe('interacting');
    clock.now += INTERACTION_DECAY_MS + 1;
    expect(controller.tier()).toBe('resting');
  });

  it('is interacting while the overlay is open', () => {
    const { controller, clock } = setup();
    controller.setOverlay(true);
    clock.now += 60_000;
    expect(controller.tier()).toBe('interacting');
    controller.setOverlay(false);
    expect(controller.tier()).toBe('resting');
  });

  it('stops when hidden and when reduced motion is on, and reduced motion wins', () => {
    const { controller } = setup();
    controller.setVisible(false);
    expect(controller.tier()).toBe('hidden');
    expect(controller.frameIntervalMs()).toBe(Infinity);
    controller.setReducedMotion(true);
    expect(controller.tier()).toBe('static');
    expect(controller.frameIntervalMs()).toBe(Infinity);
  });

  it('drops pointer interaction when the window loses focus', () => {
    const { controller } = setup();
    controller.pointerMove(5, 5);
    controller.setWindowFocused(false);
    expect(controller.tier()).toBe('resting');
  });
});

describe('wake and sleep', () => {
  it('needs frames while resting or interacting, and none while hidden', () => {
    const { controller } = setup();
    expect(controller.needsFrame()).toBe(true);
    controller.setVisible(false);
    expect(controller.needsFrame()).toBe(false);
    expect(controller.tick()).toBeNull();
  });

  it('draws once in the static tier and then sleeps until something changes', () => {
    const { controller, wakes } = setup({ reducedMotion: true });
    expect(controller.needsFrame()).toBe(true);
    expect(controller.tick()).not.toBeNull();
    expect(controller.needsFrame()).toBe(false);
    expect(controller.tick()).toBeNull();

    const before = wakes.count;
    controller.handleKey({ key: 'ArrowRight' });
    expect(wakes.count).toBe(before + 1);
    expect(controller.needsFrame()).toBe(true);
    expect(controller.tick()).not.toBeNull();
    expect(controller.needsFrame()).toBe(false);
  });

  it('wakes on resize, planet list change, visibility change and reduced-motion change', () => {
    const { controller, wakes } = setup({ reducedMotion: true });
    for (const act of [
      () => controller.setViewport(makeViewport({ width: 1000 })),
      () => controller.setPlanets(makePlanets(4)),
      () => {
        controller.setVisible(false);
        controller.setVisible(true);
      },
      () => controller.setReducedMotion(false),
    ]) {
      controller.setReducedMotion(true);
      controller.tick();
      const before = wakes.count;
      act();
      expect(wakes.count).toBeGreaterThan(before);
      expect(controller.needsFrame()).toBe(true);
    }
  });

  it('keeps a pending redraw while hidden and draws it when visible again', () => {
    const { controller } = setup({ reducedMotion: true });
    controller.tick();
    controller.setVisible(false);
    controller.setPlanets(makePlanets(3));
    expect(controller.tick()).toBeNull();
    controller.setVisible(true);
    expect(controller.tick()).not.toBeNull();
  });

  it('wakes a sleeping ticker when the tier rises from resting to interacting', () => {
    const { controller, wakes } = setup();
    controller.tick();
    const before = wakes.count;
    controller.pointerMove(1, 1);
    expect(wakes.count).toBe(before + 1);
    controller.pointerMove(2, 2);
    expect(wakes.count).toBe(before + 1);
  });

  it('does not move planets under reduced motion, and moves them otherwise', () => {
    const moving = setup();
    const first = moving.controller.tick();
    moving.clock.now += 50;
    const second = moving.controller.tick();
    expect(second?.planets[0]?.x).not.toBe(first?.planets[0]?.x);

    const still = setup({ reducedMotion: true });
    const a = still.controller.tick();
    still.controller.handleKey({ key: 'ArrowRight' });
    still.clock.now += 5000;
    const b = still.controller.tick();
    expect(b?.planets[0]?.x).toBe(a?.planets[0]?.x);
    expect(b?.planets[0]?.y).toBe(a?.planets[0]?.y);
  });

  it('does not jump after a long sleep: the first frame back has dt 0', () => {
    const { controller, clock } = setup({ reducedMotion: true });
    const asleep = controller.tick();
    controller.setReducedMotion(false);
    clock.now += 600_000;
    const woken = controller.tick();
    expect(woken?.planets[0]?.x).toBe(asleep?.planets[0]?.x);
    expect(woken?.planets[0]?.y).toBe(asleep?.planets[0]?.y);
  });
});

describe('pointer', () => {
  it('hovers the planet under the pointer, pauses its orbit and clears hover on leave', () => {
    const { controller, clock } = setup();
    controller.tick();
    const target = sceneOf(controller).planets[0];
    if (target === undefined) throw new Error('no planet');
    controller.pointerMove(target.x, target.y);
    expect(controller.getHoverId()).toBe(target.id);
    controller.tick();
    clock.now += 1000;
    const paused = controller.tick();
    expect(paused?.planets.find((planet) => planet.id === target.id)?.angle).toBeCloseTo(target.angle, 9);
    controller.pointerLeave();
    expect(controller.getHoverId()).toBeNull();
  });

  it('activates the clicked planet and opens the overlay on empty space', () => {
    const { controller, intents } = setup();
    controller.tick();
    const first = sceneOf(controller).planets[0];
    if (first === undefined) throw new Error('no planet');
    controller.click(first.x, first.y);
    controller.click(-50, -50);
    expect(intents).toEqual([{ type: 'activate', planetId: first.id }, { type: 'openOverlay' }]);
  });

  it('routes a right-click to the menu of the planet under it, or to the menu of empty space, and never activates', () => {
    const { controller, intents } = setup();
    controller.tick();
    const first = sceneOf(controller).planets[0];
    if (first === undefined) throw new Error('no planet');
    controller.contextMenu(first.x, first.y);
    controller.contextMenu(-50, -40);
    expect(intents).toEqual([
      { type: 'openActionMenu', planetId: first.id },
      { type: 'openEmptyMenu', x: -50, y: -40 },
    ]);
  });
});

describe('keyboard (PLAN §1.6)', () => {
  it('starts on the first planet and moves along the orbit with Right and Left, wrapping', () => {
    const { controller, focusChanges } = setup({ planets: makePlanets(9) });
    controller.handleKey({ key: 'ArrowRight' });
    const first = controller.getFocusedId();
    expect(first).not.toBeNull();
    controller.handleKey({ key: 'ArrowRight' });
    const second = controller.getFocusedId();
    expect(second).not.toBe(first);
    controller.handleKey({ key: 'ArrowLeft' });
    expect(controller.getFocusedId()).toBe(first);
    controller.handleKey({ key: 'ArrowLeft' });
    expect(controller.getFocusedId()).not.toBe(first);
    expect(focusChanges.length).toBeGreaterThanOrEqual(4);
  });

  it('Up moves to the inner ring and Down to the outer ring', () => {
    const planets = [makePlanet('a', 'now'), makePlanet('b', 'projects'), makePlanet('c', 'tools')];
    const { controller } = setup({ planets });
    controller.focusPlanet('b');
    controller.handleKey({ key: 'ArrowUp' });
    expect(controller.getFocusedId()).toBe('a');
    controller.handleKey({ key: 'ArrowDown' });
    expect(controller.getFocusedId()).toBe('b');
    controller.handleKey({ key: 'ArrowDown' });
    expect(controller.getFocusedId()).toBe('c');
    controller.handleKey({ key: 'ArrowDown' });
    expect(controller.getFocusedId()).toBe('c');
  });

  it('Enter activates the focused planet, Shift+Enter opens its action menu', () => {
    const { controller, intents } = setup();
    controller.handleKey({ key: 'ArrowRight' });
    const id = controller.getFocusedId();
    expect(controller.handleKey({ key: 'Enter' })).toBe(true);
    expect(controller.handleKey({ key: 'Enter', shiftKey: true })).toBe(true);
    expect(intents).toEqual([
      { type: 'activate', planetId: id },
      { type: 'openActionMenu', planetId: id },
    ]);
  });

  it('Enter with nothing focused does nothing and is not handled', () => {
    const { controller, intents } = setup();
    expect(controller.handleKey({ key: 'Enter' })).toBe(false);
    expect(intents).toEqual([]);
  });

  it('/ opens the palette and Esc backs out and clears focus', () => {
    const { controller, intents } = setup();
    controller.handleKey({ key: 'ArrowRight' });
    expect(controller.handleKey({ key: '/' })).toBe(true);
    expect(controller.handleKey({ key: 'Escape' })).toBe(true);
    expect(intents).toEqual([{ type: 'openPalette' }, { type: 'back' }]);
    expect(controller.getFocusedId()).toBeNull();
  });

  it('Tab is not handled, so the browser moves focus out of the orbit', () => {
    const { controller, intents } = setup();
    controller.handleKey({ key: 'ArrowRight' });
    expect(controller.handleKey({ key: 'Tab' })).toBe(false);
    expect(controller.handleKey({ key: 'Tab', shiftKey: true })).toBe(false);
    expect(intents).toEqual([]);
  });

  it('ignores keys with ctrl, alt or meta, and unrelated keys', () => {
    const { controller, intents } = setup();
    expect(controller.handleKey({ key: '/', ctrlKey: true })).toBe(false);
    expect(controller.handleKey({ key: 'ArrowRight', altKey: true })).toBe(false);
    expect(controller.handleKey({ key: 'a' })).toBe(false);
    expect(intents).toEqual([]);
  });

  it('handles arrows without planets and keeps focus empty', () => {
    const { controller } = setup({ planets: [] });
    expect(controller.handleKey({ key: 'ArrowRight' })).toBe(true);
    expect(controller.getFocusedId()).toBeNull();
  });

  it('shows the focused planet in the scene state', () => {
    const { controller } = setup();
    controller.handleKey({ key: 'ArrowRight' });
    const id = controller.getFocusedId();
    const scene = controller.tick();
    expect(scene?.planets.find((planet) => planet.id === id)?.state).toBe('focus');
  });

  it('enterFocus restores the last focused planet and leaveFocus clears the focus ring', () => {
    const { controller } = setup();
    controller.handleKey({ key: 'ArrowRight' });
    controller.handleKey({ key: 'ArrowRight' });
    const id = controller.getFocusedId();
    controller.leaveFocus();
    expect(controller.getFocusedId()).toBeNull();
    controller.enterFocus();
    expect(controller.getFocusedId()).toBe(id);
  });
});

describe('planet list changes', () => {
  it('keeps focus on a planet that is still there and moves it to a neighbour when it is gone', () => {
    const { controller } = setup({ planets: makePlanets(9) });
    controller.handleKey({ key: 'ArrowRight' });
    const id = controller.getFocusedId();
    controller.setPlanets(makePlanets(9));
    expect(controller.getFocusedId()).toBe(id);
    controller.setPlanets(makePlanets(9).filter((planet) => planet.id !== id));
    expect(controller.getFocusedId()).not.toBe(id);
    expect(controller.getFocusedId()).not.toBeNull();
  });

  it('clears focus when no planets remain', () => {
    const { controller } = setup();
    controller.handleKey({ key: 'ArrowRight' });
    controller.setPlanets([]);
    expect(controller.getFocusedId()).toBeNull();
  });

  it('keeps existing planets in their slots when one is added', () => {
    const { controller } = setup({ planets: makePlanets(6) });
    const before = sceneOf(controller).planets.map((planet) => [planet.id, planet.slot] as const);
    controller.setPlanets(makePlanets(7));
    const after = new Map(sceneOf(controller).planets.map((planet) => [planet.id, planet.slot] as const));
    for (const [id, slot] of before) expect(after.get(id)).toBe(slot);
  });

  it('recomputes the scene for a new viewport', () => {
    const { controller } = setup();
    const before = sceneOf(controller).width;
    controller.setViewport(makeViewport({ width: 900, height: 700 }));
    expect(sceneOf(controller).width).toBe(900);
    expect(before).toBe(1280);
  });

  it('does not wake for a viewport that did not change', () => {
    const { controller, wakes } = setup({ reducedMotion: true });
    controller.tick();
    const before = wakes.count;
    controller.setViewport(makeViewport());
    expect(wakes.count).toBe(before);
  });
});

describe('unified orbits', () => {
  it('collapses empty orbits, appends unknown orbit ids gracefully, and keeps existing slots', () => {
    const { controller } = setup({ planets: [makePlanet('a', 'favorites'), makePlanet('b', 'frequent')] });
    const before = new Map(sceneOf(controller).planets.map((planet) => [planet.id, planet.slot] as const));
    expect(sceneOf(controller).orbits.map((orbit) => orbit.id)).toEqual(['favorites', 'frequent', 'day']);
    controller.setPlanets([makePlanet('a', 'favorites'), makePlanet('b', 'frequent'), makePlanet('c', 'sandbox')]);
    expect(sceneOf(controller).orbits.map((orbit) => orbit.id)).toEqual([
      'favorites',
      'frequent',
      'day',
      'sandbox',
    ]);
    const after = new Map(sceneOf(controller).planets.map((planet) => [planet.id, planet.slot] as const));
    expect(after.get('a')).toBe(before.get('a'));
    expect(after.get('b')).toBe(before.get('b'));
  });

  it('collapses empty orbits when there are no planets', () => {
    const { controller } = setup({ planets: [] });
    expect(sceneOf(controller).orbits).toEqual([]);
    expect(sceneOf(controller).planets).toEqual([]);
  });

  it('requestRedraw wakes a sleeping controller', () => {
    const { controller, wakes } = setup({ reducedMotion: true });
    controller.tick();
    const before = wakes.count;
    controller.requestRedraw();
    expect(wakes.count).toBe(before + 1);
    expect(controller.tick()).not.toBeNull();
  });
});

describe('handlers and layout order', () => {
  it('reports the focus order when handlers are set, and again only when it changes', () => {
    const { controller } = setup({ planets: makePlanets(4) });
    const orders: Array<readonly string[]> = [];
    controller.setHandlers({ onLayoutChange: (ids) => orders.push(ids) });
    expect(orders).toHaveLength(1);
    expect(orders[0]).toHaveLength(4);
    controller.setViewport(makeViewport({ width: 1000 }));
    expect(orders).toHaveLength(1);
    controller.setPlanets(makePlanets(5));
    expect(orders).toHaveLength(2);
    expect(orders[1]).toHaveLength(5);
  });

  it('uses the replaced intent handler from then on', () => {
    const { controller, intents } = setup();
    const later: OrbitIntent[] = [];
    controller.setHandlers({ onIntent: (intent) => later.push(intent) });
    controller.handleKey({ key: '/' });
    expect(later).toEqual([{ type: 'openPalette' }]);
    expect(intents).toEqual([]);
  });

  it('works without any handler', () => {
    const controller = new OrbitController({ planets: makePlanets(2), viewport: makeViewport() });
    expect(() => {
      controller.handleKey({ key: 'ArrowRight' });
      controller.handleKey({ key: 'Enter' });
      controller.pointerMove(1, 1);
    }).not.toThrow();
  });
});

describe('listeners', () => {
  it('reports hover changes once per change', () => {
    const hover = vi.fn();
    const controller = new OrbitController({
        planets: makePlanets(3),
      viewport: makeViewport(),
      now: () => 0,
      onIntent: () => undefined,
      onHoverChange: hover,
    });
    const target = controller.getScene().planets[0];
    if (target === undefined) throw new Error('no planet');
    controller.pointerMove(target.x, target.y);
    controller.pointerMove(target.x, target.y);
    controller.pointerLeave();
    expect(hover.mock.calls).toEqual([[target.id], [null]]);
  });

  it('keeps hit testing in step with the scene after drift', () => {
    const { controller, clock } = setup({ planets: [makePlanet('x', 'projects')] });
    controller.tick();
    clock.now += 50;
    controller.tick();
    const point = pointOf(sceneOf(controller), 'x');
    controller.pointerMove(point.x, point.y);
    expect(controller.getHoverId()).toBe('x');
  });

  it('freezes resting drift after RESTING_FREEZE_MS and wakes on input or clock tick', () => {
    const { controller, clock, wakes } = setup({ planets: [makePlanet('x', 'favorites')] });
    expect(controller.needsFrame()).toBe(true);
    controller.tick();
    clock.now += RESTING_FREEZE_MS - 1;
    expect(controller.needsFrame()).toBe(true);
    controller.tick();
    clock.now += 1;
    expect(controller.needsFrame()).toBe(false);
    expect(controller.tick()).toBeNull();

    // Wall-clock tick draws one frame and returns to sleep without restarting continuous drift.
    controller.syncWallClock();
    expect(controller.needsFrame()).toBe(true);
    expect(controller.tick()).not.toBeNull();
    expect(controller.needsFrame()).toBe(false);

    // Pointer activity wakes continuous frames again.
    const wakesBefore = wakes.count;
    controller.pointerMove(10, 10);
    expect(wakes.count).toBeGreaterThan(wakesBefore);
    expect(controller.needsFrame()).toBe(true);
  });
});
