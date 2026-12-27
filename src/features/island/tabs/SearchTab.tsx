// Search tab: fuzzy search across all planets using src/features/palette/fuzzy.ts.
import { useMemo, useState } from 'react';
import type { KeyboardEvent, ReactElement } from 'react';
import { Rocket, Search } from '../../../ui/icons';
import { rankPlanets } from '../../palette/fuzzy';
import type { PaletteItem } from '../../palette/fuzzy';
import type { IslandPlanetItem } from '../islandMachine';
import { IslandErrorState, IslandSkeleton } from './IslandStates';
import styles from './IslandTabs.module.css';

export interface SearchTabProps {
  readonly planets: readonly IslandPlanetItem[];
  readonly loading: boolean;
  readonly error: string | null;
  readonly onRetry: () => void;
  readonly onFocusInput: () => void;
  readonly onActivate: (planetId: string) => void;
  readonly onCollapse: () => void;
}

const MAX_RESULTS = 20;

export function SearchTab({
  planets,
  loading,
  error,
  onRetry,
  onFocusInput,
  onActivate,
  onCollapse,
}: SearchTabProps): ReactElement {
  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);

  const items = useMemo<PaletteItem[]>(
    () =>
      planets.map((p) => ({
        id: p.id,
        title: p.title,
        subtitle: p.subtitle,
        orbitId: p.orbit,
        weight: p.weight,
      })),
    [planets],
  );

  const results = useMemo(() => rankPlanets(items, query, null).slice(0, MAX_RESULTS), [items, query]);
  const safeIndex = results.length === 0 ? 0 : Math.min(activeIndex, results.length - 1);

  const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>): void => {
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (results.length > 0) setActiveIndex((safeIndex + 1) % results.length);
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (results.length > 0) setActiveIndex((safeIndex - 1 + results.length) % results.length);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      const chosen = results[safeIndex];
      if (chosen) onActivate(chosen.id);
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      if (query.length > 0) {
        setQuery('');
        setActiveIndex(0);
      } else {
        onCollapse();
      }
    }
  };

  return (
    <div className={styles['panelBody']} data-testid="island-tab-search">
      <div className={styles['inputBar']}>
        <input
          type="search"
          className={styles['textInput']}
          aria-label="Search apps, repos, sessions, skills and folders"
          placeholder="Search apps, repos, sessions, skills…"
          value={query}
          onFocus={onFocusInput}
          onClick={onFocusInput}
          onChange={(e) => {
            setQuery(e.target.value);
            setActiveIndex(0);
          }}
          onKeyDown={handleKeyDown}
        />
      </div>
      {error && results.length > 0 ? (
        <p role="alert" className={styles['errorBanner']}>
          {error}
        </p>
      ) : null}
      {error && results.length === 0 ? (
        <IslandErrorState
          title="Could not search"
          hint="Try loading your items again."
          onRetry={onRetry}
        />
      ) : loading && planets.length === 0 ? (
        <IslandSkeleton label="Loading items" />
      ) : results.length === 0 ? (
        <div className={styles['stateBox']}>
          <Search size={20} aria-hidden="true" />
          <p className={styles['stateTitle']}>No matches</p>
          <p className={styles['stateHint']}>Try a different name, branch, or skill.</p>
        </div>
      ) : (
        <ul className={styles['list']} role="listbox" aria-label="Search results">
          {results.map((item, idx) => (
            <li
              key={item.id}
              role="option"
              aria-selected={idx === safeIndex}
              className={styles['rowBtn']}
              data-domain="tool"
              data-active={idx === safeIndex}
              onMouseEnter={() => setActiveIndex(idx)}
              onClick={() => onActivate(item.id)}
            >
              <span className={styles['rowIcon']} data-domain="tool" aria-hidden="true">
                <Rocket size={16} />
              </span>
              <span className={styles['rowText']}>
                <span className={styles['rowTitle']} title={item.title}>{item.title}</span>
                {item.subtitle ? <span className={styles['rowSub']} title={item.subtitle}>{item.subtitle}</span> : null}
              </span>
              <span className={styles['badge']} data-tone="neutral">{item.orbitId}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

export default SearchTab;
