import { useEffect, useRef, useState } from 'react';
import type { ReactElement, RefObject } from 'react';
import { ipc } from '../../ipc/client';
import type { PlanetAction } from '../../ipc/generated';
import type { PlanetDisplay } from '../../ipc/mapping';
import { Menu } from '../../ui/primitives';
import type { MenuCloseReason, MenuItem } from '../../ui/primitives';
import styles from './OrbitView.module.css';

export interface OrbitActionMenuProps {
  readonly x: number;
  readonly y: number;
  readonly anchorRef: RefObject<HTMLDivElement | null>;
  readonly planet: PlanetDisplay;
  readonly isPinned: boolean;
  readonly isFavorite?: boolean;
  readonly isDemo: boolean;
  readonly onOpenChange: (open: boolean, reason?: MenuCloseReason) => void;
  readonly onRun: (actionId: string) => void;
  readonly onPinToggle: () => void;
  readonly onFavoriteToggle?: () => void;
  readonly onHide: () => void;
}

function titleCase(id: string): string {
  return id.length === 0 ? id : `${id.charAt(0).toUpperCase()}${id.slice(1)}`;
}

/** The primary action is offered at once; the full list replaces it when Rust answers. */
function usePlanetActions(planet: PlanetDisplay, isDemo: boolean): readonly PlanetAction[] {
  const [listed, setListed] = useState<{ readonly id: string; readonly actions: readonly PlanetAction[] } | null>(null);
  useEffect(() => {
    let active = true;
    if (isDemo) return undefined;
    void ipc.planets.actions(planet.id).then((result) => {
      if (active && result.ok && result.value.length > 0) setListed({ id: planet.id, actions: result.value });
    });
    return () => {
      active = false;
    };
  }, [planet.id, isDemo]);
  if (listed?.id === planet.id) return listed.actions;
  return [{ id: planet.primaryAction, title: titleCase(planet.primaryAction) }];
}

export function OrbitActionMenu(props: OrbitActionMenuProps): ReactElement {
  const { x, y, anchorRef, planet, isPinned, isFavorite, isDemo, onOpenChange, onRun, onPinToggle, onFavoriteToggle, onHide } = props;
  const actions = usePlanetActions(planet, isDemo);
  const outsideDismissRef = useRef(false);

  const items: MenuItem[] = [
    ...actions.map(({ id, title }) => ({ id, label: title, onSelect: () => onRun(id) })),
    ...(planet.providerId === 'apps' && onFavoriteToggle !== undefined
      ? [
          {
            id: isFavorite ? '__unfavorite' : '__favorite',
            label: isFavorite ? 'Remove from favorites' : 'Add to favorites',
            onSelect: onFavoriteToggle,
          },
        ]
      : []),
    {
      id: isPinned ? '__unpin' : '__pin',
      label: isPinned ? 'Unpin' : 'Pin here',
      onSelect: onPinToggle,
    },
    {
      id: '__hide',
      label: 'Hide',
      danger: true,
      onSelect: onHide,
    },
  ];

  return (
    <div ref={anchorRef} className={styles['menuAnchor']} style={{ left: x, top: y }}>
      <Menu
        trigger="Actions"
        ariaLabel={`Actions for ${planet.title}`}
        open
        hideTrigger
        onOutsideDismiss={() => {
          outsideDismissRef.current = true;
        }}
        onOpenChange={(open) => {
          const reason: MenuCloseReason = outsideDismissRef.current ? 'outside' : 'escape';
          outsideDismissRef.current = false;
          onOpenChange(open, reason);
        }}
        items={items}
      />
    </div>
  );
}
