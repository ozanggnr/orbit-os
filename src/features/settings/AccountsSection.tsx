// Settings -> Accounts section for read-only Google Calendar and Tasks (M9, ADR-0027, ADR-0028).
// Strictly uses ADR-0028 tokens and primitives: sentence-case headings, violet only on primary
// CTAs and focus, inline Disconnect confirmation, and zero raw Google errors or secrets.
import { useCallback, useEffect, useState } from 'react';
import { useMinuteNow } from '../../shared/useMinuteNow';
import type { ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import type { GoogleStatusSnapshot } from '../../ipc/generated';
import { Calendar, CircleAlert, CircleCheck, RefreshCw } from '../../ui/icons';
import { Button, Switch } from '../../ui/primitives';
import { formatLastUpdated } from '../google/agendaHelpers';
import { ACCOUNTS_COPY, CONNECTIONS_COPY, GOOGLE_ERROR_COPY } from '../google/copy';
import { FeedsPanel } from './FeedsPanel';
import { GoogleClientPanel } from './GoogleClientPanel';
import { RemoveAllConnections } from './RemoveAllConnections';
import styles from './Settings.module.css';

function useGoogleStatus(): {
  readonly status: GoogleStatusSnapshot | null;
  readonly busy: boolean;
  readonly localError: string | null;
  readonly run: (action: () => Promise<{ readonly ok: true; readonly value: GoogleStatusSnapshot } | { readonly ok: false; readonly error: { readonly message: string } }>) => Promise<void>;
} {
  const [status, setStatus] = useState<GoogleStatusSnapshot | null>(null);
  const [busy, setBusy] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    void ipc.google.status().then((res) => {
      if (!active) return;
      if (res.ok) setStatus(res.value);
      else setLocalError(res.error.message);
    });
    void ipc.events
      .onGoogleStatusChanged((res) => {
        if (active && res.ok) {
          setStatus(res.value);
          setLocalError(null);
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

  const run = useCallback(
    async (
      action: () => Promise<
        | { readonly ok: true; readonly value: GoogleStatusSnapshot }
        | { readonly ok: false; readonly error: { readonly message: string } }
      >,
    ): Promise<void> => {
      setBusy(true);
      setLocalError(null);
      const res = await action();
      setBusy(false);
      if (res.ok) setStatus(res.value);
      else setLocalError(res.error.message);
    },
    [],
  );

  return { status, busy, localError, run };
}

interface ConnectedDetailsProps {
  readonly status: GoogleStatusSnapshot;
  readonly busy: boolean;
  readonly confirmingDisconnect: boolean;
  readonly onRefresh: () => void;
  readonly onAskDisconnect: () => void;
  readonly onConfirmDisconnect: () => void;
  readonly onCancelDisconnect: () => void;
  readonly onToggleCalendar: (calendarId: string) => void;
  readonly onToggleDeclined: (next: boolean) => void;
  readonly onToggleTaskEditing: (next: boolean) => void;
  readonly onReconnectReadOnly: () => void;
}

function ConnectedDetails({
  status,
  busy,
  confirmingDisconnect,
  onRefresh,
  onAskDisconnect,
  onConfirmDisconnect,
  onCancelDisconnect,
  onToggleCalendar,
  onToggleDeclined,
  onToggleTaskEditing,
  onReconnectReadOnly,
}: ConnectedDetailsProps): ReactElement {
  const nowMs = useMinuteNow();
  const updatedText = formatLastUpdated(status.lastUpdatedMs, nowMs);

  return (
    <div className={styles['accountBody']} data-testid="google-connected">
      <div className={styles['row']}>
        <span className={styles['appRowLabel']}>
          <CircleCheck size={16} aria-hidden="true" className={styles['statusOkIcon']} />
          <span className={styles['label']}>{status.accountLabel ?? ACCOUNTS_COPY.connectedFallback}</span>
          <span className={styles['note']}>{updatedText}</span>
        </span>
        <div className={styles['rowActions']}>
          <Button
            size="sm"
            variant="secondary"
            icon={<RefreshCw size={14} aria-hidden="true" />}
            disabled={busy}
            onClick={onRefresh}
          >
            {busy ? ACCOUNTS_COPY.refreshingButton : ACCOUNTS_COPY.refreshButton}
          </Button>
          {!confirmingDisconnect ? (
            <Button size="sm" variant="ghost" disabled={busy} onClick={onAskDisconnect}>
              {ACCOUNTS_COPY.disconnectButton}
            </Button>
          ) : null}
        </div>
      </div>

      {status.stale ? (
        <p role="status" className={styles['capNotice']}>
          {ACCOUNTS_COPY.staleBanner}
        </p>
      ) : null}

      {confirmingDisconnect ? (
        <div className={styles['confirmBox']} role="region" aria-label="Disconnect confirmation">
          <p className={styles['note']}>{ACCOUNTS_COPY.disconnectConfirmTitle}</p>
          <div className={styles['rowActions']}>
            <Button size="sm" variant="danger" disabled={busy} onClick={onConfirmDisconnect}>
              {ACCOUNTS_COPY.disconnectConfirmButton}
            </Button>
            <Button size="sm" variant="ghost" disabled={busy} onClick={onCancelDisconnect}>
              {ACCOUNTS_COPY.disconnectCancelButton}
            </Button>
          </div>
        </div>
      ) : null}

      <div className={styles['field']}>
        <span className={styles['label']}>{ACCOUNTS_COPY.calendarsHeading}</span>
        {status.calendars.length === 0 ? (
          <p className={styles['note']}>{ACCOUNTS_COPY.calendarsEmpty}</p>
        ) : (
          <ul className={styles['list']} aria-label={ACCOUNTS_COPY.calendarsHeading}>
            {status.calendars.map((cal) => {
              const checked = status.selectedCalendarIds.includes(cal.id);
              return (
                <li key={cal.id} className={styles['row']}>
                  <label className={styles['accountCheckLabel']}>
                    <input
                      type="checkbox"
                      className={styles['accountCheck']}
                      checked={checked}
                      disabled={busy}
                      onChange={() => onToggleCalendar(cal.id)}
                    />
                    <span>{cal.name}</span>
                    {cal.primary ? <span className={styles['accountTag']}>{ACCOUNTS_COPY.primaryBadge}</span> : null}
                  </label>
                </li>
              );
            })}
          </ul>
        )}
      </div>

      <Switch
        label={ACCOUNTS_COPY.showDeclinedLabel}
        checked={status.showDeclined}
        disabled={busy}
        onCheckedChange={onToggleDeclined}
      />

      <Switch
        label={ACCOUNTS_COPY.editTasksLabel}
        description={ACCOUNTS_COPY.editTasksDescription}
        checked={status.taskEditing}
        disabled={busy}
        onCheckedChange={onToggleTaskEditing}
      />
      {status.taskEditing && !status.tasksWriteGranted ? (
        <p role="status" className={styles['capNotice']} data-testid="task-editing-not-granted">
          {ACCOUNTS_COPY.editTasksNotGranted}
        </p>
      ) : null}
      {!status.taskEditing && status.tasksWriteGranted ? (
        <div className={styles['row']} data-testid="task-editing-reconnect">
          <span className={styles['note']}>{ACCOUNTS_COPY.readOnlyReconnectHint}</span>
          <Button size="sm" variant="secondary" disabled={busy} onClick={onReconnectReadOnly}>
            {ACCOUNTS_COPY.readOnlyReconnectButton}
          </Button>
        </div>
      ) : null}
    </div>
  );
}

export function AccountsSection(): ReactElement {
  const { status, busy, localError, run } = useGoogleStatus();
  const [confirmingDisconnect, setConfirmingDisconnect] = useState(false);
  const [refreshKey, setRefreshKey] = useState(0);
  const showStatus = (next: GoogleStatusSnapshot): void => void run(() => Promise.resolve({ ok: true as const, value: next }));
  const afterRemoveAll = (): void => {
    setRefreshKey((key) => key + 1);
    void run(() => ipc.google.status());
  };

  const errorMessage = localError ?? (status?.error ? GOOGLE_ERROR_COPY[status.error] : null);

  const handleToggleCalendar = (calendarId: string): void => {
    if (!status) return;
    const exists = status.selectedCalendarIds.includes(calendarId);
    const next = exists
      ? status.selectedCalendarIds.filter((id) => id !== calendarId)
      : [...status.selectedCalendarIds, calendarId];
    void run(() => ipc.google.setCalendars(next, status.showDeclined));
  };

  const handleToggleDeclined = (next: boolean): void => {
    if (!status) return;
    void run(() => ipc.google.setCalendars(status.selectedCalendarIds, next));
  };

  const handleToggleTaskEditing = (next: boolean): void => {
    void run(() => ipc.google.setTaskEditing(next));
  };

  // Google keeps the broader permission on the token until the user signs in again, so "read-only" means
  // forgetting the token and asking for the read-only scopes only.
  const handleReconnectReadOnly = (): void => {
    void run(async () => {
      const gone = await ipc.google.disconnect();
      return gone.ok ? ipc.google.connectStart() : gone;
    });
  };

  const handleConfirmDisconnect = (): void => {
    setConfirmingDisconnect(false);
    void run(() => ipc.google.disconnect());
  };

  return (
    <div className={styles['section']} data-testid="settings-accounts-section">
      <h2 id="settings-accounts" className={styles['heading']}>
        {ACCOUNTS_COPY.heading}
      </h2>

      <p className={styles['note']}>{CONNECTIONS_COPY.intro}</p>

      <div className={styles['accountHeader']}>
        <span className={styles['appRowLabel']}>
          <Calendar size={16} aria-hidden="true" />
          <h3 className={styles['subheading']}>{CONNECTIONS_COPY.googleHeading}</h3>
        </span>
        <p className={styles['note']}>{ACCOUNTS_COPY.scopeNote}</p>
      </div>

      {errorMessage ? (
        <p role="alert" className={styles['error']}>
          {errorMessage}
        </p>
      ) : null}

      {status === null ? (
        <p className={styles['note']}>Checking account status…</p>
      ) : status.state === 'notConfigured' ? (
        <div className={styles['field']} data-testid="google-not-configured">
          <span className={styles['label']}>{ACCOUNTS_COPY.notConfiguredTitle}</span>
          <p className={styles['note']}>{ACCOUNTS_COPY.notConfiguredHint}</p>
          <GoogleClientPanel onStatus={showStatus} refreshKey={refreshKey} />
        </div>
      ) : status.state === 'disconnected' ? (
        <div className={styles['row']} data-testid="google-disconnected">
          <span className={styles['note']}>{ACCOUNTS_COPY.disconnectedTitle}</span>
          <Button
            size="sm"
            variant="primary"
            disabled={busy}
            onClick={() => void run(() => ipc.google.connectStart())}
          >
            {ACCOUNTS_COPY.connectButton}
          </Button>
        </div>
      ) : status.state === 'connecting' ? (
        <div className={styles['row']} data-testid="google-connecting">
          <span className={styles['note']}>{ACCOUNTS_COPY.connectingStatus}</span>
          <Button
            size="sm"
            variant="secondary"
            disabled={busy}
            onClick={() => void run(() => ipc.google.connectCancel())}
          >
            {ACCOUNTS_COPY.cancelButton}
          </Button>
        </div>
      ) : status.state === 'reauthNeeded' ? (
        <div className={styles['accountBody']} data-testid="google-reauth">
          <p className={styles['note']}>{CONNECTIONS_COPY.reconnectHint}</p>
          <div className={styles['row']}>
            <span className={styles['appRowLabel']}>
              <CircleAlert size={16} aria-hidden="true" className={styles['statusWarnIcon']} />
              <span className={styles['label']}>{CONNECTIONS_COPY.reconnectTitle}</span>
            </span>
            <div className={styles['rowActions']}>
              <Button
                size="sm"
                variant="primary"
                disabled={busy}
                onClick={() => void run(() => ipc.google.connectStart())}
              >
                {ACCOUNTS_COPY.reconnectButton}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                onClick={() => void run(() => ipc.google.disconnect())}
              >
                {ACCOUNTS_COPY.disconnectButton}
              </Button>
            </div>
          </div>
        </div>
      ) : status.state === 'error' ? (
        <div className={styles['row']} data-testid="google-error">
          <span className={styles['note']}>{ACCOUNTS_COPY.disconnectedTitle}</span>
          {status.error === 'keychainCleanupFailed' ? (
            <Button
              size="sm"
              variant="danger"
              disabled={busy}
              onClick={() => void run(() => ipc.google.disconnect())}
            >
              {ACCOUNTS_COPY.retryDisconnectButton}
            </Button>
          ) : (
            <Button
              size="sm"
              variant="primary"
              disabled={busy}
              onClick={() => void run(() => ipc.google.connectStart())}
            >
              {ACCOUNTS_COPY.retryButton}
            </Button>
          )}
        </div>
      ) : (
        <ConnectedDetails
          status={status}
          busy={busy}
          confirmingDisconnect={confirmingDisconnect}
          onRefresh={() => void run(() => ipc.google.refreshNow())}
          onAskDisconnect={() => setConfirmingDisconnect(true)}
          onConfirmDisconnect={handleConfirmDisconnect}
          onCancelDisconnect={() => setConfirmingDisconnect(false)}
          onToggleCalendar={handleToggleCalendar}
          onToggleDeclined={handleToggleDeclined}
          onToggleTaskEditing={handleToggleTaskEditing}
          onReconnectReadOnly={handleReconnectReadOnly}
        />
      )}

      {status !== null && status.state !== 'notConfigured' ? (
        <GoogleClientPanel onStatus={showStatus} refreshKey={refreshKey} />
      ) : null}

      <FeedsPanel refreshKey={refreshKey} />
      <RemoveAllConnections onDone={afterRemoveAll} />
    </div>
  );
}
