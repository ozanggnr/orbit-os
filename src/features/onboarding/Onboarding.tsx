import { useId, useMemo, useState } from 'react';
import type { ReactElement } from 'react';
import type { PlanetDisplay } from '../../ipc/mapping';
import { Check, Orbit } from '../../ui/icons';
import { Button, Input, Panel } from '../../ui/primitives';
import { AppIcon } from './AppIcon';
import { CalendarStep } from './CalendarStep';
import { ConsentStep } from './ConsentStep';
import { KEEP_WINDOWS } from './ConsentStep';
import type { DesktopAnswer } from './ConsentStep';
import styles from './Onboarding.module.css';

export interface OnboardingProps {
  /** False in builds that must not register autostart. The choice is then not offered. */
  readonly canAutostart: boolean;
  /** Detected app planets for Step 2 ("Choose your apps"). May still be loading. */
  readonly apps?: readonly PlanetDisplay[];
  readonly onContinue: (answer: DesktopAnswer, favoriteAppIds: readonly string[]) => void;
}

interface AppPickerStepProps {
  readonly titleId: string;
  readonly query: string;
  readonly hasAnyApps: boolean;
  readonly filtered: readonly PlanetDisplay[];
  readonly selected: ReadonlySet<string>;
  readonly onQueryChange: (q: string) => void;
  readonly onToggle: (id: string) => void;
  readonly onSkip: () => void;
  readonly onFinish: () => void;
}

function AppPickerStep({
  titleId,
  query,
  hasAnyApps,
  filtered,
  selected,
  onQueryChange,
  onToggle,
  onSkip,
  onFinish,
}: AppPickerStepProps): ReactElement {
  return (
    <main className={styles['page']} aria-labelledby={titleId}>
      <Panel as="section" material="glass" elevation={2} className={styles['pickerCard']}>
        <div className={styles['pickerHeader']}>
          <Orbit aria-hidden="true" size={24} className={styles['mark']} />
          <span className={styles['stepMeta']}>Step 2 of 3</span>
        </div>
        <h1 id={titleId} className={styles['title']}>
          Choose your apps
        </h1>
        <p className={styles['body']}>
          Pick favorites for your inner ring. Skip to let Orbit add apps you open often.
        </p>
        <Input
          label="Search apps"
          placeholder="Filter detected apps…"
          value={query}
          onChange={(event) => onQueryChange(event.target.value)}
        />
        <div className={styles['appGrid']} role="group" aria-label="Detected apps">
          {filtered.length === 0 ? (
            <p className={styles['emptyNote']}>
              {!hasAnyApps ? 'Scanning installed apps… skip now and pick favorites later in Settings.' : 'No matching apps.'}
            </p>
          ) : (
            filtered.map((app) => {
              const isSelected = selected.has(app.id);
              return (
                <button
                  key={app.id}
                  type="button"
                  className={styles['appTile']}
                  data-selected={isSelected}
                  aria-pressed={isSelected}
                  onClick={() => onToggle(app.id)}
                >
                  <AppIcon icon={app.icon} label={app.title} className={styles['appIcon']} />
                  <span className={styles['appTitle']} title={app.title}>{app.title}</span>
                  <span className={styles['appCheck']} aria-hidden="true">
                    {isSelected ? <Check size={16} /> : null}
                  </span>
                </button>
              );
            })
          )}
        </div>
        <div className={styles['pickerActions']}>
          <Button variant="ghost" onClick={onSkip}>
            Skip
          </Button>
          <Button variant="primary" onClick={onFinish}>
            {selected.size > 0 ? `Continue (${selected.size})` : 'Continue'}
          </Button>
        </div>
      </Panel>
    </main>
  );
}

/**
 * First-run setup:
 * 1. "Use Orbit as your desktop?" (UI-8b): two toggles, two buttons; nothing changes before a button is pressed.
 * 2. "Choose your apps": searchable multi-select grid of detected apps (Skip allowed).
 * 3. Optional calendar link (Skip allowed).
 */
export function Onboarding({ canAutostart, apps = [], onContinue }: OnboardingProps): ReactElement {
  const titleId = useId();
  const [step, setStep] = useState<'autostart' | 'apps' | 'calendar'>('autostart');
  const [chosen, setChosen] = useState<readonly string[]>([]);
  // On when the installer's "Start Orbit OS when I sign in" box was ticked; otherwise off until chosen here.
  const [wantsAutostart, setWantsAutostart] = useState(true);
  const [hidesTaskbar, setHidesTaskbar] = useState(true);
  const [answer, setAnswer] = useState<DesktopAnswer | null>(null);
  const [query, setQuery] = useState('');
  const [selected, setSelected] = useState<ReadonlySet<string>>(() => new Set());

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = apps.filter((entry) => entry.providerId === 'apps');
    if (q === '') return list;
    return list.filter(
      (entry) => entry.title.toLowerCase().includes(q) || (entry.subtitle ?? '').toLowerCase().includes(q),
    );
  }, [apps, query]);

  const toggleApp = (id: string): void => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  if (step === 'autostart') {
    return (
      <ConsentStep
        titleId={titleId}
        canAutostart={canAutostart}
        wantsAutostart={wantsAutostart}
        hidesTaskbar={hidesTaskbar}
        onToggleAutostart={setWantsAutostart}
        onToggleTaskbar={setHidesTaskbar}
        onAnswer={(next) => {
          setAnswer(next);
          setStep('apps');
        }}
      />
    );
  }
  if (step === 'calendar') {
    return <CalendarStep titleId={titleId} onDone={() => onContinue(answer ?? KEEP_WINDOWS, [...chosen])} />;
  }
  return (
    <AppPickerStep
      titleId={titleId}
      query={query}
      hasAnyApps={apps.length > 0}
      filtered={filtered}
      selected={selected}
      onQueryChange={setQuery}
      onToggle={toggleApp}
      onSkip={() => {
        setChosen([]);
        setStep('calendar');
      }}
      onFinish={() => {
        setChosen([...selected]);
        setStep('calendar');
      }}
    />
  );
}
