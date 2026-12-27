// Public API of the engine. Other layers import from here only.
export type {
  EnginePlanet,
  EngineState,
  ExitingSnapshot,
  Interaction,
  LayoutResult,
  OrbitConfig,
  OrbitPositioning,
  PendingPin,
  PlacedPlanet,
  PlanetVisualState,
  PresenceEntry,
  Scene,
  SceneClockArc,
  SceneClockMarker,
  SceneOrbit,
  ScenePlanet,
  SlotAssignment,
  SlotEntry,
  Urgency,
  Viewport,
} from './types';

export { TAU, MAX_DT_SECONDS, clampDt } from './math';
export {
  SLOT_COUNT,
  MIN_HIT_SIZE,
  planetSize,
  computeOrbitRadii,
  computeOrbitGaps,
  computeRingGeometry,
  layoutPlanets,
} from './layout';
export type { RingGeometry } from './layout';
export { assignSlots, circularSlotDistance, pinsOf } from './slots';
export type { OrbitGaps, Pins } from './slots';
export {
  PRESENCE_DURATION_SECONDS,
  URGENT_SPEED_FACTOR,
  createEngineState,
  hasActiveTransitions,
  setClockMs,
  setHover,
  setReducedMotion,
  step,
  updateLayout,
} from './orbit';
export type { EngineStateInput } from './orbit';
export { clockAngleForMs, quantizeClockMs } from './clock';
export { DURATIONS_MS, EASINGS, SPRING_PRESETS, cubicBezier, progressForElapsed, springStep } from './motion';
export type { DurationToken, Easing, SpringConfig, SpringState } from './motion';
export { hitTest, hitTestClockArc } from './hittest';
export { moveFocus, reconcileFocus } from './focus';
export type { FocusAnchor, FocusKey } from './focus';
export { buildScene } from './scene';
export { FRAME_RATE_TIERS, selectTier } from './tiers';
export type { FrameTier, TierInput } from './tiers';
