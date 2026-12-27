// Engine-owned types (the project plan §1.2a). This file imports nothing: no ipc/, React, Pixi, Tauri or Zustand.

export type Urgency = 'none' | 'soon' | 'now';

export type PlanetVisualState = 'idle' | 'hover' | 'focus' | 'urgent';

export type OrbitPositioning = 'slots' | 'clock';

/**
 * Planet as the engine sees it. Shaped like the wire PlanetSpec, but owned here;
 * src/ipc/mapping.ts (M3) converts wire types into this shape.
 */
export interface EnginePlanet {
  readonly id: string;
  readonly orbitId: string;
  /** 0..1, drives the planet size. */
  readonly weight: number;
  readonly urgency: Urgency;
  /** Pinned slot on the orbit grid, read by pinsOf(). `null` means not pinned (hashed placement). */
  readonly pinnedSlot: number | null;
  readonly hidden: boolean;
  /** Optional start timestamp (Unix epoch ms) for clock-positioned orbits. */
  readonly startsAt?: number | null;
  /** Optional end timestamp (Unix epoch ms) for clock-positioned orbits. */
  readonly endsAt?: number | null;
}

export interface OrbitConfig {
  readonly id: string;
  /** 0 is the innermost ring. */
  readonly ringIndex: number;
  /** Seconds for one full revolution at normal speed. Must be > 0. */
  readonly secondsPerRevolution: number;
  readonly direction: 1 | -1;
  /** How planets are arranged on this ring. Defaults to `'slots'`. */
  readonly positioning?: OrbitPositioning;
  /** Visible start hour (0..24) for `'clock'` positioning. Defaults to 6. */
  readonly windowStartHour?: number;
  /** Visible end hour (0..24) for `'clock'` positioning. Defaults to 24. */
  readonly windowEndHour?: number;
  /** When true on a `'clock'` orbit, only the now marker and event duration arcs are emitted (no planets). */
  readonly arcsOnly?: boolean;
}

/** Logical (CSS) pixels. The devicePixelRatio does not change layout. */
export interface Viewport {
  readonly width: number;
  readonly height: number;
  readonly devicePixelRatio: number;
  /** Only the primary monitor is supported for now (the project plan Q3). */
  readonly monitorId: string;
}

/** Grid slot of one placed planet, on its orbit. */
export interface SlotEntry {
  readonly orbitId: string;
  readonly slot: number;
  /** Requested pinned slot at the last placement, or null. Decides whether a pin is newly set. */
  readonly pin: number | null;
}

/** Pin request of a planet that has no slot. Kept so the pin is not mistaken for a newly set one. */
export interface PendingPin {
  readonly orbitId: string;
  readonly pin: number;
}

/** Sticky slot assignment (the project plan §1.1). Carried by EngineState; only slots.ts writes it. */
export interface SlotAssignment {
  /** Placed planets by id. Hidden planets keep their entry (reserved), so unhiding restores the slot. */
  readonly slots: Readonly<Record<string, SlotEntry>>;
  /** Visible planets that have no free slot. Not drawn; retried on the next assignment. */
  readonly overflowIds: readonly string[];
  /** Pins already requested by planets without a slot, by planet id. */
  readonly overflowPins: Readonly<Record<string, PendingPin>>;
}

export interface ExitingSnapshot {
  readonly orbitId: string;
  readonly slot: number;
  readonly weight: number;
  readonly urgency: Urgency;
}

export interface PresenceEntry {
  /** Current linear presence progress in [0, 1]. */
  readonly value: number;
  /** Target: 1 for present/entering, 0 for exiting. */
  readonly target: 0 | 1;
  /** Snapshot of an exiting planet so it can animate out after removal. */
  readonly exiting?: ExitingSnapshot;
}

export interface EngineState {
  /** Seconds of simulated time. */
  readonly time: number;
  /** Injected wall-clock time in Unix epoch ms (never Date.now()) for clock-positioned orbits. */
  readonly clockMs: number;
  /** Injected local timezone offset in minutes east of UTC (default 0). */
  readonly clockTzOffsetMinutes?: number;
  readonly orbits: readonly OrbitConfig[];
  readonly planets: readonly EnginePlanet[];
  /** Slot placement. Set by createEngineState / updateLayout only, never by step or buildScene. */
  readonly assignment: SlotAssignment;
  /** Current rotation per orbit id, radians in [0, TAU). */
  readonly phases: Readonly<Record<string, number>>;
  /** Enter/exit presence per planet id. Settled planets stay at value=1, target=1. */
  readonly presence: Readonly<Record<string, PresenceEntry>>;
  readonly hoverId: string | null;
  /** When true, planets stay on their rings (Static tier, the project plan §1.7). */
  readonly reducedMotion: boolean;
}

export interface Interaction {
  readonly focusedId: string | null;
}

export interface SceneOrbit {
  readonly id: string;
  readonly ringIndex: number;
  readonly radius: number;
  readonly positioning: OrbitPositioning;
}

export interface SceneClockMarker {
  readonly orbitId: string;
  readonly radius: number;
  /** Angle in radians in [0, TAU), where 0:00 is at top (-PI/2 normalized to 3*PI/2). */
  readonly angle: number;
}

export interface SceneClockArc {
  readonly planetId: string;
  readonly orbitId: string;
  readonly radius: number;
  readonly startAngle: number;
  readonly endAngle: number;
  readonly presence: number;
}

export interface ScenePlanet {
  readonly id: string;
  readonly orbitId: string;
  /** Stable grid slot on the orbit (0..SLOT_COUNT-1), or lane index for clock-positioned planets. */
  readonly slot: number;
  readonly x: number;
  readonly y: number;
  readonly size: number;
  /** Absolute angle in radians, [0, TAU). */
  readonly angle: number;
  readonly state: PlanetVisualState;
  /** Eased enter/exit presence in [0, 1]. */
  readonly presence: number;
  /** True while animating out after removal; ignored by hit-test and focus. */
  readonly exiting?: boolean;
}

export interface Scene {
  readonly monitorId: string;
  readonly width: number;
  readonly height: number;
  readonly hub: { readonly x: number; readonly y: number; readonly radius: number };
  readonly orbits: readonly SceneOrbit[];
  readonly planets: readonly ScenePlanet[];
  /** Visible planets that found no free slot on their orbit. */
  readonly overflowIds: readonly string[];
  /** Current-time markers on clock-positioned orbits. */
  readonly clockMarkers: readonly SceneClockMarker[];
  /** Duration arcs for timed events on clock-positioned orbits. */
  readonly clockArcs: readonly SceneClockArc[];
}

export interface PlacedPlanet {
  readonly id: string;
  readonly orbitId: string;
  readonly slot: number;
  readonly size: number;
}

export interface LayoutResult {
  readonly hubRadius: number;
  readonly radii: Readonly<Record<string, number>>;
  readonly assignment: SlotAssignment;
  readonly placed: readonly PlacedPlanet[];
  readonly overflowIds: readonly string[];
}
