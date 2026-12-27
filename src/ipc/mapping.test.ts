import { describe, expect, it } from 'vitest';
import fixture from '../../tests/fixtures/ipc/planets-snapshot.json';
import { createEngineState, SLOT_COUNT } from '../engine';
import { decodePlanetsSnapshot } from './decode';
import { PIN_SLOT_COUNT } from './generated';
import type { PlanetSpec_Serialize as PlanetSpec } from './generated';
import {
  mapPlanetsSnapshot,
  PLANET_FIELD_TARGETS,
  toEnginePlanet,
  toPlanetDisplay,
  toPlanetPin,
  toPlanetSpec,
} from './mapping';

// The fixture is written by Rust (`pnpm generate:ipc`), so these tests run on real wire data.
const snapshot = decodePlanetsSnapshot(fixture);

function specOf(id: string): PlanetSpec {
  const spec = snapshot.planets.find((planet) => planet.id === id);
  if (spec === undefined) throw new Error(`Missing fixture planet ${id}`);
  return spec;
}

describe('wire contract', () => {
  it('has a target for exactly the fields that Rust sends', () => {
    for (const planet of fixture.planets) {
      expect(Object.keys(planet).sort()).toEqual(Object.keys(PLANET_FIELD_TARGETS).sort());
    }
  });

  it('sends only the id to both sides', () => {
    // The type check cannot see a wrong `both`, so a new field must not get that label by accident.
    const both = Object.entries(PLANET_FIELD_TARGETS).filter(([, target]) => target === 'both');
    expect(both).toEqual([['id', 'both']]);
  });

  it('uses the same slot count in Rust and in the engine', () => {
    expect(PIN_SLOT_COUNT).toBe(SLOT_COUNT);
  });
});

describe('mapPlanetsSnapshot', () => {
  it('maps the recorded Rust data to engine planets', () => {
    const base = { orbitId: 'tools', weight: 0, urgency: 'none', pinnedSlot: null, hidden: false, startsAt: null, endsAt: null };
    expect(mapPlanetsSnapshot(fixture).planets).toEqual([
      { ...base, id: 'apps:plain' },
      { ...base, id: 'apps:pinned', weight: 0.75, urgency: 'soon', pinnedSlot: 10, startsAt: 1_700_000_000_000, endsAt: 1_700_003_600_000 },
      { ...base, id: 'apps:hidden', weight: 1, urgency: 'now', hidden: true },
      { ...base, id: 'apps:moved' },
    ]);
  });

  it('keeps display data by planet id', () => {
    const { display } = mapPlanetsSnapshot(fixture);
    expect(display.get('apps:pinned')).toEqual({
      id: 'apps:pinned',
      providerId: 'apps',
      title: 'pinned',
      subtitle: 'Editor',
      icon: { kind: 'app', id: 'code' },
      badge: 3,
      primaryAction: 'open',
    });
  });

  it('produces planets that the engine places on their pin', () => {
    const state = createEngineState({
      orbits: [{ id: 'tools', ringIndex: 0, secondsPerRevolution: 60, direction: 1 }],
      planets: mapPlanetsSnapshot(fixture).planets,
      viewport: { width: 1280, height: 800, devicePixelRatio: 1, monitorId: 'primary' },
    });
    expect(state.assignment.slots['apps:pinned']?.slot).toBe(10);
    expect(state.assignment.slots['apps:hidden']).toBeUndefined();
  });

  it.each([
    ['a missing field', { title: undefined }],
    ['an unknown field', { color: 'red' }],
    ['an unknown enum value', { urgency: 'later' }],
    ['a weight above 1', { weight: 1.5 }],
    ['a weight that is not a number', { weight: Number.NaN }],
    ['an unknown icon kind', { icon: { kind: 'url', id: 'x' } }],
  ])('rejects %s and names the path', (_name, change) => {
    const broken = { ...fixture, planets: [{ ...fixture.planets[0], ...change }] };
    expect(() => mapPlanetsSnapshot(broken)).toThrow(/^Invalid IPC data at \$\.planets\[0\]\./);
  });

  it.each([PIN_SLOT_COUNT, -1, 1.5, '3'])('rejects the pin slot %s', (slot) => {
    const broken = { ...fixture, pins: [{ ...fixture.pins[0], slot }] };
    expect(() => mapPlanetsSnapshot(broken)).toThrow('$.pins[0].slot');
  });

  it('rejects a response that is not an object', () => {
    expect(() => mapPlanetsSnapshot(null)).toThrow('expected an object');
  });
});

describe('round trip', () => {
  it('rebuilds every wire planet from its two halves', () => {
    for (const spec of snapshot.planets) {
      expect(toPlanetSpec(toEnginePlanet(spec, null), toPlanetDisplay(spec))).toEqual(spec);
    }
  });

  it('rebuilds the pins that still apply to their orbit', () => {
    const pins = mapPlanetsSnapshot(fixture).planets.map(toPlanetPin).filter((pin) => pin !== null);
    const applicable = snapshot.pins.filter((pin) => pin.orbit === specOf(pin.planetId).orbit);
    expect(pins).toEqual(expect.arrayContaining(applicable));
    expect(pins).toHaveLength(applicable.length);
  });

  it('refuses to combine two different planets', () => {
    const planet = toEnginePlanet(specOf('apps:plain'), null);
    expect(() => toPlanetSpec(planet, toPlanetDisplay(specOf('apps:pinned')))).toThrow('different ids');
  });
});
