import { describe, expect, it } from 'vitest';
import { buildScene } from './scene';
import { createEngineState, step } from './orbit';
import { makeOrbits, makePlanets, makeViewport } from './fixtures';

const PLANET_COUNT = 200;
const SAMPLES = 301;
/** Target from the M2 exit criteria. Printed, not asserted: wall-clock medians vary under load. */
const TARGET_MEDIAN_MS = 1;

function median(values: readonly number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.floor(sorted.length / 2)] ?? Number.NaN;
}

describe('engine benchmark', () => {
  it('reports step plus buildScene timing for 200 planets', () => {
    const orbits = makeOrbits();
    const viewport = makeViewport({ width: 1920, height: 1080 });
    let state = createEngineState({ orbits, planets: makePlanets(PLANET_COUNT), viewport });
    const timings: number[] = [];

    for (let i = 0; i < SAMPLES; i += 1) {
      const start = performance.now();
      state = step(state, 1 / 60);
      buildScene(state, viewport, { focusedId: null });
      timings.push(performance.now() - start);
    }

    const medianMs = median(timings.slice(1));
    const verdict = medianMs < TARGET_MEDIAN_MS ? 'within target' : 'ABOVE target (soft)';
    process.stdout.write(
      `[bench] step+buildScene, ${PLANET_COUNT} planets: median ${medianMs.toFixed(4)} ms, target < ${TARGET_MEDIAN_MS} ms: ${verdict}\n`,
    );
    expect(Number.isFinite(medianMs)).toBe(true);
  });
});
