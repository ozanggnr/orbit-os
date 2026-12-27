// Settings > Connections > Remove all connections (UI-7a). One confirmed action that signs out of Google
// and deletes the saved client, every calendar link and every Orbit OS entry of the credential store.
import { useState } from 'react';
import type { ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import { Button } from '../../ui/primitives';
import { CONNECTIONS_COPY } from '../google/copy';
import styles from './Settings.module.css';

export function RemoveAllConnections({ onDone }: { readonly onDone: () => void }): ReactElement {
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);

  const removeAll = (): void => {
    setBusy(true);
    void ipc.connections.removeAll().then((res) => {
      setBusy(false);
      setConfirming(false);
      if (!res.ok) {
        setMessage(res.error.message);
        return;
      }
      setMessage(res.value.failed === 0 ? CONNECTIONS_COPY.removeAllDone : CONNECTIONS_COPY.removeAllPartial(res.value.failed));
      onDone();
    });
  };

  return (
    <div className={styles['accountBody']} data-testid="remove-all-connections">
      <h3 className={styles['subheading']}>{CONNECTIONS_COPY.removeAllHeading}</h3>
      <p className={styles['note']}>{CONNECTIONS_COPY.removeAllHint}</p>
      {confirming ? (
        <div className={styles['rowActions']}>
          <Button size="sm" variant="danger" disabled={busy} onClick={removeAll}>
            {CONNECTIONS_COPY.removeAllConfirm}
          </Button>
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => setConfirming(false)}>
            {CONNECTIONS_COPY.keep}
          </Button>
        </div>
      ) : (
        <div className={styles['rowActions']}>
          <Button size="sm" variant="secondary" onClick={() => setConfirming(true)}>
            {CONNECTIONS_COPY.removeAllButton}
          </Button>
        </div>
      )}
      {message ? (
        <p role="status" className={styles['note']}>
          {message}
        </p>
      ) : null}
    </div>
  );
}
