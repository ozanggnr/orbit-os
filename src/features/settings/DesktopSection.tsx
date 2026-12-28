import type { ReactElement } from 'react';
import { useSettingsStore } from '../../state/settings.store';
import { isAutostartAvailable, useShellStore } from '../../state/shell.store';
import { Switch } from '../../ui/primitives';
import { ExitControl } from '../exit';
import { HotkeyField } from './HotkeyField';
import styles from './Settings.module.css';

const NO_CONFLICTS: readonly string[] = [];

/** Settings that need the desktop integration: desktop mode, taskbar, autostart, hotkey and exit (ADR-0039). */
export function DesktopSection(): ReactElement {
  const values = useSettingsStore((state) => state.values);
  const { setAutostart, setHotkey, setDesktopMode, setHideTaskbar } = useSettingsStore.getState();
  const canAutostart = useShellStore(isAutostartAvailable);
  const hasAutostartFailed = useShellStore((state) => state.status?.autostart === 'failed');
  const isSafeMode = useShellStore((state) => state.status?.safeMode != null);
  const conflicts = useShellStore((state) => state.status?.hotkeyConflicts ?? NO_CONFLICTS);
  // An install from before the question keeps its desktop layer until it answers.
  const isDesktop =
    values.desktopMode === 'desktop' || (values.desktopMode === 'unset' && values.onboardingCompleted);

  return (
    <>
      <Switch
        label="Desktop mode"
        description={
          isSafeMode
            ? 'Safe mode uses a normal window. Your choice applies again when safe mode ends.'
            : 'On: Orbit fills your main screen. Off: a normal window with a title bar.'
        }
        checked={isDesktop}
        onCheckedChange={(isOn) => void setDesktopMode(isOn ? 'desktop' : 'window')}
      />
      {isDesktop ? (
        <Switch
          label="Hide the Windows taskbar"
          description="Windows only. Orbit's dock takes its place. The taskbar returns when you turn this off or exit Orbit."
          checked={values.hideTaskbar}
          onCheckedChange={(isOn) => void setHideTaskbar(isOn)}
        />
      ) : null}
      <Switch
        label="Start Orbit OS when I sign in"
        description={canAutostart ? 'Current Windows account only.' : 'Not available in this build.'}
        checked={canAutostart && values.autostart}
        disabled={!canAutostart}
        onCheckedChange={(isOn) => void setAutostart(isOn)}
      />
      {hasAutostartFailed ? (
        <p role="alert" className={styles['error']}>
          Windows did not accept the autostart change.
        </p>
      ) : null}
      <HotkeyField value={values.hotkey} conflicts={conflicts} onChange={(hotkey) => void setHotkey(hotkey)} />
      <ExitControl />
    </>
  );
}
