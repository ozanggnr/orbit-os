import { describe, expect, it } from 'vitest';
import { hotkeyFrom } from './hotkey';
import type { KeyPress } from './hotkey';

function press(code: string, modifiers: Partial<KeyPress> = {}): KeyPress {
  return { code, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...modifiers };
}

describe('hotkeyFrom', () => {
  it.each([
    [press('Space', { ctrlKey: true, altKey: true }), 'Ctrl+Alt+Space'],
    [press('KeyK', { shiftKey: true, ctrlKey: true }), 'Ctrl+Shift+K'],
    [press('Digit1', { metaKey: true, altKey: true }), 'Alt+Super+1'],
    [press('F24', { ctrlKey: true, altKey: true }), 'Ctrl+Alt+F24'],
  ])('spells %j as %s', (input, expected) => {
    expect(hotkeyFrom(input)).toBe(expected);
  });

  it.each([
    press('KeyK', { ctrlKey: true }),
    press('ControlLeft', { ctrlKey: true, altKey: true }),
    press('Escape', { ctrlKey: true, altKey: true, shiftKey: true }),
    press('Tab', { ctrlKey: true, altKey: true }),
    press('F25', { ctrlKey: true, altKey: true }),
  ])('refuses %j', (input) => {
    expect(hotkeyFrom(input)).toBeNull();
  });
});
