// Thin top status strip: live clock, provider status dots, and Settings button.
import { useEffect, useState } from 'react';
import type { ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import { useMinuteNow } from '../../shared/useMinuteNow';
import type { ProviderStatusEntry } from '../../ipc/generated';
import { Settings } from '../../ui/icons';
import { IconButton } from '../../ui/primitives';
import styles from './ShellLayout.module.css';

export interface TopStatusStripProps {
  readonly onOpenSettings: () => void;
}


function useClockLabel(): string {
  const format = (): string => {
    const now = new Date();
    const date = now.toLocaleDateString([], { weekday: 'short', month: 'short', day: 'numeric' });
    const time = now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    return `${date} · ${time}`;
  };
  useMinuteNow();
  return format();
}

function useProviderStatuses(): readonly ProviderStatusEntry[] {
  const [entries, setEntries] = useState<readonly ProviderStatusEntry[]>([]);
  useEffect(() => {
    let active = true;
    let unlisten = (): void => undefined;

    void ipc.events
      .onProviderStatus((event) => {
        if (!active || !event.ok) return;
        setEntries((current) => {
          const exists = current.some((e) => e.providerId === event.value.providerId);
          return exists
            ? current.map((e) => (e.providerId === event.value.providerId ? event.value : e))
            : [...current, event.value];
        });
      })
      .then((stop) => {
        if (active) unlisten = stop;
        else stop();
      })
      .catch(() => undefined);

    void ipc.providers.status().then((result) => {
      if (active && result.ok) setEntries(result.value);
    });

    return () => {
      active = false;
      unlisten();
    };
  }, []);
  return entries;
}

export function TopStatusStrip({ onOpenSettings }: TopStatusStripProps): ReactElement {
  const clockLabel = useClockLabel();
  const statuses = useProviderStatuses();

  return (
    <header className={styles['topStrip']} aria-label="Status">
      <span className={styles['clock']}>{clockLabel}</span>
      <div className={styles['statusDots']} aria-label="Provider status">
        {statuses.map((entry) => (
          <span key={entry.providerId} className={styles['providerDot']}>
            <span className={styles['dot']} data-state={entry.status.state} aria-hidden="true" />
            <span>{entry.name}</span>
          </span>
        ))}
      </div>
      <div className={styles['topActions']}>
        <IconButton icon={Settings} label="Settings" onClick={onOpenSettings} />
      </div>
    </header>
  );
}
