// How long a toast stays (WCAG 2.2.1 Timing Adjustable, 3.3.1). Pure rules plus a tiny input-modality tracker.

export type ToastTimingTone = 'neutral' | 'success' | 'warning' | 'danger';

/** A toast stays long enough to read. */
export const TOAST_DISMISS_MS = 6000;

/**
 * Milliseconds until a toast dismisses itself, or null when it stays until dismissed.
 * Errors stay (people most need time to read them). Keyboard users also keep every toast: reaching the dismiss
 * button takes several key presses, and a pointer pause (hover) is not available to them.
 */
export function toastLifetimeMs(tone: ToastTimingTone, keyboardUser: boolean): number | null {
  if (tone === 'danger' || keyboardUser) return null;
  return TOAST_DISMISS_MS;
}

let keyboardModality = false;
let tracking = false;

/** True when the last input was a key press (not a pointer). */
export function isKeyboardModality(): boolean {
  return keyboardModality;
}

/** Test seam and reset: sets the modality without events. */
export function setKeyboardModality(value: boolean): void {
  keyboardModality = value;
}

/** Starts following the last input device on `target`. Idempotent. */
export function trackInputModality(target: Pick<Window, 'addEventListener'>): void {
  if (tracking) return;
  tracking = true;
  target.addEventListener('keydown', () => {
    keyboardModality = true;
  }, true);
  target.addEventListener('pointerdown', () => {
    keyboardModality = false;
  }, true);
}
