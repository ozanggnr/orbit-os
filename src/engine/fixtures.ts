// Test fixtures for engine unit and property tests. Not used by production code.
import type { EnginePlanet, OrbitConfig, Viewport } from './types';

export function makeViewport(overrides: Partial<Viewport> = {}): Viewport {
  return {
    width: 1280,
    height: 800,
    devicePixelRatio: 1,
    monitorId: 'primary',
    ...overrides,
  };
}

export function makeOrbits(): OrbitConfig[] {
  return [
    { id: 'now', ringIndex: 0, secondsPerRevolution: 60, direction: 1 },
    { id: 'projects', ringIndex: 1, secondsPerRevolution: 90, direction: -1 },
    { id: 'tools', ringIndex: 2, secondsPerRevolution: 120, direction: 1 },
  ];
}

export function makePlanet(
  id: string,
  orbitId = 'projects',
  overrides: Partial<EnginePlanet> = {},
): EnginePlanet {
  return {
    id,
    orbitId,
    weight: 0.5,
    urgency: 'none',
    pinnedSlot: null,
    hidden: false,
    ...overrides,
  };
}

/** Builds `count` planets spread round-robin over the given orbit ids. */
export function makePlanets(count: number, orbitIds: readonly string[] = ['now', 'projects', 'tools']): EnginePlanet[] {
  return Array.from({ length: count }, (_, index) =>
    makePlanet(`p${index}`, orbitIds[index % orbitIds.length] ?? 'projects', {
      weight: (index % 10) / 10,
    }),
  );
}
