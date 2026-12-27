// Right-click / keyboard context menu for a dock app group (Keep/Unkeep, Open, Close windows).
import { useEffect, useRef } from 'react';
import type { KeyboardEvent, ReactElement } from 'react';
import type { DockAppGroup } from '../../ipc/generated';
import { ExternalLink, Pin, PinOff, X } from '../../ui/icons';
import { moveToolbarIndex } from './dockMath';
import styles from './Dock.module.css';

const ITEMS = '[role="menuitem"]';

interface DockContextMenuProps {
  readonly group: DockAppGroup;
  readonly leftPx: number;
  readonly onOpen: () => void;
  readonly onTogglePin: () => void;
  readonly onCloseApp: () => void;
}

export function DockContextMenu({
  group,
  leftPx,
  onOpen,
  onTogglePin,
  onCloseApp,
}: DockContextMenuProps): ReactElement {
  const ref = useRef<HTMLDivElement>(null);
  // The menu takes focus when it opens, so the keyboard can use it at once (Esc is handled by the dock).
  useEffect(() => {
    ref.current?.querySelector<HTMLElement>(ITEMS)?.focus();
  }, []);
  // Arrow keys, Home and End move between items; Tab stays inside the menu.
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    const items = [...(ref.current?.querySelectorAll<HTMLElement>(ITEMS) ?? [])];
    const at = items.findIndex((item) => item === document.activeElement);
    let next: number | null = null;
    if (event.key === 'ArrowDown') next = moveToolbarIndex(at, 1, items.length);
    else if (event.key === 'ArrowUp') next = moveToolbarIndex(at, -1, items.length);
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = items.length - 1;
    else if (event.key === 'Tab') next = moveToolbarIndex(at, event.shiftKey ? -1 : 1, items.length);
    if (next === null) return;
    event.preventDefault();
    items[next]?.focus();
  };
  return (
    <div
      ref={ref}
      role="menu"
      onKeyDown={onKeyDown}
      aria-label={`${group.label} actions`}
      data-testid="dock-context-menu"
      className={styles['contextMenu']}
      style={{ left: `${leftPx}px`, transform: 'translateX(-50%)' }}
    >
      <div className={styles['popoverHeader']}>
        <span className={styles['popoverTitle']} title={group.label}>
          {group.label}
        </span>
      </div>
      {group.planetId ? (
        <button type="button" role="menuitem" tabIndex={-1} className={styles['menuItem']} onClick={onOpen}>
          <ExternalLink size={16} aria-hidden="true" />
          <span>Open</span>
        </button>
      ) : null}
      <button type="button" role="menuitem" tabIndex={-1} className={styles['menuItem']} onClick={onTogglePin}>
        {group.pinned ? <PinOff size={16} aria-hidden="true" /> : <Pin size={16} aria-hidden="true" />}
        <span>{group.pinned ? 'Unkeep from dock' : 'Keep in dock'}</span>
      </button>
      {group.running ? (
        <button
          type="button"
          role="menuitem"
          tabIndex={-1}
          data-tone="danger"
          className={styles['menuItem']}
          onClick={onCloseApp}
        >
          <X size={16} aria-hidden="true" />
          <span>{group.windows.length > 1 ? `Close all (${group.windows.length})` : 'Close window'}</span>
        </button>
      ) : null}
    </div>
  );
}
