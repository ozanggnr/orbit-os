import { describe, expect, it } from 'vitest';
import fc from 'fast-check';
import { assignSlots, circularSlotDistance, pinsOf, SLOT_COUNT } from './slots';
import { fnv1a32 } from './math';
import { makePlanet } from './fixtures';
import type { EnginePlanet, SlotAssignment } from './types';

const GAP = 6;
const GAPS: Readonly<Record<string, number>> = { projects: GAP, tools: GAP };

/** Finds an id whose hashed preferred slot equals `target`. */
function idWithPreferredSlot(target: number, prefix: string): string {
  for (let n = 0; ; n += 1) {
    const id = `${prefix}-${n}`;
    if (fnv1a32(id) % SLOT_COUNT === target) return id;
  }
}

function slotOf(assignment: SlotAssignment, id: string): number | undefined {
  return assignment.slots[id]?.slot;
}

/** Asserts every pair of placed planets on one orbit keeps at least that orbit's gap. */
function assertNoOverlap(assignment: SlotAssignment, gaps: Readonly<Record<string, number>>): void {
  const entries = Object.entries(assignment.slots);
  for (const [idA, a] of entries) {
    for (const [idB, b] of entries) {
      if (idA >= idB || a.orbitId !== b.orbitId) continue;
      expect(circularSlotDistance(a.slot, b.slot)).toBeGreaterThanOrEqual(gaps[a.orbitId] ?? Number.POSITIVE_INFINITY);
    }
  }
}

describe('circularSlotDistance', () => {
  it('takes the short way around the 72-slot ring', () => {
    expect(circularSlotDistance(1, 71)).toBe(2);
    expect(circularSlotDistance(0, 36)).toBe(36);
  });

  it('is symmetric and zero for equal slots', () => {
    expect(circularSlotDistance(5, 20)).toBe(circularSlotDistance(20, 5));
    expect(circularSlotDistance(7, 7)).toBe(0);
  });
});

describe('pinsOf', () => {
  it('keeps the pin of an id such as "__proto__" as an own property', () => {
    expect(pinsOf([makePlanet('__proto__', 'projects', { pinnedSlot: 5 })])['__proto__']).toBe(5);
  });

  it('collects finite pinned slots and skips unpinned or non-finite planets', () => {
    const planets: EnginePlanet[] = [
      makePlanet('a', 'projects', { pinnedSlot: 3 }),
      makePlanet('b', 'projects', { pinnedSlot: null }),
      makePlanet('c', 'projects', { pinnedSlot: Number.NaN }),
    ];
    expect(pinsOf(planets)).toEqual({ a: 3 });
  });
});

describe('assignSlots: placement', () => {
  it('places a new planet on its hashed preferred slot when that slot is free', () => {
    const id = idWithPreferredSlot(17, 'solo');
    const result = assignSlots([makePlanet(id, 'projects')], null, {}, GAPS);
    expect(slotOf(result, id)).toBe(17);
    expect(result.overflowIds).toEqual([]);
  });

  it('is deterministic for identical input', () => {
    const planets = [makePlanet('x', 'projects'), makePlanet('y', 'projects'), makePlanet('z', 'tools')];
    expect(assignSlots(planets, null, {}, GAPS)).toEqual(assignSlots(planets, null, {}, GAPS));
  });

  it('gives the same result regardless of input order', () => {
    const planets = [makePlanet('x', 'projects'), makePlanet('y', 'projects')];
    expect(assignSlots(planets, null, {}, GAPS)).toEqual(assignSlots([...planets].reverse(), null, {}, GAPS));
  });

  it('never moves a planet that is present in the previous assignment', () => {
    const planets = [makePlanet('a', 'projects'), makePlanet('b', 'projects')];
    const before = assignSlots(planets, null, {}, GAPS);
    const after = assignSlots(planets, before, {}, GAPS);
    expect(after.slots).toEqual(before.slots);
  });

  it('treats a planet that moved to another orbit as new', () => {
    const before = assignSlots([makePlanet('m', 'projects')], null, { m: 9 }, GAPS);
    const after = assignSlots([makePlanet('m', 'tools')], before, {}, GAPS);
    expect(after.slots.m?.orbitId).toBe('tools');
  });
});

