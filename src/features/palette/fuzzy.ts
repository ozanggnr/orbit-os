// Pure TS fuzzy scorer for the command palette. No external dependencies.

export interface PaletteItem {
  readonly id: string;
  readonly title: string;
  readonly subtitle: string | null;
  readonly orbitId: string;
  readonly weight: number;
}

const EXACT_BONUS = 100;
const PREFIX_BONUS = 60;
const BOUNDARY_BONUS = 25;
const CONSECUTIVE_BONUS = 15;
const GAP_PENALTY = 1;
const LENGTH_PENALTY = 0.05;

function isBoundary(text: string, index: number): boolean {
  if (index === 0) return true;
  const prev = text.charAt(index - 1);
  if (prev === ' ' || prev === '-' || prev === '_' || prev === '/' || prev === '.' || prev === ':') return true;
  const curr = text.charAt(index);
  return prev === prev.toLowerCase() && curr !== curr.toLowerCase();
}

/** Case-insensitive subsequence match score, or null if `query` does not match `text`. */
export function scoreMatch(query: string, text: string): number | null {
  const needle = query.trim().toLowerCase();
  if (needle.length === 0) return 0;
  const hay = text.toLowerCase();
  if (hay === needle) return EXACT_BONUS + needle.length * CONSECUTIVE_BONUS;

  let score = hay.startsWith(needle) ? PREFIX_BONUS : 0;
  let lastIndex = -1;
  let hayIndex = 0;

  for (let i = 0; i < needle.length; i += 1) {
    const ch = needle.charAt(i);
    const found = hay.indexOf(ch, hayIndex);
    if (found < 0) return null;
    if (found === lastIndex + 1) score += CONSECUTIVE_BONUS;
    else if (lastIndex >= 0) score -= (found - lastIndex - 1) * GAP_PENALTY;
    if (isBoundary(text, found)) score += BOUNDARY_BONUS;
    lastIndex = found;
    hayIndex = found + 1;
  }
  return score - text.length * LENGTH_PENALTY;
}

function bestScore(item: PaletteItem, query: string): number | null {
  const titleScore = scoreMatch(query, item.title);
  const subScore = item.subtitle === null ? null : scoreMatch(query, item.subtitle);
  const orbitScore = scoreMatch(query, item.orbitId);
  const candidates: number[] = [];
  if (titleScore !== null) candidates.push(titleScore);
  if (subScore !== null) candidates.push(subScore * 0.6);
  if (orbitScore !== null) candidates.push(orbitScore * 0.3);
  if (candidates.length === 0) return null;
  return Math.max(...candidates);
}

/** Filters by `orbitFilter` (when set) and ranks matching items by fuzzy score, then weight, then title. */
export function rankPlanets(
  items: readonly PaletteItem[],
  query: string,
  orbitFilter: string | null,
): PaletteItem[] {
  const filtered = orbitFilter === null ? items : items.filter((item) => item.orbitId === orbitFilter);
  const trimmed = query.trim();
  if (trimmed.length === 0) {
    return [...filtered].sort((a, b) => b.weight - a.weight || a.title.localeCompare(b.title));
  }
  const scored: { readonly item: PaletteItem; readonly score: number }[] = [];
  for (const item of filtered) {
    const score = bestScore(item, trimmed);
    if (score !== null) scored.push({ item, score });
  }
  scored.sort(
    (a, b) => b.score - a.score || b.item.weight - a.item.weight || a.item.title.localeCompare(b.item.title),
  );
  return scored.map((entry) => entry.item);
}
