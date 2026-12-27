import { MotionConfig } from 'framer-motion';
import { lazy, Suspense, useEffect } from 'react';
import type { ReactElement } from 'react';
import { Onboarding } from '../features/onboarding';
import type { DesktopAnswer } from '../features/onboarding';
import { PaletteView } from '../features/palette';
import { SafeMode } from '../features/safe-mode';
import { SettingsView } from '../features/settings';
import { ShellLayout } from '../features/shell';
import { ipc } from '../ipc/client';
import { usePlanetsStore } from '../state/planets.store';
import { useSettingsStore } from '../state/settings.store';
import { isAutostartAvailable, useShellStore } from '../state/shell.store';
import { useUiStore } from '../state/ui.store';
import { useToastStore } from '../state/toast.store';
import { ToastRegion } from '../ui/primitives';
import { useAppearance, useReducedMotion } from '../ui/styles';
import styles from './App.module.css';
import { useShell } from './useShell';

// Dev-only: `import.meta.env.DEV` is a build-time constant, so production bundles drop the gallery.
const Gallery = import.meta.env.DEV
  ? lazy(() => import('../features/gallery').then((module) => ({ default: module.Gallery })))
  : null;
const PerfPage = import.meta.env.DEV
  ? lazy(() => import('../dev/PerfPage').then((module) => ({ default: module.PerfPage })))
  : null;
const GALLERY_HASH = '#gallery';
const PERF_HASH = '#perf';

/** Answers the first-run screen: remembered in the session at once, and stored through Rust. */
async function finishOnboarding(answer: DesktopAnswer, favoriteAppIds: readonly string[]): Promise<void> {
  useUiStore.getState().completeOnboarding();
  const settings = useSettingsStore.getState();
  await settings.setDesktopMode(answer.desktopMode);
  if (answer.hideTaskbar) await settings.setHideTaskbar(true);
  else if (useSettingsStore.getState().values.hideTaskbar) await settings.setHideTaskbar(false);
  // The installer's box may have turned autostart on before this question; "no" must undo it.
  if (answer.wantsAutostart) await settings.setAutostart(true);
  else if (useSettingsStore.getState().values.autostart) await settings.setAutostart(false);
  const hasAutostartFailed = useSettingsStore.getState().error !== null;
  let favFailed = false;
  if (favoriteAppIds.length > 0) {
    const result = await ipc.planets.setFavorites([...favoriteAppIds]);
    favFailed = !result.ok;
    if (result.ok) void usePlanetsStore.getState().load();
  }
  await settings.completeOnboarding();
  if (hasAutostartFailed || favFailed || useSettingsStore.getState().error !== null) {
    useToastStore.getState().push({
      tone: 'warning',
      title: 'Could not save your answer',
      description: 'The welcome screen may show again next time.',
    });
  }
}

function OnboardingGate({ canAutostart }: { readonly canAutostart: boolean }): ReactElement {
  const display = usePlanetsStore((state) => state.display);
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
  const apps = [...display.values()].filter((entry) => entry.providerId === 'apps');
  return (
    <Onboarding
      canAutostart={canAutostart}
      apps={apps}
      onContinue={(answer, favs) => void finishOnboarding(answer, favs)}
    />
  );
}

function CurrentView(): ReactElement | null {
  const view = useUiStore((state) => state.view);
  const sessionAnswered = useUiStore((state) => state.onboardingComplete);
  const storedAnswered = useSettingsStore((state) => state.values.onboardingCompleted);
  const settingsStatus = useSettingsStore((state) => state.status);
  const canAutostart = useShellStore(isAutostartAvailable);
  // Wait for the stored answer, so a returning user never sees the welcome screen flash.
  if (settingsStatus === 'idle' || settingsStatus === 'loading') return null;
  if (!sessionAnswered && !storedAnswered) {
    return <OnboardingGate canAutostart={canAutostart} />;
  }
  if (view === 'settings') return <SettingsView />;
  if (view === 'palette') return <PaletteView />;
  return <ShellLayout />;
}

export function App(): ReactElement {
  const theme = useSettingsStore((state) => state.values.theme);
  const motion = useSettingsStore((state) => state.values.motion);
  const load = useSettingsStore((state) => state.load);
  const settingsStatus = useSettingsStore((state) => state.status);
  const view = useUiStore((state) => state.view);
  const sessionAnswered = useUiStore((state) => state.onboardingComplete);
  const storedAnswered = useSettingsStore((state) => state.values.onboardingCompleted);
  const opensOnOrbit = view === 'orbit' && (sessionAnswered || storedAnswered);
  useShell(settingsStatus === 'ready' || settingsStatus === 'error', opensOnOrbit);
  useAppearance(theme, motion);
  const reduced = useReducedMotion();

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    void ipc.events
      .onShellOpenSettings((res) => {
        if (active && res.ok) {
          useUiStore.getState().openSettings(res.value.section);
        }
      })
      .then((fn) => {
        if (active) stop = fn;
        else fn();
      })
      .catch(() => undefined);
    return () => {
      active = false;
      stop?.();
    };
  }, []);

  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    void ipc.events
      .onWindowDisabled((res) => {
        if (!active || !res.ok) return;
        const name = res.value.window === 'dock' ? 'The dock' : 'The island';
        useToastStore.getState().push({
          tone: 'warning',
          title: name + ' is off for now',
          description: 'It stopped working three times in a minute. Restart Orbit OS to bring it back.',
        });
      })
      .then((fn) => {
        if (active) stop = fn;
        else fn();
      })
      .catch(() => undefined);
    return () => {
      active = false;
      stop?.();
    };
  }, []);

  const showGallery = Gallery !== null && window.location.hash === GALLERY_HASH;

  return (
    <MotionConfig reducedMotion={reduced ? 'always' : 'never'}>
      <div className={styles['shell']}>
        <SafeMode />
        {PerfPage !== null && window.location.hash === PERF_HASH ? (
          <Suspense fallback={null}>
            <PerfPage />
          </Suspense>
        ) : Gallery !== null && showGallery ? (
          <Suspense fallback={null}>
            <Gallery />
          </Suspense>
        ) : (
          <CurrentView />
        )}
        <ToastRegion />
      </div>
    </MotionConfig>
  );
}
