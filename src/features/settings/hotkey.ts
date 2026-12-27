// Turns a key press into the hotkey spelling that Rust accepts (src-tauri/src/store/settings.rs).
// Rust validates again; this only keeps hopeless combinations out of the field.

/** Cannot be changed: it must work when everything else is broken. */
export const SAFE_MODE_HOTKEY = 'Ctrl+Alt+Shift+Esc';

const MIN_MODIFIERS = 2;
const NAMED_KEYS: ReadonlySet<string> = new Set(['Space', 'Enter', 'Home', 'End', 'Insert']);

export interface KeyPress {
  /** Physical key, so the result does not depend on the keyboard layout or on Shift. */
  readonly code: string;
  readonly ctrlKey: boolean;
  readonly altKey: boolean;
  readonly shiftKey: boolean;
  readonly metaKey: boolean;
}

function keyName(code: string): string | null {
  const character = /^(?:Key([A-Z])|Digit([0-9]))$/.exec(code);
  if (character !== null) return character[1] ?? character[2] ?? null;
  return NAMED_KEYS.has(code) || /^F([1-9]|1[0-9]|2[0-4])$/.test(code) ? code : null;
}

/** Null while only modifiers are held, and for combinations that cannot be a global hotkey. */
export function hotkeyFrom(press: KeyPress): string | null {
  const key = keyName(press.code);
  const modifiers = [
    press.ctrlKey ? 'Ctrl' : null,
    press.altKey ? 'Alt' : null,
    press.shiftKey ? 'Shift' : null,
    press.metaKey ? 'Super' : null,
  ].filter((modifier) => modifier !== null);
  return key === null || modifiers.length < MIN_MODIFIERS ? null : [...modifiers, key].join('+');
}
