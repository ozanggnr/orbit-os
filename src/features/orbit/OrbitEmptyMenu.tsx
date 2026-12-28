import { useRef } from 'react';
import type { ReactElement, RefObject } from 'react';
import { Menu } from '../../ui/primitives';
import type { MenuCloseReason } from '../../ui/primitives';
import { emptyMenuItems } from './orbitContextMenu';
import styles from './OrbitView.module.css';

export interface OrbitEmptyMenuProps {
  readonly x: number;
  readonly y: number;
  readonly anchorRef: RefObject<HTMLDivElement | null>;
  readonly onOpenChange: (open: boolean, reason?: MenuCloseReason) => void;
  readonly onAddApp: () => void;
  readonly onSettings: () => void;
}

/** The right-click menu of empty orbit space. Esc closes it and focus goes back to the orbit. */
export function OrbitEmptyMenu({ x, y, anchorRef, onOpenChange, onAddApp, onSettings }: OrbitEmptyMenuProps): ReactElement {
  const outsideDismissRef = useRef(false);
  return (
    <div ref={anchorRef} className={styles['menuAnchor']} style={{ left: x, top: y }}>
      <Menu
        trigger="Orbit"
        ariaLabel="Orbit"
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
        items={emptyMenuItems({ onAddApp, onSettings })}
      />
    </div>
  );
}
