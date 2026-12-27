// Roving tabindex helper for composite widgets (toolbar, tab list, menu). One item holds the tab stop; the arrow
// keys, Home and End move it. Pure: it only decides where focus goes, the caller moves it.

export type RovingOrientation = 'horizontal' | 'vertical' | 'both';

export interface RovingOptions {
  readonly orientation: RovingOrientation;
  /** Past the last item go to the first (and the other way round). Default true. */
  readonly wrap?: boolean;
}

function stepFor(key: string, orientation: RovingOrientation): 1 | -1 | null {
  const horizontal = orientation !== 'vertical';
  const vertical = orientation !== 'horizontal';
  if (horizontal && key === 'ArrowRight') return 1;
  if (horizontal && key === 'ArrowLeft') return -1;
  if (vertical && key === 'ArrowDown') return 1;
  if (vertical && key === 'ArrowUp') return -1;
  return null;
}

/** The index focus should move to for `key`, or null when the key is not a navigation key of this widget. */
export function rovingTarget(key: string, current: number, total: number, options: RovingOptions): number | null {
  if (total <= 0) return null;
  if (key === 'Home') return 0;
  if (key === 'End') return total - 1;
  const step = stepFor(key, options.orientation);
  if (step === null) return null;
  const from = current < 0 ? (step === 1 ? -1 : total) : current;
  const next = from + step;
  if (options.wrap ?? true) return ((next % total) + total) % total;
  return Math.min(total - 1, Math.max(0, next));
}

/** `tabIndex` for the item at `index`: 0 for the one tab stop, -1 for the rest. */
export function rovingTabIndex(index: number, active: number): 0 | -1 {
  return index === active ? 0 : -1;
}
