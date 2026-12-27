import { describe, expect, it } from 'vitest';
import { rovingTabIndex, rovingTarget } from './roving';

describe('rovingTarget', () => {
  const horizontal = { orientation: 'horizontal' } as const;

  it('moves with the arrow keys of its orientation and wraps at both ends', () => {
    expect(rovingTarget('ArrowRight', 0, 4, horizontal)).toBe(1);
    expect(rovingTarget('ArrowRight', 3, 4, horizontal)).toBe(0);
    expect(rovingTarget('ArrowLeft', 0, 4, horizontal)).toBe(3);
  });

  it('ignores the keys of the other orientation', () => {
    expect(rovingTarget('ArrowDown', 1, 4, horizontal)).toBeNull();
    expect(rovingTarget('ArrowRight', 1, 4, { orientation: 'vertical' })).toBeNull();
    expect(rovingTarget('ArrowDown', 1, 4, { orientation: 'vertical' })).toBe(2);
    expect(rovingTarget('ArrowDown', 1, 4, { orientation: 'both' })).toBe(2);
    expect(rovingTarget('ArrowRight', 1, 4, { orientation: 'both' })).toBe(2);
  });

  it('jumps to the ends with Home and End', () => {
    expect(rovingTarget('Home', 2, 5, horizontal)).toBe(0);
    expect(rovingTarget('End', 2, 5, horizontal)).toBe(4);
  });

  it('can stop at the ends instead of wrapping', () => {
    expect(rovingTarget('ArrowRight', 3, 4, { orientation: 'horizontal', wrap: false })).toBe(3);
    expect(rovingTarget('ArrowLeft', 0, 4, { orientation: 'horizontal', wrap: false })).toBe(0);
  });

  it('starts at the first or last item when nothing is focused yet', () => {
    expect(rovingTarget('ArrowDown', -1, 3, { orientation: 'vertical' })).toBe(0);
    expect(rovingTarget('ArrowUp', -1, 3, { orientation: 'vertical' })).toBe(2);
  });

  it('does nothing for other keys or an empty widget', () => {
    expect(rovingTarget('a', 0, 3, horizontal)).toBeNull();
    expect(rovingTarget('ArrowRight', 0, 0, horizontal)).toBeNull();
    expect(rovingTarget('Home', 0, 0, horizontal)).toBeNull();
  });
});

describe('rovingTabIndex', () => {
  it('gives the tab stop to exactly one item', () => {
    expect([0, 1, 2].map((index) => rovingTabIndex(index, 1))).toEqual([-1, 0, -1]);
  });
});
