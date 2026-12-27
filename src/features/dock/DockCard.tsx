// Window-list card popover shown above a running dock app (replaces native DWM thumbnails, ADR-0026).
import type { ReactElement, RefObject } from 'react';
import type { DockAppGroup } from '../../ipc/generated';
import { AppImage } from '../../shared/appImage/AppImage';
import { X } from '../../ui/icons';
import { appMonogram } from '../../ui/monogram';
import { dockIconBytes } from './useDockIcons';
import styles from './Dock.module.css';

interface DockCardProps {
  readonly group: DockAppGroup;
  readonly leftPx: number;
  readonly cardRef: RefObject<HTMLDivElement | null>;
  readonly onMouseEnter: () => void;
  readonly onMouseLeave: () => void;
  readonly onFocusWindow: (windowId: string) => void;
  readonly onCloseWindow: (windowId: string) => void;
}

export function DockCard({
  group,
  leftPx,
  cardRef,
  onMouseEnter,
  onMouseLeave,
  onFocusWindow,
  onCloseWindow,
}: DockCardProps): ReactElement {
  const mono = appMonogram(group.label);
  const monogramEl = (
    <span
      className={styles['miniMonogram']}
      data-letters={mono.letters}
      data-tone={mono.tone}
      aria-hidden="true"
    />
  );
  return (
    <div
      ref={cardRef}
      role="region"
      aria-label={`${group.label} windows`}
      data-testid="dock-window-card"
      className={styles['cardPopover']}
      style={{ left: `${leftPx}px`, transform: 'translateX(-50%)' }}
      onMouseEnter={onMouseEnter}
      onMouseLeave={onMouseLeave}
    >
      <div className={styles['popoverHeader']}>
        <span className={styles['popoverTitle']} title={group.label}>
          {group.label}
        </span>
        <span className={styles['cardCount']}>{group.windows.length}</span>
      </div>
      <ul className={styles['cardList']}>
        {group.windows.map((win) => (
          <li key={win.id} className={styles['windowRow']} data-active={win.active}>
            <button
              type="button"
              className={styles['windowFocusBtn']}
              title={win.title}
              aria-label={`Focus ${win.title}`}
              onClick={() => onFocusWindow(win.id)}
            >
              {group.iconKey ? (
                <AppImage
                  source="app"
                  id={group.iconKey}
                  loadBytes={dockIconBytes}
                  size={16}
                  className={styles['windowMiniIcon']}
                  placeholder={monogramEl}
                />
              ) : (
                monogramEl
              )}
              <span className={styles['windowTitle']} title={win.title}>{win.title}</span>
            </button>
            <button
              type="button"
              className={styles['windowCloseBtn']}
              aria-label={`Close ${win.title}`}
              onClick={() => onCloseWindow(win.id)}
            >
              <X size={12} aria-hidden="true" />
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
