// Unified shell: OrbitView + CommandBar, with TopStatusStrip shown only as a fallback when
// the top island is disabled or unavailable (safe mode, Linux, or islandEnabled = false).
import { useEffect, useRef } from 'react';
import type { ReactElement } from 'react';
import { usePlanetsStore } from '../../state/planets.store';
import { useSettingsStore } from '../../state/settings.store';
import { useShellStore } from '../../state/shell.store';
import { useUiStore } from '../../state/ui.store';
import { OrbitView } from '../orbit';
import type { RendererFactory } from '../orbit/useOrbitRuntime';
import { useDemoPlanets } from '../orbit/useDemoPlanets';
import { CommandBar } from './CommandBar';
import { needsTaskbarBottomInset } from './safeInset';
import styles from './ShellLayout.module.css';
import { TopStatusStrip } from './TopStatusStrip';

export interface ShellLayoutProps {
  readonly createRenderer?: RendererFactory;
  readonly demo?: number | null | undefined;
}

function usePlanetsSubscription(): void {
  const start = usePlanetsStore((state) => state.start);
  useEffect(() => {
    let stop = (): void => undefined;
    let active = true;
    void start().then((unlisten) => {
      if (active) stop = unlisten;
      else unlisten();
    });
    return () => {
      active = false;
      stop();
    };
  }, [start]);
}

export function ShellLayout({ createRenderer, demo }: ShellLayoutProps): ReactElement {
  const navigate = useUiStore((state) => state.navigate);
  const openPalette = useUiStore((state) => state.openPalette);
  const hotkey = useSettingsStore((state) => state.values.hotkey);
  const islandEnabled = useSettingsStore((state) => state.values.islandEnabled);
  const hideTaskbar = useSettingsStore((state) => state.values.hideTaskbar);
  const shellStatus = useShellStore((state) => state.status);
  const safeMode = shellStatus?.safeMode ?? null;
  const hasTaskbarInset = needsTaskbarBottomInset(shellStatus?.windowMode, hideTaskbar, safeMode);
  const store = usePlanetsStore();
  const settled = store.status === 'ready' || store.status === 'error';
  const demoSet = useDemoPlanets(settled && store.planets.length === 0, demo);
  const planets = demoSet?.planets ?? store.planets;
  const display = demoSet?.display ?? store.display;
  const orbitApps = demoSet?.orbitApps ?? store.orbitApps;
  const isDemo = demoSet !== null;

  usePlanetsSubscription();
  const orbitListRef = useRef<HTMLUListElement>(null);
  const showFallbackStrip = !islandEnabled || safeMode !== null;

  return (
    <div
      className={styles['shell']}
      data-testid="shell-layout"
      data-taskbar-inset={hasTaskbarInset ? 'true' : undefined}
    >
      {showFallbackStrip ? <TopStatusStrip onOpenSettings={() => navigate('settings')} /> : null}
      <main className={styles['zones']}>
        <div className={styles['orbitZone']}>
          <OrbitView
            embedded
            orbitListRef={orbitListRef}
            planetsOverride={planets}
            displayOverride={display}
            orbitAppsOverride={orbitApps}
            isDemoOverride={isDemo}
            {...(createRenderer !== undefined ? { createRenderer } : {})}
            {...(demo !== undefined ? { demo } : {})}
          />
        </div>
      </main>
      <CommandBar
        hotkey={hotkey}
        onOpenPalette={() => openPalette(null)}
        {...(!showFallbackStrip ? { onOpenSettings: () => navigate('settings') } : {})}
      />
    </div>
  );
}