describe('assignSlots: adding and removing planets', () => {
  it('adding a colliding planet moves no existing planet (A pinned 10, B falls back, C hashed to 9)', () => {
    const idC = idWithPreferredSlot(9, 'c');
    const A = makePlanet('A', 'projects');
    const B = makePlanet('B', 'projects');
    const C = makePlanet(idC, 'projects');
    const pins = { A: 10, B: 11 };

    const before = assignSlots([A, B], null, pins, GAPS);
    expect(slotOf(before, 'A')).toBe(10);
    const after = assignSlots([A, B, C], before, pins, GAPS);

    expect(slotOf(after, 'A')).toBe(slotOf(before, 'A'));
    expect(slotOf(after, 'B')).toBe(slotOf(before, 'B'));
    expect(after.slots[idC]).toBeDefined();
    expect(circularSlotDistance(slotOf(after, idC) ?? 0, 10)).toBeGreaterThanOrEqual(GAP);
    assertNoOverlap(after, GAPS);
  });

  it('a new planet with an earlier id does not displace an existing planet that holds its slot', () => {
    // Recomputing from scratch would give the earlier id the slot and move the existing planet.
    const existing = idWithPreferredSlot(9, 'zz');
    const incoming = idWithPreferredSlot(9, 'aa');
    const before = assignSlots([makePlanet(existing, 'projects')], null, {}, GAPS);
    const after = assignSlots([makePlanet(incoming, 'projects'), makePlanet(existing, 'projects')], before, {}, GAPS);
    expect(slotOf(after, existing)).toBe(9);
    expect(circularSlotDistance(slotOf(after, incoming) ?? 0, 9)).toBeGreaterThanOrEqual(GAP);
    assertNoOverlap(after, GAPS);
  });

  it('removing a planet frees its slot and keeps the rest', () => {
    const planets = [makePlanet('a', 'projects'), makePlanet('b', 'projects'), makePlanet('c', 'projects')];
    const before = assignSlots(planets, null, {}, GAPS);
    const after = assignSlots(planets.slice(1), before, {}, GAPS);
    expect(after.slots.a).toBeUndefined();
    expect(slotOf(after, 'b')).toBe(slotOf(before, 'b'));
    expect(slotOf(after, 'c')).toBe(slotOf(before, 'c'));
  });

  it('removing then re-adding a planet restores a valid layout', () => {
    const planets = [makePlanet('a', 'projects'), makePlanet('b', 'projects'), makePlanet('c', 'projects')];
    const full = assignSlots(planets, null, {}, GAPS);
    const without = assignSlots(planets.slice(1), full, {}, GAPS);
    const restored = assignSlots(planets, without, {}, GAPS);
    expect(Object.keys(restored.slots).sort()).toEqual(['a', 'b', 'c']);
    expect(restored.overflowIds).toEqual([]);
    assertNoOverlap(restored, GAPS);
  });

  it('drops planets that left the list from the assignment', () => {
    const before = assignSlots([makePlanet('gone', 'projects')], null, {}, GAPS);
    const after = assignSlots([], before, {}, GAPS);
    expect(after).toEqual({ slots: {}, overflowIds: [], overflowPins: {} });
  });
});

