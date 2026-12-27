import type { ReactElement, RefObject } from 'react';
import styles from './OrbitView.module.css';

export interface FavoriteLabel {
  readonly id: string;
  readonly title: string;
}

export interface FavoriteLabelsProps {
  readonly labels: readonly FavoriteLabel[];
  /** Filled by this component; the frame tracker moves each span without a React render. */
  readonly labelRefs: RefObject<Map<string, HTMLSpanElement>>;
}

/**
 * Persistent names under Favorites planets. Decorative: the DOM mirror already announces every planet, so the
 * text is drawn by CSS (`content: attr(data-label)`) and is not part of the accessibility tree or the DOM text.
 */
export function FavoriteLabels({ labels, labelRefs }: FavoriteLabelsProps): ReactElement | null {
  if (labels.length === 0) return null;
  return (
    <div className={styles['planetLabels']} aria-hidden="true" data-testid="favorite-labels">
      {labels.map((label) => (
        <span
          key={label.id}
          className={styles['planetLabel']}
          data-label={label.title}
          ref={(node) => {
            if (node === null) labelRefs.current.delete(label.id);
            else labelRefs.current.set(label.id, node);
          }}
        />
      ))}
    </div>
  );
}
