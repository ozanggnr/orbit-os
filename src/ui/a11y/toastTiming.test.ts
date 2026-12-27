import { describe, expect, it } from 'vitest';
import { TOAST_DISMISS_MS, isKeyboardModality, setKeyboardModality, toastLifetimeMs, trackInputModality } from './toastTiming';

describe('toastLifetimeMs', () => {
  it('dismisses pointer users quiet notices after the reading time', () => {
    expect(toastLifetimeMs('neutral', false)).toBe(TOAST_DISMISS_MS);
    expect(toastLifetimeMs('success', false)).toBe(TOAST_DISMISS_MS);
    expect(toastLifetimeMs('warning', false)).toBe(TOAST_DISMISS_MS);
  });

  it('keeps errors until they are dismissed', () => {
    expect(toastLifetimeMs('danger', false)).toBeNull();
  });

  it('keeps every notice for keyboard users', () => {
    for (const tone of ['neutral', 'success', 'warning', 'danger'] as const) {
      expect(toastLifetimeMs(tone, true)).toBeNull();
    }
  });
});

describe('input modality', () => {
  it('follows the last device and only registers its listeners once', () => {
    const handlers = new Map<string, () => void>();
    let registrations = 0;
    const target = {
      addEventListener: (type: string, handler: EventListenerOrEventListenerObject) => {
        registrations += 1;
        handlers.set(type, handler as () => void);
      },
    } as Pick<Window, 'addEventListener'>;
    setKeyboardModality(false);
    trackInputModality(target);
    trackInputModality(target);
    expect(registrations).toBe(2);
    handlers.get('keydown')?.();
    expect(isKeyboardModality()).toBe(true);
    handlers.get('pointerdown')?.();
    expect(isKeyboardModality()).toBe(false);
  });
});
