import { useId } from 'react';
import type { KeyboardEvent, ReactElement, Ref } from 'react';
import { planetLabel } from './labels';
import type { MirrorPlanet } from './labels';
import styles from './PlanetMirror.module.css';

export interface PlanetMirrorProps {
  /** In focus order: ring, then slot. */
  readonly items: readonly MirrorPlanet[];
  readonly activeId: string | null;
  /** Live-region text for the latest change. */
  readonly announcement: string;
  readonly onKeyDown: (event: KeyboardEvent<HTMLElement>) => void;
  readonly onFocus: () => void;
  readonly onBlur: () => void;
  /** A screen reader activated an option. */
  readonly onActivate: (planetId: string) => void;
  /** The listbox element, so the owner can return focus to it. */
  readonly listRef?: Ref<HTMLUListElement>;
}

/**
 * Screen-reader mirror of the orbit (the project plan §1.6): a visually hidden listbox with one option per planet
 * and an aria-activedescendant that follows the canvas focus, plus a live region for changes.
 * It is the single tab stop of the orbit; the canvas itself is aria-hidden.
 */
export function PlanetMirror({
  items,
  activeId,
  announcement,
  onKeyDown,
  onFocus,
  onBlur,
  onActivate,
  listRef,
}: PlanetMirrorProps): ReactElement {
  const prefix = useId();
  const optionId = (index: number): string => `${prefix}-option-${index}`;
  const activeIndex = items.findIndex((item) => item.id === activeId);
  return (
    <div className={styles['root']} data-drawn-focus="canvas">
      {items.length > 0 ? (
        <ul
          ref={listRef}
          role="listbox"
          aria-label="Planets"
          aria-activedescendant={activeIndex >= 0 ? optionId(activeIndex) : undefined}
          tabIndex={0}
          className={styles['list']}
          onKeyDown={onKeyDown}
          onFocus={onFocus}
          onBlur={onBlur}
        >
          {items.map((item, index) => (
            // Pointer users act on the canvas; this click is for assistive technology only.
            <li
              key={item.id}
              id={optionId(index)}
              role="option"
              onClick={() => onActivate(item.id)}
            >
              {planetLabel(item)}
            </li>
          ))}
        </ul>
      ) : null}
      <div role="status" aria-live="polite" aria-atomic="true">
        {announcement}
      </div>
    </div>
  );
}
