// Sticky slot assignment: the only place that decides which grid slot a planet occupies. Pure.
import { TAU, fnv1a32 } from './math';
import type { EnginePlanet, PendingPin, SlotAssignment, SlotEntry } from './types';

/** Number of grid slots on every orbit (5 degrees each). */
export const SLOT_COUNT = 72;
export const SLOT_ANGLE = TAU / SLOT_COUNT;

/** Minimum slot distance between two planets on each orbit, keyed by orbit id. */
export type OrbitGaps = Readonly<Record<string, number>>;
/** Requested pinned slots, keyed by planet id. */
export type Pins = Readonly<Record<string, number>>;

type Entries = Readonly<Record<string, SlotEntry>>;

export function wrapSlot(slot: number): number {
  return ((slot % SLOT_COUNT) + SLOT_COUNT) % SLOT_COUNT;
}

/** Shortest distance between two slots on the ring, in slots. */
export function circularSlotDistance(a: number, b: number): number {
  const steps = Math.abs(wrapSlot(a) - wrapSlot(b));
  return Math.min(steps, SLOT_COUNT - steps);
}

/** Collects the finite pinned slot of every planet that has one. Own properties only, so ids like "__proto__" work. */
export function pinsOf(planets: readonly EnginePlanet[]): Pins {
  return Object.fromEntries(
    planets.flatMap((planet) =>
      planet.pinnedSlot !== null && Number.isFinite(planet.pinnedSlot)
        ? [[planet.id, Math.floor(planet.pinnedSlot)] as const]
        : [],
    ),
  );
}

function has(record: object, id: string): boolean {
  return Object.prototype.hasOwnProperty.call(record, id);
}

function gapOf(gaps: OrbitGaps, orbitId: string): number {
  return gaps[orbitId] ?? SLOT_COUNT;
}

function isValidSlot(slot: number): boolean {
  return Number.isInteger(slot) && slot >= 0 && slot < SLOT_COUNT;
}

function compareIds(a: string, b: string): number {
  if (a < b) return -1;
  return a > b ? 1 : 0;
}

/** Requested pin of a planet, as a wrapped slot, or null when it has none. */
function pinOf(pins: Pins, id: string): number | null {
  const pin = has(pins, id) ? pins[id] : undefined;
  return pin !== undefined && Number.isFinite(pin) ? wrapSlot(Math.floor(pin)) : null;
}

/** Planets on a known orbit (hidden included), sorted by id so the result does not depend on input order. */
function knownPlanets(planets: readonly EnginePlanet[], gaps: OrbitGaps): EnginePlanet[] {
  return planets
    .filter((planet) => Object.prototype.hasOwnProperty.call(gaps, planet.orbitId))
    .sort((a, b) => compareIds(a.id, b.id));
}

/** True when no planet already on this orbit is closer than `gap`. */
function fits(entries: Entries, orbitId: string, slot: number, gap: number): boolean {
  return Object.values(entries).every(
    (entry) => entry.orbitId !== orbitId || circularSlotDistance(entry.slot, slot) >= gap,
  );
}

/** Adds the planet at `slot` if it fits. `pin` is the requested pin, recorded for the next call. */
function tryPlace(
  entries: Entries,
  id: string,
  orbitId: string,
  slot: number,
  gap: number,
  pin: number | null,
): Entries | null {
  if (!fits(entries, orbitId, slot, gap)) return null;
  return { ...entries, [id]: { orbitId, slot, pin } };
}

/** Nearest free slot to `preferred`, searching outward; forward before backward at equal distance. */
function placeNearest(
  entries: Entries,
  id: string,
  orbitId: string,
  preferred: number,
  gap: number,
  pin: number | null,
): Entries | null {
  for (let offset = 0; offset < SLOT_COUNT; offset += 1) {
    const forward = tryPlace(entries, id, orbitId, wrapSlot(preferred + offset), gap, pin);
    if (forward !== null) return forward;
    const backward = tryPlace(entries, id, orbitId, wrapSlot(preferred - offset), gap, pin);
    if (backward !== null) return backward;
  }
  return null;
}

/** The previous placement of a planet, if it is still on the same orbit with a valid slot. */
function priorFor(previous: SlotAssignment | null, planet: EnginePlanet): SlotEntry | undefined {
  const prior = previous !== null && has(previous.slots, planet.id) ? previous.slots[planet.id] : undefined;
  if (prior === undefined || prior.orbitId !== planet.orbitId || !isValidSlot(prior.slot)) return undefined;
  return prior;
}

/** The pin request recorded for a planet on its current orbit by the last call, placed or not. */
function recordedPin(previous: SlotAssignment | null, planet: EnginePlanet): number | null {
  if (previous === null) return null;
  const record: SlotEntry | PendingPin | undefined = has(previous.slots, planet.id)
    ? previous.slots[planet.id]
    : has(previous.overflowPins, planet.id)
      ? previous.overflowPins[planet.id]
      : undefined;
  return record !== undefined && record.orbitId === planet.orbitId ? record.pin : null;
}

/**
 * Step 1: newly set pins claim their slot first. A pin is newly set when it differs from the one
 * recorded by the last call. A conflicting pin falls through to the later steps.
 */
function placePinned(
  planets: readonly EnginePlanet[],
  pins: Pins,
  previous: SlotAssignment | null,
  gaps: OrbitGaps,
): Entries {
  return planets.reduce<Entries>((entries, planet) => {
    const pin = pinOf(pins, planet.id);
    if (pin === null || pin === recordedPin(previous, planet)) return entries;
    return tryPlace(entries, planet.id, planet.orbitId, pin, gapOf(gaps, planet.orbitId), pin) ?? entries;
  }, {});
}