describe('assignSlots: pins', () => {
  it('honors a newly set pin even when the planet already has a slot', () => {
    const planet = makePlanet('a', 'projects');
    const before = assignSlots([planet], null, { a: 10 }, GAPS);
    const after = assignSlots([planet], before, { a: 30 }, GAPS);
    expect(slotOf(after, 'a')).toBe(30);
  });

  it('keeps the previous slot when the pin is unchanged', () => {
    const planet = makePlanet('a', 'projects');
    const before = assignSlots([planet], null, { a: 10 }, GAPS);
    expect(slotOf(assignSlots([planet], before, { a: 10 }, GAPS), 'a')).toBe(10);
  });

  it('when two pins conflict, the lower id wins and the other falls back', () => {
    const planets = [makePlanet('A', 'projects'), makePlanet('B', 'projects')];
    const result = assignSlots(planets, null, { A: 10, B: 11 }, GAPS);
    expect(slotOf(result, 'A')).toBe(10);
    expect(slotOf(result, 'B')).toBeDefined();
    assertNoOverlap(result, GAPS);
  });

  it('a new pin displaces a previously placed planet that now collides with it', () => {
    const planets = [makePlanet('A', 'projects'), makePlanet('C', 'projects')];
    const before = assignSlots(planets, null, { A: 10 }, GAPS);
    const after = assignSlots(planets, before, { A: 10, C: 12 }, GAPS);
    expect(slotOf(after, 'C')).toBe(12);
    expect(circularSlotDistance(slotOf(after, 'A') ?? 0, 12)).toBeGreaterThanOrEqual(GAP);
    assertNoOverlap(after, GAPS);
  });
});

describe('assignSlots: retrying a pin that could not land', () => {
  const A = makePlanet('A', 'projects');
  const B = makePlanet('B', 'projects');
  const pins = { A: 10, B: 11 };

  it('lands the pin once the blocker leaves, and moves no other planet', () => {
    const other = makePlanet(idWithPreferredSlot(50, 'other'), 'projects');
    const before = assignSlots([A, B, other], null, pins, GAPS);
    expect(slotOf(before, 'B')).not.toBe(11);

    const after = assignSlots([B, other], before, { B: 11 }, GAPS);

    expect(slotOf(after, 'B')).toBe(11);
    expect(slotOf(after, other.id)).toBe(slotOf(before, other.id));
    assertNoOverlap(after, GAPS);
  });

  it('lands the pin once the viewport grows and the gap shrinks, and moves no other planet', () => {
    const before = assignSlots([A, B], null, pins, GAPS);
    const after = assignSlots([A, B], before, pins, { ...GAPS, projects: 1 });
    expect(slotOf(after, 'B')).toBe(11);
    expect(slotOf(after, 'A')).toBe(slotOf(before, 'A'));
  });

  it('changes nothing while the blocker stays', () => {
    const before = assignSlots([A, B], null, pins, GAPS);
    const again = assignSlots([A, B], before, pins, GAPS);
    expect(again).toEqual(before);
    expect(assignSlots([A, B], again, pins, GAPS)).toEqual(before);
  });

  it('lands on a slot that only overlaps the old slot of the same planet', () => {
    const previous: SlotAssignment = {
      slots: { B: { orbitId: 'projects', slot: 11 + GAP - 1, pin: 11 } },
      overflowIds: [],
      overflowPins: {},
    };
    expect(slotOf(assignSlots([B], previous, { B: 11 }, GAPS), 'B')).toBe(11);
  });

  it('takes priority over a new planet that hashes to the waiting slot', () => {
    const before = assignSlots([A, B], null, pins, GAPS);
    const incoming = idWithPreferredSlot(11, 'AA');
    const after = assignSlots([B, makePlanet(incoming, 'projects')], before, { B: 11 }, GAPS);
    expect(slotOf(after, 'B')).toBe(11);
    assertNoOverlap(after, GAPS);
  });

  it('lands a chain of waiting pins in one call, whatever the id order', () => {
    const slots = {
      P: { orbitId: 'projects', slot: 20, pin: 30 },
      Q: { orbitId: 'projects', slot: 30, pin: 40 },
    };
    const previous: SlotAssignment = { slots, overflowIds: [], overflowPins: {} };
    const planets = [makePlanet('P', 'projects'), makePlanet('Q', 'projects')];
    const after = assignSlots(planets, previous, { P: 30, Q: 40 }, GAPS);
    expect(slotOf(after, 'P')).toBe(30);
    expect(slotOf(after, 'Q')).toBe(40);
  });

  it('an overflowed planet never evicts its blocker, then lands when the blocker leaves', () => {
    const full = { projects: SLOT_COUNT };
    const before = assignSlots([A, B], null, pins, full);
    expect(before.overflowIds).toEqual(['B']);

    const again = assignSlots([A, B], before, pins, full);
    expect(again).toEqual(before);

    const after = assignSlots([B], again, { B: 11 }, full);
    expect(slotOf(after, 'B')).toBe(11);
    expect(after.overflowPins).toEqual({});
  });

  it('a changed pin on an overflowed planet counts as newly set', () => {
    const full = { projects: SLOT_COUNT };
    const before = assignSlots([A, B], null, pins, full);
    const after = assignSlots([A, B], before, { A: 10, B: 40 }, full);
    expect(slotOf(after, 'B')).toBe(40);
    expect(after.overflowIds).toEqual(['A']);
  });

  it('hiding and unhiding an overflowed planet does not turn its pin into a new one', () => {
    const full = { projects: SLOT_COUNT };
    const before = assignSlots([A, B], null, pins, full);
    const hidden = assignSlots([A, { ...B, hidden: true }], before, pins, full);
    const shown = assignSlots([A, B], hidden, pins, full);
    expect(slotOf(shown, 'A')).toBe(10);
    expect(shown.overflowIds).toEqual(['B']);
  });
});

