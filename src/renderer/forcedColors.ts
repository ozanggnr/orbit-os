// Forced colors (Windows high contrast) for the canvas. The browser repaints the DOM with system colors by itself,
// but a WebGL canvas keeps whatever it was drawn with, so the orbit is drawn from the system colors instead.
// The palette is built from a resolver (keyword -> CSS color) so the mapping is pure and testable; the one
// DOM-dependent part is `resolveFromDocument`, which reads the keywords through a probe element.
import { parseColor } from './palette';
import type { RenderColor, RenderPalette } from './palette';

export type SystemColorKeyword =
  | 'Canvas'
  | 'CanvasText'
  | 'ButtonFace'
  | 'ButtonText'
  | 'Highlight'
  | 'HighlightText'
  | 'GrayText';

export type SystemColorResolver = (keyword: SystemColorKeyword) => string;

const FORCED_COLORS_QUERY = '(forced-colors: active)';
/** Changes that can move the system colors without toggling forced colors itself (a different contrast theme). */
const CHANGE_QUERIES: readonly string[] = [FORCED_COLORS_QUERY, '(prefers-color-scheme: dark)', '(prefers-contrast: more)'];

export function forcedColorsActive(win: Pick<Window, 'matchMedia'>): boolean {
  return win.matchMedia(FORCED_COLORS_QUERY).matches;
}

/**
 * The orbit palette in system colors. Hue carries no meaning here: orbits are told apart by their names and
 * positions (the DOM mirror and the ring names say the same thing in text), urgency by a Highlight ring.
 * `flat` makes the background layer a plain Canvas fill instead of the galaxy.
 */
export function forcedPalette(resolve: SystemColorResolver): RenderPalette {
  const color = (keyword: SystemColorKeyword): RenderColor => parseColor(resolve(keyword));
  const canvas = color('Canvas');
  const text = color('CanvasText');
  const buttonFace = color('ButtonFace');
  const buttonText = color('ButtonText');
  const highlight = color('Highlight');
  const gray = color('GrayText');
  return {
    flat: true,
    canvas,
    surface: canvas,
    textMuted: gray,
    ring: text,
    planetBody: buttonFace,
    planetBodyHover: buttonFace,
    planetBorder: buttonText,
    planetIcon: buttonText,
    domainEng: text,
    domainTime: text,
    domainTool: text,
    orbitFavorites: text,
    orbitFrequent: text,
    orbitDay: text,
    orbitNow: text,
    orbitProjects: text,
    orbitFavoritesText: text,
    orbitFrequentText: text,
    orbitDayText: text,
    orbitNowText: text,
    orbitProjectsText: text,
    domainTimeText: text,
    focus: highlight,
    urgent: highlight,
    warning: highlight,
    accent: highlight,
    hubCore: canvas,
    hubGlow: canvas,
    hubHighlight: buttonText,
    emptyRing: gray,
  };
}

/** Reads system color keywords through a hidden element, as the browser resolves them right now. */
export function resolveFromDocument(doc: Document): SystemColorResolver {
  return (keyword) => {
    const probe = doc.createElement('span');
    probe.style.color = keyword;
    probe.style.position = 'absolute';
    probe.style.visibility = 'hidden';
    doc.body.appendChild(probe);
    const resolved = doc.defaultView?.getComputedStyle(probe).color ?? '';
    probe.remove();
    return resolved;
  };
}

/** Calls `onChange` when forced colors, or the system colors under it, may have changed. Returns the unsubscribe. */
export function watchForcedColors(win: Pick<Window, 'matchMedia'>, onChange: () => void): () => void {
  const lists = CHANGE_QUERIES.map((query) => win.matchMedia(query));
  for (const list of lists) list.addEventListener('change', onChange);
  return () => {
    for (const list of lists) list.removeEventListener('change', onChange);
  };
}
