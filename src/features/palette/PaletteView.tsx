// Command palette: keyboard-first fuzzy search over all planets (including overflow).
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { KeyboardEvent, ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import type { PlanetAction } from '../../ipc/generated';
import { UNIFIED_ORBITS, orbitLabel } from '../../layout';
import { usePlanetsStore } from '../../state/planets.store';
import { useToastStore } from '../../state/toast.store';
import { useUiStore } from '../../state/ui.store';
import { ArrowLeft } from '../../ui/icons';
import { Button, Kbd, Menu, Panel } from '../../ui/primitives';
import { rankPlanets } from './fuzzy';
import type { PaletteItem } from './fuzzy';
import styles from './Palette.module.css';

function usePaletteItems(): readonly PaletteItem[] {
  const planets = usePlanetsStore((state) => state.planets);
  const display = usePlanetsStore((state) => state.display);
  return useMemo(
    () =>
      planets.flatMap((planet) => {
        if (planet.hidden) return [];
        const entry = display.get(planet.id);
        if (entry === undefined) return [];
        return [{ id: planet.id, title: entry.title, subtitle: entry.subtitle, orbitId: planet.orbitId, weight: planet.weight }];
      }),
    [planets, display],
  );
}

function useOrbitChoices(items: readonly PaletteItem[]): readonly string[] {
  return useMemo(() => {
    const known: string[] = UNIFIED_ORBITS.map((orbit) => orbit.id);
    const extras = [...new Set(items.map((item) => item.orbitId).filter((id) => !known.includes(id)))].sort();
    return [...known, ...extras];
  }, [items]);
}

function titleCase(id: string): string {
  return orbitLabel(id);
}

interface PaletteActionMenuProps {
  readonly item: PaletteItem;
  readonly onRun: (actionId: string) => void;
  readonly onClose: () => void;
}

function PaletteActionMenu({ item, onRun, onClose }: PaletteActionMenuProps): ReactElement {
  const [actions, setActions] = useState<readonly PlanetAction[]>([{ id: 'open', title: 'Open' }]);
  useEffect(() => {
    let active = true;
    void ipc.planets.actions(item.id).then((result) => {
      if (active && result.ok && result.value.length > 0) setActions(result.value);
    });
    return () => {
      active = false;
    };
  }, [item.id]);

  return (
    <div className={styles['menuWrap']}>
      <Menu
        trigger="Actions"
        ariaLabel={`Actions for ${item.title}`}
        open
        hideTrigger
        onOpenChange={(open) => {
          if (!open) onClose();
        }}
        items={actions.map((action) => ({ id: action.id, label: action.title, onSelect: () => onRun(action.id) }))}
      />
    </div>
  );
}

interface PaletteFiltersProps {
  readonly orbits: readonly string[];
  readonly orbitFilter: string | null;
  readonly onSelect: (orbit: string | null) => void;
}

function PaletteFilters({ orbits, orbitFilter, onSelect }: PaletteFiltersProps): ReactElement {
  return (
    <div className={styles['filters']} role="group" aria-label="Filter by orbit">
      <button
        type="button"
        className={styles['filterBtn']}
        aria-pressed={orbitFilter === null}
        onClick={() => onSelect(null)}
      >
        All
      </button>
      {orbits.map((orbit) => (
        <button
          key={orbit}
          type="button"
          className={styles['filterBtn']}
          aria-pressed={orbitFilter === orbit}
          onClick={() => onSelect(orbit)}
        >
          {titleCase(orbit)}
        </button>
      ))}
    </div>
  );
}

interface PaletteResultsProps {
  readonly ranked: readonly PaletteItem[];
  readonly activeIndex: number;
  readonly onHover: (index: number) => void;
  readonly onActivate: (item: PaletteItem) => void;
}

function PaletteResults({ ranked, activeIndex, onHover, onActivate }: PaletteResultsProps): ReactElement {
  if (ranked.length === 0) return <p className={styles['empty']}>No matching planets.</p>;
  return (
    <ul id="palette-results" role="listbox" aria-label="Search results" className={styles['results']}>
      {ranked.map((item, index) => (
        <li
          key={item.id}
          id={`palette-opt-${item.id}`}
          role="option"
          data-orbit={item.orbitId}
          aria-selected={index === activeIndex}
          className={styles['result']}
          onMouseEnter={() => onHover(index)}
          onClick={() => onActivate(item)}
        >
          <span className={styles['resultDot']} aria-hidden="true" />
          <div className={styles['resultMain']}>
            <span className={styles['resultTitle']} title={item.title}>{item.title}</span>
            {item.subtitle ? <span className={styles['resultSub']} title={item.subtitle}>{item.subtitle}</span> : null}
          </div>
          <span className={styles['resultOrbit']}>{titleCase(item.orbitId)}</span>
        </li>
      ))}
    </ul>
  );
}

function usePaletteActivator() {
  const navigate = useUiStore((state) => state.navigate);
  const pushToast = useToastStore((state) => state.push);
  return useCallback(
    async (item: PaletteItem, actionId: string | null = null): Promise<void> => {
      const result = await ipc.planets.activate(item.id, actionId);
      if (!result.ok) {
        pushToast({ tone: 'danger', title: `Could not open ${item.title}`, description: result.error.message });
        return;
      }
      if (result.value.message !== null) pushToast({ title: result.value.message });
      navigate('orbit');
    },
    [navigate, pushToast],
  );
}

export function PaletteView(): ReactElement {
  const navigate = useUiStore((state) => state.navigate);
  const items = usePaletteItems();
  const orbits = useOrbitChoices(items);
  const activate = usePaletteActivator();
  const [query, setQuery] = useState('');
  const [orbitFilter, setOrbitFilter] = useState<string | null>(() => useUiStore.getState().paletteOrbitFilter);
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [menuItem, setMenuItem] = useState<PaletteItem | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  const ranked = useMemo(() => rankPlanets(items, query, orbitFilter), [items, query, orbitFilter]);
  const activeIndex = ranked.length === 0 ? -1 : Math.min(selectedIndex, ranked.length - 1);
  const activeItem = activeIndex >= 0 ? ranked[activeIndex] : undefined;

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>): void => {
    if (event.key === 'Escape') {
      event.preventDefault();
      navigate('orbit');
    } else if (event.key === 'ArrowDown' && ranked.length > 0) {
      event.preventDefault();
      setSelectedIndex((current) => (current + 1) % ranked.length);
    } else if (event.key === 'ArrowUp' && ranked.length > 0) {
      event.preventDefault();
      setSelectedIndex((current) => (current - 1 + ranked.length) % ranked.length);
    } else if (event.key === 'Enter' && activeItem !== undefined) {
      event.preventDefault();
      if (event.shiftKey) setMenuItem(activeItem);
      else void activate(activeItem);
    }
  };

  return (
    <main className={styles['page']} aria-label="Search">
      <Panel as="section" material="glass" elevation={2} className={styles['card']}>
        <div className={styles['header']}>
          <Button variant="ghost" size="sm" icon={<ArrowLeft aria-hidden="true" size={16} />} onClick={() => navigate('orbit')}>
            Orbit
          </Button>
          <input
            ref={inputRef}
            type="search"
            role="combobox"
            aria-label="Search planets"
            aria-expanded={ranked.length > 0}
            aria-controls="palette-results"
            aria-activedescendant={activeItem ? `palette-opt-${activeItem.id}` : undefined}
            className={styles['searchInput']}
            placeholder="Search apps, projects, events…"
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setSelectedIndex(0);
            }}
            onKeyDown={onKeyDown}
          />
        </div>
        <PaletteFilters orbits={orbits} orbitFilter={orbitFilter} onSelect={(orbit) => { setOrbitFilter(orbit); setSelectedIndex(0); }} />
        <p role="status" className={styles['srOnly']}>
          {ranked.length === 0 ? 'No matching planets' : `${ranked.length} ${ranked.length === 1 ? 'result' : 'results'}`}
        </p>
        <PaletteResults ranked={ranked} activeIndex={activeIndex} onHover={setSelectedIndex} onActivate={(item) => void activate(item)} />
        {menuItem ? (
          <PaletteActionMenu
            item={menuItem}
            onRun={(actionId) => { setMenuItem(null); void activate(menuItem, actionId); }}
            onClose={() => { setMenuItem(null); inputRef.current?.focus(); }}
          />
        ) : null}
        <p className={styles['hint']}>
          <span><Kbd keys="Enter" /> open</span>
          <span><Kbd keys="Shift+Enter" /> actions</span>
          <span><Kbd keys="Esc" /> back</span>
        </p>
      </Panel>
    </main>
  );
}
