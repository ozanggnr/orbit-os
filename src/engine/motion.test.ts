import { describe, expect, it } from 'vitest';
import { DURATIONS_MS, EASINGS, SPRING_PRESETS, cubicBezier, progressForElapsed, springStep } from './motion';

describe('DURATIONS_MS', () => {
  it('matches the motion tokens in the project plan §1.6 and ADR-0028', () => {
    expect(DURATIONS_MS).toEqual({ instant: 80, fast: 120, lyric: 160, base: 200, slow: 320 });
  });
});

describe('cubicBezier', () => {
  it('is the identity for the linear control points', () => {
    const linear = cubicBezier(0, 0, 1, 1);
    for (const t of [0.1, 0.25, 0.5, 0.7, 0.9]) {
      expect(linear(t)).toBeCloseTo(t, 3);
    }
  });

  it('hits both endpoints exactly and clamps outside [0, 1]', () => {
    const curve = EASINGS.standard;
    expect(curve(0)).toBe(0);
    expect(curve(1)).toBe(1);
    expect(curve(-0.5)).toBe(0);
    expect(curve(1.5)).toBe(1);
  });
});

describe('EASINGS', () => {
  it('decelerate eases out (ahead of linear at the midpoint)', () => {
    expect(EASINGS.decelerate(0.5)).toBeGreaterThan(0.5);
  });

  it('accelerate eases in (behind linear at the midpoint)', () => {
    expect(EASINGS.accelerate(0.5)).toBeLessThan(0.5);
  });

  it('linear is the identity', () => {
    expect(EASINGS.linear(0.37)).toBe(0.37);
  });
});

describe('springStep', () => {
  it('converges to the target and settles', () => {
    let state = { position: 0, velocity: 0 };
    for (let i = 0; i < 600; i += 1) {
      state = springStep(state, 1, 1 / 60, SPRING_PRESETS.gentle);
    }
    expect(state.position).toBeCloseTo(1, 3);
    expect(Math.abs(state.velocity)).toBeLessThan(1e-3);
  });

  it('clamps oversized steps the same way as the maximum dt', () => {
    const start = { position: 0, velocity: 0 };
    expect(springStep(start, 1, 10, SPRING_PRESETS.snappy)).toEqual(
      springStep(start, 1, 0.1, SPRING_PRESETS.snappy),
    );
  });

  it('stays bounded and settles at the maximum dt for every preset', () => {
    for (const config of Object.values(SPRING_PRESETS)) {
      let state = { position: 0, velocity: 0 };
      for (let i = 0; i < 600; i += 1) {
        state = springStep(state, 1, 0.1, config);
        expect(Math.abs(state.position)).toBeLessThan(10);
      }
      expect(state.position).toBeCloseTo(1, 2);
    }
  });

  it('leaves the state unchanged for a zero step', () => {
    const start = { position: 0.4, velocity: 0.2 };
    expect(springStep(start, 1, 0, SPRING_PRESETS.gentle)).toEqual(start);
  });

  it('has positive stiffness and damping in every preset', () => {
    for (const preset of Object.values(SPRING_PRESETS)) {
      expect(preset.stiffness).toBeGreaterThan(0);
      expect(preset.damping).toBeGreaterThan(0);
    }
  });
});

describe('progressForElapsed', () => {
  it('is zero at start, one at the token duration, and clamped outside', () => {
    expect(progressForElapsed(0, 'base')).toBe(0);
    expect(progressForElapsed(200, 'base')).toBe(1);
    expect(progressForElapsed(-5, 'base')).toBe(0);
    expect(progressForElapsed(1000, 'base')).toBe(1);
  });

  it('applies the chosen easing in between', () => {
    const mid = progressForElapsed(100, 'base', EASINGS.linear);
    expect(mid).toBeCloseTo(0.5, 10);
    expect(progressForElapsed(100, 'base')).toBeGreaterThan(0.5);
  });
});
