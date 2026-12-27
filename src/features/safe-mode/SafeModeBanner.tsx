import type { ReactElement } from 'react';
import type { SafeModeReason } from '../../ipc/generated';
import { ShieldAlert } from '../../ui/icons';
import { Button } from '../../ui/primitives';
import styles from './SafeModeBanner.module.css';

export interface SafeModeBannerProps {
  readonly reason: SafeModeReason;
  readonly onDisableAutostart?: () => void;
  readonly onResetLayout?: () => void;
}

const REASONS: Readonly<Record<SafeModeReason, string>> = {
  flag: 'Started with --safe.',
  shiftKey: 'Shift was held at the start.',
  hotkey: 'Turned on with the hotkey.',
  tray: 'Turned on in the tray menu.',
  crashLoop: 'Orbit OS did not finish its last starts.',
  databaseFailed: 'The database could not be opened, so changes are not kept.',
  databaseTooNew: 'The saved data comes from a newer Orbit OS and was left untouched. Update Orbit OS to use it; changes are not kept until then.',
};

export function SafeModeBanner({ reason, onDisableAutostart, onResetLayout }: SafeModeBannerProps): ReactElement {
  return (
    <section aria-label="Safe mode" className={styles['banner']}>
      <ShieldAlert aria-hidden="true" size={16} className={styles['icon']} />
      <p className={styles['text']}>
        Safe mode is on. {REASONS[reason]} Providers are off and the window is a normal window.
      </p>
      <Button size="sm" disabled={!onDisableAutostart} onClick={onDisableAutostart}>
        Disable autostart
      </Button>
      <Button size="sm" disabled={!onResetLayout} onClick={onResetLayout}>
        Reset layout
      </Button>
    </section>
  );
}

export interface UpdateBlockedNoticeProps {
  readonly version: string;
  readonly onOpenPreviousRelease?: () => void;
}

/** After an update failed its health trial twice: what happened, and the way back. */
export function UpdateBlockedNotice({ version, onOpenPreviousRelease }: UpdateBlockedNoticeProps): ReactElement {
  return (
    <section aria-label="Update stopped" className={styles['banner']}>
      <ShieldAlert aria-hidden="true" size={16} className={styles['icon']} />
      <p className={styles['text']}>
        Version {version} did not start reliably, so it was stopped and will not be offered again. You can go back to the previous release.
      </p>
      <Button size="sm" disabled={!onOpenPreviousRelease} onClick={onOpenPreviousRelease}>
        Open the previous release
      </Button>
    </section>
  );
}
