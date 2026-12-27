import { describe, expect, it } from 'vitest';
import {
  TAU,
  buildScene,
  createEngineState,
  moveFocus,
  step,
} from './index';
import type { EnginePlanet, OrbitConfig, Viewport } from './index';
import { clockAngleForMs, quantizeClockMs } from './clock';

const VIEWPORT: Viewport = { width: 1200, height: 900, devicePixelRatio: 1, monitorId: 'primary' };

function utcMs(hour: number, minute = 0, second = 0): number {
  return Date.UTC(2026, 5, 15, hour, minute, second, 0);
}

const DAY_ORBIT: OrbitConfig = {
  id: 'day',
  ringIndex: 0,
  secondsPerRevolution: 86_400,
  direction: 1,
  positioning: 'clock',
  windowStartHour: 6,
  windowEndHour: 24,
};

function timedPlanet(
  id: string,
  startHour: number,
  endHour?: number,
  weight = 0.5,
): EnginePlanet {
  return {
    id,
    orbitId: 'day',
    weight,
    urgency: 'none',
    pinnedSlot: null,
    hidden: false,
    startsAt: utcMs(startHour),
    endsAt: endHour !== undefined ? utcMs(endHour) : null,
  };
}

describe('clock-positioned orbits', () => {
  it('maps 24h time of day to 360 degrees with 00:00 at the top', () => {
    expect(clockAngleForMs(utcMs(0, 0), 0, 0, 24)).toBeCloseTo((3 * Math.PI) / 2, 6);
    expect(clockAngleForMs(utcMs(6, 0), 0, 0, 24)).toBeCloseTo(0, 6);
    expect(clockAngleForMs(utcMs(12, 0), 0, 0, 24)).toBeCloseTo(Math.PI / 2, 6);
    expect(clockAngleForMs(utcMs(18, 0), 0, 0, 24)).toBeCloseTo(Math.PI, 6);
  });

  it('clamps times outside the configured visible window', () => {
    const atWindowStart = clockAngleForMs(utcMs(6, 0), 0, 6, 24);
    const earlyMorning = clockAngleForMs(utcMs(3, 0), 0, 6, 24);
    expect(earlyMorning).toBeCloseTo(atWindowStart, 6);
  });

  it('quantizes the now marker by the minute under reduced motion', () => {
    const t1 = utcMs(10, 15, 5);
    const t2 = utcMs(10, 15, 55);
    const t3 = utcMs(10, 16, 0);
    expect(quantizeClockMs(t1, true)).toBe(quantizeClockMs(t2, true));
    expect(quantizeClockMs(t3, true)).toBeGreaterThan(quantizeClockMs(t2, true));
    expect(quantizeClockMs(t1, false)).toBe(t1);
  });

  it('offsets overlapping timed events radially in lanes without overlap', () => {
    const planets = [
      timedPlanet('cal:a', 10, 11, 0.6),
      timedPlanet('cal:b', 10, 11, 0.6),
      timedPlanet('cal:c', 10, 11, 0.6),
    ];
    const state = createEngineState({
      orbits: [DAY_ORBIT],
      planets,
      viewport: VIEWPORT,
      clockMs: utcMs(9, 30),
    });
    const scene = buildScene(state, VIEWPORT, { focusedId: null });
    expect(scene.planets).toHaveLength(3);

    for (let i = 0; i < scene.planets.length; i += 1) {
      for (let j = i + 1; j < scene.planets.length; j += 1) {
        const a = scene.planets[i]!;
        const b = scene.planets[j]!;
        const dist = Math.hypot(a.x - b.x, a.y - b.y);
        expect(dist).toBeGreaterThanOrEqual((a.size + b.size) / 2);
      }
    }
  });

  it('falls back to slot positioning for untimed planets on a clock orbit', () => {
    const untimed: EnginePlanet = {
      id: 'tasks:1',
      orbitId: 'day',
      weight: 0.4,
      urgency: 'none',
      pinnedSlot: null,
      hidden: false,
      startsAt: null,
      endsAt: null,
    };
    const state = createEngineState({
      orbits: [DAY_ORBIT],
      planets: [timedPlanet('cal:standup', 9, 10), untimed],
      viewport: VIEWPORT,
      clockMs: utcMs(9, 15),
    });
    const scene = buildScene(state, VIEWPORT, { focusedId: null });
    expect(scene.planets.map((p) => p.id).sort()).toEqual(['cal:standup', 'tasks:1']);
  });

  it('emits a now marker and duration arcs from injected clockMs without drifting', () => {
    const planets = [
      timedPlanet('cal:meeting', 10, 11),
      timedPlanet('cal:point', 14),
    ];
    const state = createEngineState({
      orbits: [DAY_ORBIT],
      planets,
      viewport: VIEWPORT,
      clockMs: utcMs(12, 0),
    });
    const stepped = step(state, 5);
    const sceneA = buildScene(state, VIEWPORT, { focusedId: null });
    const sceneB = buildScene(stepped, VIEWPORT, { focusedId: null });

    expect(sceneA.clockMarkers).toHaveLength(1);
    expect(sceneA.clockMarkers[0]!.orbitId).toBe('day');
    expect(sceneA.clockMarkers[0]!.angle).toBeCloseTo(Math.PI / 2, 6);
    expect(sceneA.clockArcs).toHaveLength(1);
    expect(sceneA.clockArcs[0]!.planetId).toBe('cal:meeting');
    expect(sceneA.clockArcs[0]!.endAngle).not.toBeCloseTo(sceneA.clockArcs[0]!.startAngle, 3);

    // Clock orbit planets stay anchored to their time of day (no rotational drift).
    const meetingA = sceneA.planets.find((p) => p.id === 'cal:meeting')!;
    const meetingB = sceneB.planets.find((p) => p.id === 'cal:meeting')!;
    expect(meetingB.angle).toBeCloseTo(meetingA.angle, 6);
    expect(meetingA.angle).toBeGreaterThanOrEqual(0);
    expect(meetingA.angle).toBeLessThan(TAU);
  });

  it('preserves deterministic focus traversal across clock-positioned planets', () => {
    const planets = [
      timedPlanet('cal:late', 16, 17),
      timedPlanet('cal:early', 9, 10),
      timedPlanet('cal:noon', 12, 13),
    ];
    const state = createEngineState({
      orbits: [DAY_ORBIT],
      planets,
      viewport: VIEWPORT,
      clockMs: utcMs(10, 0),
    });
    const scene = buildScene(state, VIEWPORT, { focusedId: null });
    const first = moveFocus(scene, null, 'ArrowRight');
    const second = moveFocus(scene, first, 'ArrowRight');
    const third = moveFocus(scene, second, 'ArrowRight');
    expect([first, second, third]).toEqual(['cal:early', 'cal:noon', 'cal:late']);
  });

  it('emits only arcs and now marker (zero planets) when arcsOnly is true', () => {
    const arcsOnlyDay: OrbitConfig = { ...DAY_ORBIT, arcsOnly: true };
    const untimedTask: EnginePlanet = {
      id: 'tasks:1',
      orbitId: 'day',
      weight: 0.4,
      urgency: 'none',
      pinnedSlot: null,
      hidden: false,
      startsAt: null,
      endsAt: null,
    };
    const state = createEngineState({
      orbits: [arcsOnlyDay],
      planets: [timedPlanet('cal:a', 10, 11), timedPlanet('cal:b', 10, 12), untimedTask],
      viewport: VIEWPORT,
      clockMs: utcMs(9, 30),
    });
    const scene = buildScene(state, VIEWPORT, { focusedId: null });
    expect(scene.planets).toHaveLength(0);
    expect(scene.clockMarkers).toHaveLength(1);
    expect(scene.clockArcs).toHaveLength(2);
    // Overlapping arcs are placed on distinct radial lanes.
    expect(scene.clockArcs[0]!.radius).not.toBe(scene.clockArcs[1]!.radius);
  });
});
