import { useEffect, useState } from 'react';
import type { ReactElement } from 'react';
import type { AppImageMode, Motion, Theme } from '../../ipc/generated';
import { useSettingsStore } from '../../state/settings.store';
import { useUiStore } from '../../state/ui.store';
import { ArrowLeft, Monitor, Moon, Sun } from '../../ui/icons';
import { Button, Panel, SegmentedControl } from '../../ui/primitives';
import { useReducedMotion } from '../../ui/styles';
import { AccountsSection } from './AccountsSection';
import { DesktopSection } from './DesktopSection';
import { DockSection } from './DockSection';
import { UpdatesSection } from './UpdatesSection';
import { HiddenPlanetsSection } from './HiddenPlanetsSection';
import { IslandSection } from './IslandSection';
import { LyricsSection } from './LyricsSection';
import { OrbitAppsSection } from './OrbitAppsSection';
import { ProvidersSection } from './ProvidersSection';
import { SettingsNav } from './SettingsNav';
import styles from './Settings.module.css';

const THEME_OPTIONS = [
  { value: 'system', label: 'System', icon: <Monitor aria-hidden="true" size={16} /> },
  { value: 'dark', label: 'Dark', icon: <Moon aria-hidden="true" size={16} /> },
  { value: 'light', label: 'Light', icon: <Sun aria-hidden="true" size={16} /> },
] as const satisfies ReadonlyArray<{ value: Theme; label: string; icon: ReactElement }>;

const MOTION_OPTIONS = [
  { value: 'system', label: 'System' },
  { value: 'full', label: 'Full' },
  { value: 'reduced', label: 'Reduced' },
] as const satisfies ReadonlyArray<{ value: Motion; label: string }>;

const APP_IMAGE_OPTIONS = [
  { value: 'auto', label: 'Auto' },
  { value: 'icons', label: 'Always icons' },
  { value: 'planets', label: 'Always planets' },
] as const satisfies ReadonlyArray<{ value: AppImageMode; label: string }>;

const APP_VERSION = '0.1.0';

function AppearanceSection(): ReactElement {
  const values = useSettingsStore((state) => state.values);
  const { setTheme, setMotion, setAppImages } = useSettingsStore.getState();

  return (
    <Panel as="section" id="section-settings-appearance" aria-labelledby="settings-appearance" className={styles['group']}>
      <h2 id="settings-appearance" className={styles['heading']}>
        Appearance
      </h2>
      <div className={styles['field']}>
        <span id="theme-label" className={styles['label']}>
          Theme
        </span>
        <SegmentedControl ariaLabel="Theme" options={THEME_OPTIONS} value={values.theme} onValueChange={(v) => void setTheme(v)} />
      </div>
      <div className={styles['field']}>
        <span id="motion-label" className={styles['label']}>
          Motion
        </span>
        <SegmentedControl ariaLabel="Motion" options={MOTION_OPTIONS} value={values.motion} onValueChange={(v) => void setMotion(v)} />
        <p className={styles['note']}>Reduced stops looping motion and uses crossfades.</p>
      </div>
      <div className={styles['field']}>
        <span id="app-images-label" className={styles['label']}>
          App images
        </span>
        <SegmentedControl ariaLabel="App images" options={APP_IMAGE_OPTIONS} value={values.appImages} onValueChange={(v) => void setAppImages(v)} />
        <p className={styles['note']}>Auto shows each app's icon, and a generated planet when the icon cannot be shown clearly.</p>
      </div>
    </Panel>
  );
}

export function SettingsView(): ReactElement {
  const error = useSettingsStore((state) => state.error);
  const navigate = useUiStore((state) => state.navigate);
  const requestedSection = useUiStore((state) => state.settingsSection);
  const clearRequestedSection = useUiStore((state) => state.clearSettingsSection);
  const reducedMotion = useReducedMotion();
  const [activeSection, setActiveSection] = useState(requestedSection ?? 'settings-appearance');

  useEffect(() => {
    if (!requestedSection) return;
    const target = document.getElementById(`section-${requestedSection}`) ?? document.getElementById(requestedSection);
    target?.scrollIntoView({ behavior: reducedMotion ? 'auto' : 'smooth', block: 'start' });
    clearRequestedSection();
  }, [clearRequestedSection, reducedMotion, requestedSection]);

  const effectiveActive = requestedSection ?? activeSection;

  const jumpToSection = (id: string): void => {
    setActiveSection(id);
    const target = document.getElementById(`section-${id}`) ?? document.getElementById(id);
    target?.scrollIntoView({ behavior: reducedMotion ? 'auto' : 'smooth', block: 'start' });
  };

  return (
    <main className={styles['page']} aria-labelledby="settings-title">
      <header className={styles['header']}>
        <Button variant="ghost" icon={<ArrowLeft aria-hidden="true" size={16} />} onClick={() => navigate('orbit')}>
          Back to orbit
        </Button>
        <h1 id="settings-title" className={styles['title']}>
          Settings
        </h1>
      </header>

      {error ? (
        <p role="alert" className={styles['error']}>
          That change could not be saved.
        </p>
      ) : null}

      <div className={styles['layout']}>
        <aside className={styles['sidebar']}>
          <SettingsNav activeId={effectiveActive} onSelect={jumpToSection} />
        </aside>

        <div className={styles['content']}>
          <AppearanceSection />

          <Panel as="section" id="section-settings-orbit-apps" aria-labelledby="settings-orbit-apps" className={styles['group']}>
            <OrbitAppsSection />
          </Panel>

          <Panel as="section" id="section-settings-hidden" aria-labelledby="settings-hidden" className={styles['group']}>
            <HiddenPlanetsSection />
          </Panel>

          <Panel as="section" id="section-settings-island" aria-labelledby="settings-island" className={styles['group']}>
            <IslandSection />
          </Panel>

          <Panel as="section" id="section-settings-dock" aria-labelledby="settings-dock" className={styles['group']}>
            <DockSection />
          </Panel>

          <Panel as="section" id="section-settings-behavior" aria-labelledby="settings-behavior" className={styles['group']}>
            <h2 id="settings-behavior" className={styles['heading']}>
              Behavior
            </h2>
            <DesktopSection />
            <UpdatesSection />
          </Panel>

          <Panel as="section" id="section-settings-accounts" aria-labelledby="settings-accounts" className={styles['group']}>
            <AccountsSection />
          </Panel>

          <Panel as="section" id="section-settings-lyrics" aria-labelledby="settings-lyrics" className={styles['group']}>
            <LyricsSection />
          </Panel>

          <Panel as="section" id="section-settings-providers" aria-labelledby="settings-providers" className={styles['group']}>
            <ProvidersSection />
          </Panel>

          <Panel as="section" id="section-settings-about" aria-labelledby="settings-about" className={styles['group']}>
            <h2 id="settings-about" className={styles['heading']}>
              About
            </h2>
            <p className={styles['note']}>Orbit OS {APP_VERSION} — desktop launcher for your apps, projects, and day.</p>
          </Panel>
        </div>
      </div>
    </main>
  );
}
