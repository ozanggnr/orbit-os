// Settings: updates (M11, ADR-0033). The automatic check, "Check now", and "Restart to update".
import type { ReactElement } from 'react';
import { useSettingsStore } from '../../state/settings.store';
import { useUpdateStore } from '../../state/update.store';
import { Button, Switch } from '../../ui/primitives';
import styles from './Settings.module.css';
import { UPDATE_SWITCH_DESCRIPTION, UPDATE_SWITCH_LABEL, updateStatusLine } from './updateCopy';

export function UpdatesSection(): ReactElement | null {
  const updateChecks = useSettingsStore((state) => state.values.updateChecks);
  const { setUpdateChecks } = useSettingsStore.getState();
  const snapshot = useUpdateStore((state) => state.snapshot);
  const { checkNow, installAndRestart, openPreviousRelease } = useUpdateStore.getState();
  if (snapshot === null) return null;

  const { status } = snapshot;
  const isBusy = status.kind === 'checking' || status.kind === 'downloading';
  const line = updateStatusLine(status);

  return (
    <>
      <Switch
        label={UPDATE_SWITCH_LABEL}
        description={UPDATE_SWITCH_DESCRIPTION}
        checked={updateChecks}
        onCheckedChange={(isOn) => void setUpdateChecks(isOn)}
      />
      <p className={styles['note']}>Version {snapshot.currentVersion}</p>
      {status.kind === 'ready' ? (
        <Button variant="primary" onClick={() => void installAndRestart()}>
          Restart to update
        </Button>
      ) : (
        <Button variant="secondary" disabled={isBusy} onClick={() => void checkNow()}>
          Check now
        </Button>
      )}
      {status.kind === 'blocked' && status.previousUrl !== null && status.previousUrl !== undefined ? (
        <Button variant="secondary" onClick={() => void openPreviousRelease()}>
          Open the previous release
        </Button>
      ) : null}
      {line === '' ? null : (
        <p role="status" className={styles['note']}>
          {line}
        </p>
      )}
    </>
  );
}
