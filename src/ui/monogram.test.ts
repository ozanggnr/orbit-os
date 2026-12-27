import { describe, expect, it } from 'vitest';
import { ORBIT_TINTS } from './tokens/colors';
import { appMonogram } from './monogram';

describe('appMonogram', () => {
  it('uses the first two word initials for multi-word labels', () => {
    expect(appMonogram('VS Code').letters).toBe('VC');
    expect(appMonogram('Orbit OS').letters).toBe('OO');
    expect(appMonogram('Task Manager Pro').letters).toBe('TM');
  });

  it('uses up to two characters for single-word labels', () => {
    expect(appMonogram('Terminal').letters).toBe('TE');
    expect(appMonogram('X').letters).toBe('X');
  });

  it('handles punctuation, whitespace, and empty strings safely', () => {
    expect(appMonogram('  --  ').letters).toBe('-');
    expect(appMonogram('').letters).toBe('?');
    expect(appMonogram('  notes.exe ').letters).toBe('NE');
  });

  it('maps labels deterministically into the five orbit tint tones', () => {
    const first = appMonogram('Terminal');
    const second = appMonogram('terminal');
    expect(first.tone).toBe(second.tone);
    expect(ORBIT_TINTS).toContain(first.tone);
    // Distinct names spread across tones so neighboring apps are visually distinguishable.
    const tones = new Set(['VS Code', 'Terminal', 'Browser', 'Notepad', 'Calendar', 'Notes'].map((n) => appMonogram(n).tone));
    expect(tones.size).toBeGreaterThanOrEqual(3);
  });
});