describe('assignSlots: hiding and displacement', () => {
  it('a pin set while the planet is hidden is still newly set when it is shown again', () => {
    const A = makePlanet('A', 'projects');
    const B = makePlanet('B', 'projects');
    const pins = { A: 10, B: 10 };
    const before = assignSlots([A, B], null, { A: 40, B: 10 }, GAPS);
    const hidden = assignSlots([{ ...A, hidden: true }, B], before, pins, GAPS);
    expect(slotOf(hidden, 'A')).toBe(40);
    expect(slotOf(hidden, 'B')).toBe(10);

    const shown = assignSlots([A, B], hidden, pins, GAPS);

    expect(slotOf(shown, 'A')).toBe(10);
    assertNoOverlap(shown, GAPS);
  });

  it('forgets a pending pin when the pin is removed or the planet changes orbit', () => {
    const full = { projects: SLOT_COUNT, tools: GAP };
    const A = makePlanet('A', 'projects');
    const before = assignSlots([A, makePlanet('__proto__', 'projects')], null, { A: 10, ['__proto__']: 11 }, full);
    expect(Object.keys(before.overflowPins)).toHaveLength(1);
    expect(assignSlots([A, makePlanet('__proto__', 'projects')], before, { A: 10 }, full).overflowPins).toEqual({});
    const moved = assignSlots([A, makePlanet('__proto__', 'tools')], before, { A: 10, ['__proto__']: 11 }, full);
    expect(Object.entries(moved.slots).map(([, entry]) => entry.slot).sort()).toEqual([10, 11]);
  });

  it('hiding keeps the slot reserved, so unhiding restores it', () => {
    const before = assignSlots([makePlanet('X', 'projects')], null, {}, GAPS);
    const hidden = assignSlots([makePlanet('X', 'projects', { hidden: true })], before, {}, GAPS);
    expect(slotOf(hidden, 'X')).toBe(slotOf(before, 'X'));
    expect(hidden.overflowIds).toEqual([]);
    const restored = assignSlots([makePlanet('X', 'projects')], hidden, {}, GAPS);
    expect(slotOf(restored, 'X')).toBe(slotOf(before, 'X'));
  });

  it('a new planet cannot take a slot reserved by a hidden planet', () => {
    const before = assignSlots([makePlanet('X', 'projects')], null, {}, GAPS);
    const reserved = slotOf(before, 'X') ?? 0;
    const intruder = idWithPreferredSlot(reserved, 'yy');
    const hidden = assignSlots(
      [makePlanet('X', 'projects', { hidden: true }), makePlanet(intruder, 'projects')],
      before,
      {},
      GAPS,
    );
    expect(circularSlotDistance(slotOf(hidden, intruder) ?? 0, reserved)).toBeGreaterThanOrEqual(GAP);
    assertNoOverlap(hidden, GAPS);
  });

  it('a planet displaced by a newly set pin searches from its old slot', () => {
    const before = assignSlots([makePlanet('P', 'projects')], null, { P: 30 }, GAPS);
    const after = assignSlots([makePlanet('P', 'projects'), makePlanet('Q', 'projects')], before, { P: 30, Q: 31 }, GAPS);
    expect(slotOf(after, 'Q')).toBe(31);
    expect(circularSlotDistance(slotOf(after, 'P') ?? 0, 30)).toBeLessThanOrEqual(2 * GAP);
    assertNoOverlap(after, GAPS);
  });
});

