// Smoothness of the ring names, headless (UI-8a). Runs 600 frames of the demo orbit, with a steady frame time and
// with a jittery one, through the same tracker the renderer uses, and checks what a person would see: a name stays
// put, or glides to a new spot in at most 160 ms without a jump, and under reduced motion it never eases.
import { describe, expect, it } from 'vitest';
import { demoPlanets } from '../../dev/demoPlanets';
import { buildScene, createEngineState, step } from '../../engine';
import type { EngineState, Scene, Viewport } from '../../engine';
import { orbitsForUnified, selectOrbitPlanets } from '../../layout/unified';
import { nameAnchor } from './ringNameLayout';
import { MAX_STEP_MS, NAME_EASE_MS, restingMotion, stepNameMotion } from './ringNameMotion';
import { RingNameTracker } from './ringNameTracker';
import type { TrackedName } from './ringNameTracker';

const VIEWPORT: Viewport = { width: 1366, height: 768, devicePixelRatio: 1, monitorId: 'primary' };
const NOW_MS = Date.UTC(2026, 11, 22, 10, 0, 0);
const FRAMES = 600;
const FRAME_MS = 1000 / 60;
/** Engine seconds per frame. Large on purpose: planets cross the top of every ring within the 600 frames. */
const ENGINE_SECONDS_PER_FRAME = 3;
const WIDTH_PX = 80;
const SUBPIXEL_PX = 0.25;
const MAX_FLIP_MS = 160;

function engine(): EngineState {
  const demo = demoPlanets(24, NOW_MS);
  const planets = selectOrbitPlanets(demo.planets, demo.display, demo.orbitApps);
  return createEngineState({ orbits: orbitsForUnified(planets), planets, viewport: VIEWPORT, clockMs: NOW_MS });
}

interface FrameRecord {
  readonly timeMs: number;
  readonly names: readonly TrackedName[];
  readonly scene: Scene;
  readonly easing: boolean;
}

function run(frameMs: (frame: number) => number, reduced: boolean): FrameRecord[] {
  let state = engine();
  for (let i = 0; i < 5; i += 1) state = step(state, 1);
  const tracker = new RingNameTracker();
  const records: FrameRecord[] = [];
  let timeMs = 0;
  for (let frame = 0; frame < FRAMES; frame += 1) {
    timeMs += frameMs(frame);
    state = step(state, ENGINE_SECONDS_PER_FRAME);
    const scene = buildScene(state, VIEWPORT, { focusedId: null });
    const result = tracker.update(scene, () => WIDTH_PX, timeMs, reduced);
    records.push({ timeMs, names: result.names, scene, easing: result.easing });
  }
  return records;
}

function seriesOf(records: readonly FrameRecord[], id: string): TrackedName[] {
  return records.flatMap((record) => record.names.filter((name) => name.id === id));
}

const steady = (): number => FRAME_MS;
/** Deterministic jitter between 8 and 28 ms, like a display that drops and catches up. */
const jittery = (frame: number): number => 8 + ((frame * 7919) % 21);

