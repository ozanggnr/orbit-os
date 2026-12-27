// Settings > Connections > Google: the user's own OAuth client (UI-7a, ADR-0036). The client secret is
// write-only: it goes to Rust once and never comes back. Console pages open by name, never by address.
import { useCallback, useEffect, useRef, useState } from 'react';
import type { FormEvent, ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import type { ConsolePage, GoogleClientInfo_Serialize as GoogleClientInfo, GoogleStatusSnapshot } from '../../ipc/generated';
import { ChevronDown, ExternalLink } from '../../ui/icons';
import { Button, Input } from '../../ui/primitives';
import { CONNECTIONS_COPY } from '../google/copy';
import styles from './Settings.module.css';

export interface GoogleClientPanelProps {
  readonly onStatus: (status: GoogleStatusSnapshot) => void;
  /** Bumped by the parent when the status changed elsewhere (for example after Remove all). */
  readonly refreshKey: number;
}

function SetupGuide(): ReactElement {
  const [open, setOpen] = useState(false);
  const firstStep = useRef<HTMLButtonElement | null>(null);
  useEffect(() => {
    if (open) firstStep.current?.focus();
  }, [open]);
  const openPage = (page: ConsolePage): void => {
    void ipc.connections.googleConsoleOpen(page);
  };
  return (
    <div className={styles['guide']}>
      <button
        type="button"
        className={styles['guideToggle']}
        aria-expanded={open}
        aria-controls="google-setup-steps"
        onClick={() => setOpen((value) => !value)}
      >
        <ChevronDown size={16} aria-hidden="true" data-open={open} className={styles['guideChevron']} />
        {open ? CONNECTIONS_COPY.guideToggleHide : CONNECTIONS_COPY.guideToggleShow}
      </button>
      {open ? (
        <div id="google-setup-steps" className={styles['guideBody']}>
          <p className={styles['note']}>{CONNECTIONS_COPY.guideIntro}</p>
          <ol className={styles['guideList']}>
            {CONNECTIONS_COPY.guideSteps.map((step, index) => (
              <li key={step.page} className={styles['guideStep']}>
                <span>{step.text}</span>
                <Button
                  ref={index === 0 ? firstStep : undefined}
                  size="sm"
                  variant="secondary"
                  icon={<ExternalLink size={14} aria-hidden="true" />}
                  onClick={() => openPage(step.page as ConsolePage)}
                >
                  {step.button}
                </Button>
              </li>
            ))}
          </ol>
          <p className={styles['note']}>{CONNECTIONS_COPY.guideNote}</p>
        </div>
      ) : null}
    </div>
  );
}

export function GoogleClientPanel({ onStatus, refreshKey }: GoogleClientPanelProps): ReactElement | null {
  const [info, setInfo] = useState<GoogleClientInfo | null>(null);
  const [editing, setEditing] = useState(false);
  const [clientId, setClientId] = useState('');
  const [secret, setSecret] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback((): Promise<void> => {
    return ipc.connections.googleClientInfo().then((res) => {
      if (res.ok) setInfo(res.value);
    });
  }, []);
  useEffect(() => {
    let active = true;
    void ipc.connections.googleClientInfo().then((res) => {
      if (active && res.ok) setInfo(res.value);
    });
    return () => {
      active = false;
    };
  }, [refreshKey]);

  const finish = async (res: Awaited<ReturnType<typeof ipc.connections.googleClientSave>>): Promise<void> => {
    setBusy(false);
    if (!res.ok) {
      setError(res.error.message);
      return;
    }
    setSecret('');
    setClientId('');
    setEditing(false);
    onStatus(res.value);
    await load();
  };

  const save = (event: FormEvent): void => {
    event.preventDefault();
    setBusy(true);
    setError(null);
    void ipc.connections.googleClientSave(clientId.trim(), secret).then(finish);
  };
  const remove = (): void => {
    setBusy(true);
    setError(null);
    void ipc.connections.googleClientRemove().then(finish);
  };

  if (info === null) return null;
  const showForm = info.source === 'none' || editing;
  return (
    <div className={styles['accountBody']} data-testid="google-client-panel">
      {showForm ? (
        <>
          <SetupGuide />
          <form className={styles['clientForm']} onSubmit={save}>
            <Input
              label={CONNECTIONS_COPY.clientIdLabel}
              hint={CONNECTIONS_COPY.clientIdHint}
              value={clientId}
              autoComplete="off"
              spellCheck={false}
              onChange={(event) => setClientId(event.target.value)}
            />
            <Input
              label={CONNECTIONS_COPY.clientSecretLabel}
              hint={info.hasSecret ? CONNECTIONS_COPY.clientSecretSaved : CONNECTIONS_COPY.clientSecretHint}
              type="password"
              value={secret}
              autoComplete="off"
              spellCheck={false}
              onChange={(event) => setSecret(event.target.value)}
            />
            <div className={styles['rowActions']}>
              <Button type="submit" size="sm" variant="primary" disabled={busy || clientId.trim() === '' || secret === ''}>
                {CONNECTIONS_COPY.saveClient}
              </Button>
              {editing ? (
                <Button size="sm" variant="ghost" disabled={busy} onClick={() => setEditing(false)}>
                  {CONNECTIONS_COPY.cancel}
                </Button>
              ) : null}
            </div>
          </form>
        </>
      ) : (
        <div className={styles['row']}>
          <span className={styles['note']}>
            {CONNECTIONS_COPY.clientIdLabel}: {info.clientId ?? ''}
          </span>
          {info.source === 'saved' ? (
            <div className={styles['rowActions']}>
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => setEditing(true)}>
                {CONNECTIONS_COPY.replaceClient}
              </Button>
              <Button size="sm" variant="ghost" disabled={busy} onClick={remove}>
                {CONNECTIONS_COPY.removeClient}
              </Button>
            </div>
          ) : null}
        </div>
      )}
      {error ? (
        <p role="alert" className={styles['error']}>
          {error}
        </p>
      ) : null}
    </div>
  );
}
