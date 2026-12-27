// Settings -> "Orbit apps": manage Favorites (add/remove), maxPlanets cap (8..40), autoAdd toggle,
// cap-reached explanation, and "Reset auto-added apps" (ADR-0022).
import { useMemo, useState } from 'react';
import type { ReactElement } from 'react';
import type { PlanetDisplay } from '../../ipc/mapping';
import { ipc } from '../../ipc/client';
import { usePlanetsStore } from '../../state/planets.store';
import { useSettingsStore } from '../../state/settings.store';
import { useToastStore } from '../../state/toast.store';
import { Button, Input, Switch } from '../../ui/primitives';
import { AppIcon } from '../onboarding/AppIcon';
import styles from './Settings.module.css';

const MIN_PLANETS = 8;
const MAX_PLANETS = 40;
const MAX_SUGGESTIONS = 8;

interface AppEntry {
  readonly id: string;
  readonly title: string;
  readonly icon: PlanetDisplay['icon'];
}

interface CapControlsProps {
  readonly maxPlanets: number;
  readonly autoAdd: boolean;
  readonly favoritesCount: number;
  readonly onMaxPlanets: (next: number) => void;
  readonly onAutoAdd: (next: boolean) => void;
}

function OrbitCapControls({
  maxPlanets,
  autoAdd,
  favoritesCount,
  onMaxPlanets,
  onAutoAdd,
}: CapControlsProps): ReactElement {
  return (
    <>
      <div className={styles['field']}>
        <label htmlFor="orbit-max-planets" className={styles['label']}>
          Planet cap: {maxPlanets}
        </label>
        <div className={styles['rangeRow']}>
          <input
            id="orbit-max-planets"
            type="range"
            min={MIN_PLANETS}
            max={MAX_PLANETS}
            step={1}
            value={maxPlanets}
            className={styles['range']}
            onChange={(event) => onMaxPlanets(Number(event.target.value))}
          />
          <span className={styles['rangeValue']}>
            {MIN_PLANETS}–{MAX_PLANETS}
          </span>
        </div>
        <p className={styles['note']}>
          Favorites always win and count toward the cap. Frequent apps fill the rest.
        </p>
      </div>
      <Switch
        label="Automatically add frequent apps"
        description="Adds an app after 3 launches in 14 days; removes it after 30 days idle."
        checked={autoAdd}
        onCheckedChange={onAutoAdd}
      />
      {favoritesCount >= maxPlanets ? (
        <p role="status" className={styles['capNotice']}>
          Favorites fill all {maxPlanets} slots. Raise the cap or remove a favorite to show Frequent apps.
        </p>
      ) : null}
    </>
  );
}

interface AppRowListProps {
  readonly apps: readonly AppEntry[];
  readonly busy: boolean;
  readonly actionLabel: string;
  readonly variant: 'ghost' | 'secondary';
  readonly emptyNote: string;
  readonly onAction: (id: string) => void;
}

function AppRowList({ apps, busy, actionLabel, variant, emptyNote, onAction }: AppRowListProps): ReactElement {
  if (apps.length === 0) return <p className={styles['note']}>{emptyNote}</p>;
  return (
    <ul className={styles['list']}>
      {apps.map((app) => (
        <li key={app.id} className={styles['row']}>
          <span className={styles['appRowLabel']}>
            <AppIcon icon={app.icon} label={app.title} className={styles['appRowIcon']} />
            <span>{app.title}</span>
          </span>
          <Button size="sm" variant={variant} disabled={busy} onClick={() => onAction(app.id)}>
            {actionLabel}
          </Button>
        </li>
      ))}
    </ul>
  );
}

export function OrbitAppsSection(): ReactElement {
  const { values, setMaxPlanets, setAutoAdd } = useSettingsStore();
  const { display, orbitApps, load } = usePlanetsStore();
  const pushToast = useToastStore((state) => state.push);
  const [query, setQuery] = useState('');
  const [busy, setBusy] = useState(false);

  const favSet = useMemo(() => new Set(orbitApps.favorites), [orbitApps.favorites]);
  const favoriteApps = useMemo<AppEntry[]>(
    () =>
      orbitApps.favorites.map((id) => ({
        id,
        title: display.get(id)?.title ?? id.replace(/^apps:/, ''),
        icon: display.get(id)?.icon ?? ({ kind: 'glyph', id: 'monitor' } as const),
      })),
    [orbitApps.favorites, display],
  );
  const candidates = useMemo<AppEntry[]>(() => {
    const q = query.trim().toLowerCase();
    const list = [...display.values()].filter((e) => e.providerId === 'apps' && !favSet.has(e.id));
    const hits = q === '' ? list : list.filter((e) => e.title.toLowerCase().includes(q) || (e.subtitle ?? '').toLowerCase().includes(q));
    return hits.slice(0, MAX_SUGGESTIONS);
  }, [display, favSet, query]);

  const runAction = async (
    task: () => Promise<{ ok: true; value: unknown } | { ok: false; error: { message: string } }>,
    failTitle: string,
    onSuccess?: () => void,
  ): Promise<void> => {
    setBusy(true);
    const result = await task();
    setBusy(false);
    if (!result.ok) {
      pushToast({ tone: 'danger', title: failTitle, description: result.error.message });
    } else {
      onSuccess?.();
      void load();
    }
  };

  return (
    <div className={styles['section']}>
      <h2 id="settings-orbit-apps" className={styles['heading']}>
        Orbit apps
      </h2>
      <OrbitCapControls
        maxPlanets={values.maxPlanets}
        autoAdd={values.autoAdd}
        favoritesCount={orbitApps.favorites.length}
        onMaxPlanets={(next) => void setMaxPlanets(next)}
        onAutoAdd={(next) => void setAutoAdd(next)}
      />
      <div className={styles['field']}>
        <span className={styles['label']}>Favorites ({favoriteApps.length})</span>
        <AppRowList
          apps={favoriteApps}
          busy={busy}
          actionLabel="Remove"
          variant="ghost"
          emptyNote="No favorite apps yet. Add apps below or from the orbit menu."
          onAction={(id) => void runAction(() => ipc.planets.unfavorite(id), 'Could not remove favorite')}
        />
      </div>
      <div className={styles['field']}>
        <Input label="Add favorite app" placeholder="Search detected apps…" value={query} onChange={(e) => setQuery(e.target.value)} />
        <AppRowList
          apps={candidates}
          busy={busy}
          actionLabel="Add"
          variant="secondary"
          emptyNote={query.trim() === '' ? 'All detected apps are in Favorites.' : 'No matching apps.'}
          onAction={(id) => void runAction(() => ipc.planets.favorite(id), 'Could not add favorite', () => setQuery(''))}
        />
      </div>
      <div className={styles['field']}>
        <Button
          variant="secondary"
          size="sm"
          disabled={busy}
          onClick={() =>
            void runAction(() => ipc.planets.resetAutoApps(), 'Could not reset auto-added apps', () =>
              pushToast({ title: 'Auto-added apps reset', description: 'Your Favorites were kept.' }),
            )
          }
        >
          Reset auto-added apps
        </Button>
        <p className={styles['note']}>Clears Frequent apps and launch counts. Keeps your Favorites.</p>
      </div>
    </div>
  );
}
