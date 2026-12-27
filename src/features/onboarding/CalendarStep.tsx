// First-run step 3 (UI-7a): an optional, skippable calendar link. It never mentions an account provider;
// Google lives in Settings > Connections for whoever opens it.
import { useState } from 'react';
import type { FormEvent, ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import { Orbit } from '../../ui/icons';
import { Button, Input, Panel } from '../../ui/primitives';
import { CONNECTIONS_COPY, FEED_ERROR_COPY } from '../google/copy';
import styles from './Onboarding.module.css';

export interface CalendarStepProps {
  readonly titleId: string;
  readonly onDone: () => void;
}

export function CalendarStep({ titleId, onDone }: CalendarStepProps): ReactElement {
  const [name, setName] = useState('');
  const [url, setUrl] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const add = (event: FormEvent): void => {
    event.preventDefault();
    setBusy(true);
    setError(null);
    void ipc.connections.feedAdd(name, url).then((res) => {
      setBusy(false);
      if (!res.ok) {
        setError(res.error.message);
        return;
      }
      if (res.value.error) {
        setError(FEED_ERROR_COPY(name)[res.value.error] ?? null);
        return;
      }
      setUrl('');
      onDone();
    });
  };

  return (
    <main className={styles['page']} aria-labelledby={titleId}>
      <Panel as="section" material="glass" elevation={2} className={styles['pickerCard']}>
        <div className={styles['pickerHeader']}>
          <Orbit aria-hidden="true" size={24} className={styles['mark']} />
          <span className={styles['stepMeta']}>Step 3 of 3</span>
        </div>
        <h1 id={titleId} className={styles['title']}>
          Add a calendar
        </h1>
        <p className={styles['body']}>
          Optional. Paste a calendar link to see your day on the island. You can add it later in Settings.
        </p>
        <form className={styles['calendarForm']} onSubmit={add}>
          <Input label={CONNECTIONS_COPY.feedNameLabel} value={name} maxLength={60} autoComplete="off" onChange={(event) => setName(event.target.value)} />
          <Input
            label={CONNECTIONS_COPY.feedUrlLabel}
            hint={CONNECTIONS_COPY.feedUrlHint}
            type="password"
            value={url}
            autoComplete="off"
            spellCheck={false}
            onChange={(event) => setUrl(event.target.value)}
          />
          {error ? (
            <p role="alert" className={styles['emptyNote']}>
              {error}
            </p>
          ) : null}
          <div className={styles['pickerActions']}>
            <Button variant="ghost" onClick={onDone}>
              Skip
            </Button>
            <Button type="submit" variant="primary" disabled={busy || name.trim() === '' || url.trim() === ''}>
              {busy ? CONNECTIONS_COPY.adding : 'Add and finish'}
            </Button>
          </div>
        </form>
      </Panel>
    </main>
  );
}
