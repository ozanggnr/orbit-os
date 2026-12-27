import { describe, expect, it } from 'vitest';
import { FRAME_RATE_TIERS, selectTier } from './tiers';

describe('FRAME_RATE_TIERS', () => {
  it('matches the frame-rate tiers in the project plan §1.7', () => {
    expect(FRAME_RATE_TIERS).toEqual({
      interacting: 60,
      resting: 20,
      hidden: 0,
      static: 0,
    });
  });
});

describe('selectTier', () => {
  it('selects interacting while the user is interacting and the window is visible', () => {
    expect(selectTier({ visible: true, reducedMotion: false, interacting: true })).toBe('interacting');
  });

  it('selects resting drift when visible and idle', () => {
    expect(selectTier({ visible: true, reducedMotion: false, interacting: false })).toBe('resting');
  });

  it('stops the ticker when hidden or occluded, even while interacting', () => {
    expect(selectTier({ visible: false, reducedMotion: false, interacting: true })).toBe('hidden');
    expect(selectTier({ visible: false, reducedMotion: false, interacting: false })).toBe('hidden');
  });

  it('stops the ticker under reduced motion, even while visible and interacting', () => {
    expect(selectTier({ visible: true, reducedMotion: true, interacting: true })).toBe('static');
  });

  it('gives reduced motion priority over hidden', () => {
    expect(selectTier({ visible: false, reducedMotion: true, interacting: false })).toBe('static');
  });
});
