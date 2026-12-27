// Text for the screen-reader mirror of the orbit: option labels and live-region announcements. Pure.

export type MirrorUrgency = 'none' | 'soon' | 'now';

/** What the mirror needs of a planet: display data only, no layout. */
export interface MirrorPlanet {
  readonly id: string;
  readonly title: string;
  readonly subtitle: string | null;
  readonly badge: string | number | null;
  readonly urgency: MirrorUrgency;
}

/** Beyond this many changes in one group the announcement gives a count instead of every title. */
export const MAX_NAMED_CHANGES = 3;

const URGENCY_TEXT: Readonly<Record<MirrorUrgency, string>> = { none: '', soon: 'due soon', now: 'urgent' };

function hasBadge(badge: string | number | null): badge is string | number {
  return badge !== null && badge !== '' && badge !== 0;
}

/** "Title, subtitle, badge 3, urgent": only the parts that exist. */
export function planetLabel(planet: MirrorPlanet): string {
  const parts = [
    planet.title,
    planet.subtitle ?? '',
    hasBadge(planet.badge) ? `badge ${planet.badge}` : '',
    URGENCY_TEXT[planet.urgency],
  ];
  return parts.filter((part) => part !== '').join(', ');
}

function listChange(planets: readonly MirrorPlanet[], verb: string): string {
  if (planets.length === 0) return '';
  if (planets.length > MAX_NAMED_CHANGES) return `${planets.length} planets ${verb}.`;
  return `${planets.map((planet) => planet.title).join(', ')} ${verb}.`;
}

function updateText(before: MirrorPlanet, after: MirrorPlanet): string[] {
  const messages: string[] = [];
  if (before.urgency !== after.urgency && after.urgency === 'now') messages.push(`${after.title} is now urgent.`);
  if (before.badge !== after.badge) {
    messages.push(hasBadge(after.badge) ? `${after.title} badge ${after.badge}.` : `${after.title} badge cleared.`);
  }
  return messages;
}

/** Live-region text for a list change. The first list (no previous) is not announced. */
export function describePlanetChanges(
  previous: readonly MirrorPlanet[] | null,
  next: readonly MirrorPlanet[],
): string {
  if (previous === null) return '';
  const before = new Map(previous.map((planet) => [planet.id, planet]));
  const after = new Map(next.map((planet) => [planet.id, planet]));
  const added = next.filter((planet) => !before.has(planet.id));
  const removed = previous.filter((planet) => !after.has(planet.id));
  const updates = next.flatMap((planet) => {
    const old = before.get(planet.id);
    return old === undefined ? [] : updateText(old, planet);
  });
  return [listChange(added, 'added'), listChange(removed, 'removed'), ...updates]
    .filter((text) => text !== '')
    .join(' ');
}