describe('assignSlots: overflow and filtering', () => {
  it('reports overflow without throwing when an orbit is full', () => {
    const planets = [makePlanet('a', 'projects'), makePlanet('b', 'projects'), makePlanet('c', 'projects')];
    const result = assignSlots(planets, null, {}, { projects: SLOT_COUNT });
    expect(Object.keys(result.slots)).toHaveLength(1);
    expect(result.overflowIds).toHaveLength(2);
    expect([...Object.keys(result.slots), ...result.overflowIds].sort()).toEqual(['a', 'b', 'c']);
  });

  it('places an overflowed planet on a later call once its neighbour leaves', () => {
    const gaps = { projects: SLOT_COUNT };
    const planets = [makePlanet('a', 'projects'), makePlanet('b', 'projects')];
    const full = assignSlots(planets, null, {}, gaps);
    const placedId = Object.keys(full.slots)[0] ?? '';
    const overflowId = full.overflowIds[0] ?? '';
    const later = assignSlots(planets.filter((planet) => planet.id !== placedId), full, {}, gaps);
    expect(later.slots[overflowId]).toBeDefined();
    expect(later.overflowIds).toEqual([]);
  });

  it('excludes hidden planets and planets on orbits without a gap', () => {
    const planets = [
      makePlanet('hidden', 'projects', { hidden: true }),
      makePlanet('lost', 'nowhere'),
      makePlanet('ok', 'projects'),
    ];
    const result = assignSlots(planets, null, {}, GAPS);
    expect(Object.keys(result.slots)).toEqual(['ok']);
    expect(result.overflowIds).toEqual([]);
  });
});