/**
 * Step 2: planets already placed keep their slot, hidden ones included so that unhiding restores them.
 * Only a collision with a newly set pin can move them.
 */
function placeKept(
  entries: Entries,
  planets: readonly EnginePlanet[],
  previous: SlotAssignment | null,
  pins: Pins,
  gaps: OrbitGaps,
): Entries {
  return planets.reduce<Entries>((current, planet) => {
    if (has(current, planet.id)) return current;
    const prior = priorFor(previous, planet);
    if (prior === undefined) return current;
    const gap = gapOf(gaps, planet.orbitId);
    // A hidden planet does not try its pin, so a pin set meanwhile must stay "newly set".
    const pin = planet.hidden ? prior.pin : pinOf(pins, planet.id);
    return tryPlace(current, planet.id, planet.orbitId, prior.slot, gap, pin) ?? current;
  }, entries);
}

/** One pass of step 3: every planet that is off its pin takes the pinned slot if it is free. */
function retryPinsOnce(entries: Entries, planets: readonly EnginePlanet[], pins: Pins, gaps: OrbitGaps): Entries {
  return planets.reduce<Entries>((current, planet) => {
    const pin = pinOf(pins, planet.id);
    if (pin === null || (has(current, planet.id) && current[planet.id]?.slot === pin)) return current;
    const others = Object.fromEntries(Object.entries(current).filter(([id]) => id !== planet.id));
    return tryPlace(others, planet.id, planet.orbitId, pin, gapOf(gaps, planet.orbitId), pin) ?? current;
  }, entries);
}

/**
 * Step 3: waiting pins land on their slot if it is free, without moving any other planet.
 * A planet that lands can free the slot another one waits for, so passes repeat until nothing
 * changes. A planet on its pin never leaves it, so there is at most one pass per planet, plus one.
 */
function placeWaitingPins(
  entries: Entries,
  planets: readonly EnginePlanet[],
  pins: Pins,
  gaps: OrbitGaps,
): Entries {
  let current = entries;
  for (;;) {
    const next = retryPinsOnce(current, planets, pins, gaps);
    if (next === current) return current;
    current = next;
  }
}

/**
 * Step 4: remaining planets take the nearest free slot. A planet displaced in this call searches
 * from its old slot; any other new planet searches from its hashed preferred slot.
 */
function placeNew(
  entries: Entries,
  planets: readonly EnginePlanet[],
  previous: SlotAssignment | null,
  pins: Pins,
  gaps: OrbitGaps,
): Entries {
  return planets.reduce<Entries>((current, planet) => {
    if (has(current, planet.id)) return current;
    const preferred = priorFor(previous, planet)?.slot ?? fnv1a32(planet.id) % SLOT_COUNT;
    const gap = gapOf(gaps, planet.orbitId);
    return placeNearest(current, planet.id, planet.orbitId, preferred, gap, pinOf(pins, planet.id)) ?? current;
  }, entries);
}

/** Pins of planets left without a slot. A hidden planet is not retried, so it keeps its earlier record. */
function pendingPinsOf(
  slots: Entries,
  planets: readonly EnginePlanet[],
  previous: SlotAssignment | null,
  pins: Pins,
): Readonly<Record<string, PendingPin>> {
  return Object.fromEntries(
    planets.flatMap((planet) => {
      if (has(slots, planet.id)) return [];
      const pin = planet.hidden ? recordedPin(previous, planet) : pinOf(pins, planet.id);
      return pin === null ? [] : [[planet.id, { orbitId: planet.orbitId, pin }] as const];
    }),
  );
}

/**
 * Assigns grid slots. Rules, in order:
 * 1. Newly set pins are honored first; of two conflicting pins the lower id wins.
 *    A pin is newly set when it differs from the pin recorded by the last call.
 * 2. A planet in `previous` on the same orbit keeps its slot, unless a newly set pin collides with it.
 *    Hidden planets keep their slot too (hiding is not removal), so unhiding restores it.
 * 3. A visible planet whose pin could not land earlier retries it on every call. It lands only when
 *    the slot is free, and it never moves another planet.
 * 4. Every other visible planet takes the nearest free slot: from its old slot if it was displaced,
 *    otherwise from its hashed preferred slot.
 * Visible planets with no free slot are listed in `overflowIds` (drawn nowhere, no throw); they are
 * retried on the next call. Removed planets free their slots. Planets on orbits without a gap are skipped.
 * Every placement is checked against all placed planets on its orbit, so no two overlap.
 * Calling again with the same input returns an equal assignment.
 */
export function assignSlots(
  planets: readonly EnginePlanet[],
  previous: SlotAssignment | null,
  pins: Pins,
  gaps: OrbitGaps,
): SlotAssignment {
  const known = knownPlanets(planets, gaps);
  const visible = known.filter((planet) => !planet.hidden);
  const pinned = placePinned(visible, pins, previous, gaps);
  const kept = placeKept(pinned, known, previous, pins, gaps);
  const landed = placeWaitingPins(kept, visible, pins, gaps);
  const slots = placeNew(landed, visible, previous, pins, gaps);
  const overflowIds = visible.filter((planet) => !has(slots, planet.id)).map((planet) => planet.id);
  return { slots, overflowIds, overflowPins: pendingPinsOf(slots, known, previous, pins) };
}
