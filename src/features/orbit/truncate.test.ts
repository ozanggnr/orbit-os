import { describe, expect, it } from 'vitest';
import { middleEllipsis } from './truncate';

describe('middleEllipsis', () => {
  it('returns a string that already fits unchanged', () => {
    expect(middleEllipsis('main', 14)).toBe('main');
    expect(middleEllipsis('exactly-14-chrs', 15)).toBe('exactly-14-chrs');
  });

  it('keeps the start and the end of a long branch name and never exceeds the limit', () => {
    const shortened = middleEllipsis('feature/ui6-text-fit-and-center', 14);
    expect(Array.from(shortened)).toHaveLength(14);
    expect(shortened.startsWith('feature/')).toBe(true);
    expect(shortened.endsWith('nter')).toBe(true);
    expect(shortened).toContain('\u2026');
  });

  it('does not split a surrogate pair', () => {
    const shortened = middleEllipsis('\u{1F680}'.repeat(20), 8);
    expect(Array.from(shortened)).toHaveLength(8);
    expect(shortened).not.toMatch(/[\uD800-\uDBFF](?![\uDC00-\uDFFF])/);
  });

  it('falls back to a plain cut when there is no room for an ellipsis', () => {
    expect(middleEllipsis('abcdef', 2)).toBe('ab');
    expect(middleEllipsis('abcdef', 0)).toBe('');
  });
});