describe('assignSlots properties', () => {
  const ORBITS = ['o1', 'o2'] as const;
  const IDS = Array.from({ length: 30 }, (_, index) => `p${index}`);

  const planetsArb: fc.Arbitrary<EnginePlanet[]> = fc
    .array(
      fc.record({
        orbitId: fc.constantFrom(...ORBITS, 'ghost'),
        hidden: fc.boolean(),
        pinnedSlot: fc.option(fc.integer({ min: -5, max: 100 }), { nil: null }),
      }),
      { maxLength: 30 },
    )
    .map((rows) => rows.map((row, index) => makePlanet(IDS[index] ?? `extra${index}`, row.orbitId, row)));

  const gapsArb = fc.record({
    o1: fc.integer({ min: 1, max: SLOT_COUNT }),
    o2: fc.integer({ min: 1, max: SLOT_COUNT }),
  });

  const previousArb: fc.Arbitrary<SlotAssignment | null> = fc.option(
    fc.record({
      slots: fc.dictionary(
        fc.constantFrom(...IDS),
        fc.record({
          orbitId: fc.constantFrom(...ORBITS),
          slot: fc.integer({ min: 0, max: SLOT_COUNT - 1 }),
          pin: fc.option(fc.integer({ min: 0, max: SLOT_COUNT - 1 }), { nil: null }),
        }),
      ),
      overflowIds: fc.constant<string[]>([]),
      overflowPins: fc.constant({}),
    }),
    { nil: null },
  );

  const pinsArb = fc.dictionary(fc.constantFrom(...IDS), fc.integer({ min: -5, max: 100 }));

  it('never overlaps, never contains missing ids, and partitions visible planets into slots and overflow', () => {
    fc.assert(
      fc.property(planetsArb, previousArb, pinsArb, gapsArb, (planets, previous, pins, gaps) => {
        const result = assignSlots(planets, previous, pins, gaps);
        const visibleIds = planets
          .filter((planet) => !planet.hidden && planet.orbitId in gaps)
          .map((planet) => planet.id)
          .sort();
        const placedIds = Object.keys(result.slots);
        const knownIds = planets.filter((planet) => planet.orbitId in gaps).map((planet) => planet.id);
        expect(placedIds.every((id) => knownIds.includes(id))).toBe(true);
        const placedVisible = placedIds.filter((id) => visibleIds.includes(id));
        expect([...placedVisible, ...result.overflowIds].sort()).toEqual(visibleIds);
        for (const entry of Object.values(result.slots)) {
          expect(Number.isInteger(entry.slot)).toBe(true);
          expect(entry.slot).toBeGreaterThanOrEqual(0);
          expect(entry.slot).toBeLessThan(SLOT_COUNT);
        }
        assertNoOverlap(result, gaps);
      }),
      { numRuns: 300 },
    );
  });

  it('adding planets without pins never moves a placed planet', () => {
    fc.assert(
      fc.property(planetsArb, gapsArb, planetsArb, (base, gaps, extra) => {
        const before = assignSlots(base, null, {}, gaps);
        const added = extra.map((planet, index) => ({ ...planet, id: `extra-${index}` }));
        const grown = assignSlots([...base, ...added], before, {}, gaps);
        for (const [id, entry] of Object.entries(before.slots)) {
          expect(grown.slots[id]?.slot).toBe(entry.slot);
        }
      }),
      { numRuns: 300 },
    );
  });

  it('removing planets never moves a remaining placed planet', () => {
    fc.assert(
      fc.property(planetsArb, gapsArb, (base, gaps) => {
        const before = assignSlots(base, null, {}, gaps);
        const remaining = base.filter((_, index) => index % 2 === 0);
        const after = assignSlots(remaining, before, {}, gaps);
        for (const planet of remaining) {
          const prior = before.slots[planet.id];
          if (prior !== undefined) expect(after.slots[planet.id]?.slot).toBe(prior.slot);
        }
      }),
      { numRuns: 300 },
    );
  });

  it('a repeated call with the same input changes nothing', () => {
    fc.assert(
      fc.property(planetsArb, previousArb, pinsArb, gapsArb, (planets, previous, pins, gaps) => {
        const once = assignSlots(planets, previous, pins, gaps);
        expect(assignSlots(planets, once, pins, gaps)).toEqual(once);
      }),
      { numRuns: 300 },
    );
  });

  it('retrying waiting pins moves only planets that land exactly on their own pin', () => {
    fc.assert(
      fc.property(planetsArb, pinsArb, gapsArb, (planets, pins, gaps) => {
        const before = assignSlots(planets, null, pins, gaps);
        const remaining = planets.filter((_, index) => index % 2 === 0);
        const after = assignSlots(remaining, before, pins, gaps);
        for (const planet of remaining) {
          const prior = before.slots[planet.id];
          const next = after.slots[planet.id];
          if (prior === undefined || next?.slot === prior.slot) continue;
          expect(next?.slot).toBe(prior.pin);
        }
      }),
      { numRuns: 300 },
    );
  });
});
