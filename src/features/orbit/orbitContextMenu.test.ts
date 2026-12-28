import { describe, expect, it, vi } from 'vitest';
import { emptyMenuItems, planetMenuItems } from './orbitContextMenu';
import type { PlanetMenuInput } from './orbitContextMenu';

function input(overrides: Partial<PlanetMenuInput> = {}): PlanetMenuInput {
  return {
    actions: [{ id: 'launch', title: 'Launch' }],
    isApp: true,
    isPinned: false,
    isFavorite: false,
    canToggleFavorite: true,
    onRun: vi.fn(),
    onEdit: vi.fn(),
    onPinToggle: vi.fn(),
    onFavoriteToggle: vi.fn(),
    onRemove: vi.fn(),
    ...overrides,
  };
}

describe('planetMenuItems', () => {
  it('offers open, edit, favorite, pin and remove for an app, in that order', () => {
    const items = planetMenuItems(input());
    expect(items.map((item) => item.label)).toEqual([
      'Launch',
      'Edit',
      'Add to favorites',
      'Pin here',
      'Remove from Orbit',
    ]);
    expect(items.at(-1)?.danger).toBe(true);
  });

  it('offers unpin and unfavorite when they apply, and no edit for a planet that is not an app', () => {
    const items = planetMenuItems(input({ isApp: false, isPinned: true, isFavorite: true }));
    expect(items.map((item) => item.label)).toEqual(['Launch', 'Remove from favorites', 'Unpin', 'Remove from Orbit']);
  });

  it('leaves the favorite row out where favorites do not exist', () => {
    const labels = planetMenuItems(input({ canToggleFavorite: false })).map((item) => item.label);
    expect(labels).not.toContain('Add to favorites');
  });

  it('routes each row to its own existing action', () => {
    const handlers = input();
    const items = planetMenuItems(handlers);
    const choose = (id: string): void => items.find((item) => item.id === id)?.onSelect();
    choose('launch');
    choose('__edit');
    choose('__favorite');
    choose('__pin');
    choose('__remove');
    expect(handlers.onRun).toHaveBeenCalledWith('launch');
    expect(handlers.onEdit).toHaveBeenCalledOnce();
    expect(handlers.onFavoriteToggle).toHaveBeenCalledOnce();
    expect(handlers.onPinToggle).toHaveBeenCalledOnce();
    expect(handlers.onRemove).toHaveBeenCalledOnce();
  });
});

describe('emptyMenuItems', () => {
  it('offers Add app and Settings and routes them', () => {
    const onAddApp = vi.fn();
    const onSettings = vi.fn();
    const items = emptyMenuItems({ onAddApp, onSettings });
    expect(items.map((item) => item.label)).toEqual(['Add app', 'Settings']);
    items[0]?.onSelect();
    items[1]?.onSelect();
    expect(onAddApp).toHaveBeenCalledOnce();
    expect(onSettings).toHaveBeenCalledOnce();
  });
});
