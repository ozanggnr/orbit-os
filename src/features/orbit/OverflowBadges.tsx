import type { ReactElement } from 'react';
import type { OverflowBadge } from './useOrbitRuntime';
import styles from './OrbitView.module.css';

export interface OverflowBadgesProps {
  readonly badges: readonly OverflowBadge[];
  readonly onOpenOrbit: (orbitId: string) => void;
}

/** One "+N" planet badge per orbit with overflow; opens the palette filtered to that orbit. */
export function OverflowBadges({ badges, onOpenOrbit }: OverflowBadgesProps): ReactElement | null {
  if (badges.length === 0) return null;
  return (
    <>
      {badges.map((badge) => (
        <button
          key={badge.orbitId}
          type="button"
          className={styles['overflowBadge']}
          style={{ left: badge.x, top: badge.y }}
          aria-label={`+${badge.count} more in ${badge.orbitId}`}
          onClick={() => onOpenOrbit(badge.orbitId)}
        >
          +{badge.count}
        </button>
      ))}
    </>
  );
}