describe.each([
  ['a steady 60 Hz frame time', steady],
  ['a jittery frame time', jittery],
])('ring names over 600 frames with %s', (_label, frameMs) => {
  const records = run(frameMs, false);
  const ids = records[0]?.names.map((name) => name.id) ?? [];

  it('has names to follow', () => {
    expect(ids.length).toBeGreaterThanOrEqual(2);
  });

  it('draws every name at its target anchor, to a quarter pixel, whenever it is not easing', () => {
    for (const id of ids) {
      const series = seriesOf(records, id);
      series.forEach((name, index) => {
        const radius = records[index]?.scene.orbits.find((orbit) => orbit.id === id)?.radius ?? 0;
        const hub = records[index]?.scene.hub ?? { x: 0, y: 0 };
        const target = nameAnchor(hub, radius, name.targetDeg);
        const settled = name.shownDeg === name.targetDeg;
        if (settled) {
          expect(Math.hypot(name.x - target.x, name.y - target.y)).toBeLessThan(SUBPIXEL_PX);
        }
      });
    }
  });

  it('eases a flip in at most 160 ms, monotonically, and never in one jump', () => {
    let flips = 0;
    for (const id of ids) {
      const series = seriesOf(records, id);
      let segmentStart = -1;
      for (let i = 1; i < series.length; i += 1) {
        const previous = series[i - 1] as TrackedName;
        const current = series[i] as TrackedName;
        const retargeted = current.targetDeg !== previous.targetDeg;
        if (retargeted) flips += 1;
        const distance = Math.abs(current.targetDeg - previous.shownDeg);
        if (retargeted && distance > 0) {
          // The first frame of a flip never covers more than a fifth of the way.
          expect(Math.abs(current.shownDeg - previous.shownDeg)).toBeLessThanOrEqual(distance * 0.2 + 1e-9);
        }
        if (current.shownDeg !== current.targetDeg) {
          if (segmentStart < 0 || retargeted) segmentStart = records[i - 1]?.timeMs ?? 0;
          expect(Math.abs(current.shownDeg - current.targetDeg)).toBeLessThanOrEqual(
            Math.abs(previous.shownDeg - previous.targetDeg) + 1e-9 + (retargeted ? 360 : 0),
          );
          expect((records[i]?.timeMs ?? 0) - segmentStart).toBeLessThanOrEqual(MAX_FLIP_MS + MAX_STEP_MS);
        } else {
          segmentStart = -1;
        }
      }
    }
    expect(flips).toBeGreaterThan(0);
  });

  it('has no jerk spike: the change of speed in one frame stays under half of the flip', () => {
    for (const id of ids) {
      const series = seriesOf(records, id);
      let flip = 0;
      for (let i = 2; i < series.length; i += 1) {
        const a = series[i - 2] as TrackedName;
        const b = series[i - 1] as TrackedName;
        const c = series[i] as TrackedName;
        if (c.targetDeg !== b.targetDeg) flip = Math.abs(c.targetDeg - b.shownDeg);
        if (c.targetDeg !== b.targetDeg || b.targetDeg !== a.targetDeg) continue;
        expect(Math.abs(c.shownDeg - 2 * b.shownDeg + a.shownDeg)).toBeLessThanOrEqual(flip * 0.5 + 1e-9);
      }
    }
  });
});

describe('ring names with reduced motion', () => {
  const records = run(jittery, true);
  it('never ease: the drawn offset is the target on every frame', () => {
    for (const record of records) {
      for (const name of record.names) expect(name.shownDeg).toBe(name.targetDeg);
      expect(record.easing).toBe(false);
    }
  });
});

describe('stepNameMotion', () => {
  it('starts a flip from where the name is drawn, not from where it was meant to be', () => {
    const first = stepNameMotion(restingMotion(0), 60, FRAME_MS, false);
    const retarget = stepNameMotion(first, -60, FRAME_MS, false);
    expect(retarget.from).toBe(first.shown);
    expect(retarget.to).toBe(-60);
  });

  it('does not let one stalled frame finish the ease', () => {
    const after = stepNameMotion(restingMotion(0), 90, 5_000, false);
    expect(after.elapsedMs).toBe(MAX_STEP_MS);
    expect(after.shown).not.toBe(90);
  });

  it('finishes exactly on the target after the ease time', () => {
    let motion = stepNameMotion(restingMotion(0), 90, 0, false);
    for (let elapsed = 0; elapsed <= NAME_EASE_MS + MAX_STEP_MS; elapsed += MAX_STEP_MS) {
      motion = stepNameMotion(motion, 90, MAX_STEP_MS, false);
    }
    expect(motion.shown).toBe(90);
  });

  it('ignores a negative frame time', () => {
    const after = stepNameMotion(restingMotion(0), 30, -40, false);
    expect(after.elapsedMs).toBe(0);
  });
});
