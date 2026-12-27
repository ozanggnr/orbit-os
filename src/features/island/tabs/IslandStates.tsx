// Shared island states: row skeletons while loading and one inline error message (never next to an empty state).
import type { ReactElement } from 'react';
import { CircleAlert } from '../../../ui/icons';
import styles from './IslandTabs.module.css';

const DEFAULT_SKELETON_ROWS = 4;

export interface IslandSkeletonProps {
  /** Announced to screen readers, for example "Loading workbench". */
  readonly label: string;
  readonly rows?: number;
}

/** Row-shaped placeholders so the card keeps its shape when data arrives. */
export function IslandSkeleton({ label, rows = DEFAULT_SKELETON_ROWS }: IslandSkeletonProps): ReactElement {
  return (
    <div className={styles['skeleton']} role="status" aria-label={label}>
      {Array.from({ length: rows }, (_, index) => (
        <span key={index} className={styles['skeletonRow']} aria-hidden="true" />
      ))}
    </div>
  );
}

export interface IslandErrorStateProps {
  readonly title: string;
  readonly hint: string;
  readonly onRetry?: (() => void) | undefined;
}

export function IslandErrorState({ title, hint, onRetry }: IslandErrorStateProps): ReactElement {
  return (
    <div className={styles['stateBox']} data-tone="error" role="alert">
      <CircleAlert size={20} aria-hidden="true" />
      <p className={styles['stateTitle']}>{title}</p>
      <p className={styles['stateHint']}>{hint}</p>
      {onRetry !== undefined ? (
        <button type="button" className={styles['actionBtn']} onClick={onRetry}>
          Retry
        </button>
      ) : null}
    </div>
  );
}
