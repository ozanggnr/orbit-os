// The rows of Orbit's own right-click menu (UI-9a). Pure: it turns what is known about the planet under the
// pointer, or about empty space, into menu rows that call existing actions. No new data, nothing is copied.
import type { PlanetAction } from '../../ipc/generated';
import type { MenuItem } from '../../ui/primitives';

export interface PlanetMenuInput {
  readonly actions: readonly PlanetAction[];
  readonly isApp: boolean;
  readonly isPinned: boolean;
  readonly isFavorite: boolean;
  readonly canToggleFavorite: boolean;
  readonly onRun: (actionId: string) => void;
  readonly onEdit: () => void;
  readonly onPinToggle: () => void;
  readonly onFavoriteToggle: () => void;
  /** Takes the planet out of the orbit. The program or file itself is untouched. */
  readonly onRemove: () => void;
}

export interface EmptyMenuInput {
  readonly onAddApp: () => void;
  readonly onSettings: () => void;
}

/** Open (and the other actions of the planet), Edit, favorite, Pin or Unpin, then Remove from Orbit. */
export function planetMenuItems(input: PlanetMenuInput): MenuItem[] {
  const items: MenuItem[] = input.actions.map(({ id, title }) => ({
    id,
    label: title,
    onSelect: () => input.onRun(id),
  }));
  if (input.isApp) items.push({ id: '__edit', label: 'Edit', onSelect: input.onEdit });
  if (input.canToggleFavorite) {
    items.push({
      id: input.isFavorite ? '__unfavorite' : '__favorite',
      label: input.isFavorite ? 'Remove from favorites' : 'Add to favorites',
      onSelect: input.onFavoriteToggle,
    });
  }
  items.push({
    id: input.isPinned ? '__unpin' : '__pin',
    label: input.isPinned ? 'Unpin' : 'Pin here',
    onSelect: input.onPinToggle,
  });
  items.push({ id: '__remove', label: 'Remove from Orbit', danger: true, onSelect: input.onRemove });
  return items;
}

/** The menu of empty orbit space. */
export function emptyMenuItems(input: EmptyMenuInput): MenuItem[] {
  return [
    { id: '__add-app', label: 'Add app', onSelect: input.onAddApp },
    { id: '__settings', label: 'Settings', onSelect: input.onSettings },
  ];
}
