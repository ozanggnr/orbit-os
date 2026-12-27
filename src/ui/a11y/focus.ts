// Focus helpers shared by Dialog and Menu.
const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function focusableWithin(container: HTMLElement): HTMLElement[] {
  return [...container.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
    (element) =>
      element.tabIndex >= 0 &&
      !(element instanceof HTMLInputElement && element.type === 'hidden') &&
      !element.hasAttribute('hidden') &&
      element.getAttribute('aria-hidden') !== 'true',
  );
}

/** Keeps Tab and Shift+Tab inside `container`. Returns true when it handled the event. */
export function trapTab(event: KeyboardEvent | React.KeyboardEvent, container: HTMLElement): boolean {
  if (event.key !== 'Tab') return false;
  const items = focusableWithin(container);
  const first = items[0];
  const last = items.at(-1);
  if (!first || !last) {
    event.preventDefault();
    container.focus();
    return true;
  }
  const active = document.activeElement;
  if (event.shiftKey && (active === first || !container.contains(active))) {
    event.preventDefault();
    last.focus();
    return true;
  }
  if (!event.shiftKey && (active === last || !container.contains(active))) {
    event.preventDefault();
    first.focus();
    return true;
  }
  return false;
}

/** Moves focus into `container` (first focusable, else the container itself). Returns the element to restore later. */
export function enterFocus(container: HTMLElement): HTMLElement | null {
  const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  (focusableWithin(container)[0] ?? container).focus();
  return previous;
}

/** Restores focus if the element is still in the document. */
export function restoreFocus(element: HTMLElement | null): void {
  if (element?.isConnected) element.focus();
}
