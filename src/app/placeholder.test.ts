import { describe, expect, it } from 'vitest';

describe('test harness', () => {
  it('runs Vitest in the M1 scaffold', () => {
    // Arrange
    const expected = 2;

    // Act
    const actual = 1 + 1;

    // Assert
    expect(actual).toBe(expected);
  });
});
