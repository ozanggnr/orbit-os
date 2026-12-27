// The opt-in active app in the collapsed pill (UI-3b, ADR-0035): the icon and display name of the app in front.
// The name comes from the program file name in Rust, never from a window title. With the setting off Rust sends
// nothing, so this renders nothing and holds no icon.
import { useEffect, useState } from 'react';
import type { ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import type { ActiveApp_Serialize as ActiveApp } from '../../ipc/generated';
import { AppImage } from '../../shared/appImage/AppImage';
import styles from './Island.module.css';

/** The app in front, or null. Listens first, then reads, so a change between the two is not lost. */
export function useActiveApp(): ActiveApp | null {
  const [app, setApp] = useState<ActiveApp | null>(null);
  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    void ipc.events
      .onActiveAppChanged((res) => {
        if (active && res.ok) setApp(res.value);
      })
      .then((stop) => {
        if (active) unlisten = stop;
        else stop();
      });
    void ipc.activeApp.get().then((res) => {
      if (active && res.ok) setApp((current) => current ?? res.value);
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);
  return app;
}

async function activeIconBytes(key: string): Promise<Uint8Array<ArrayBuffer> | null> {
  const res = await ipc.activeApp.icon(key);
  return res.ok && res.value.byteLength > 0 ? res.value : null;
}

export interface ActiveAppChipProps {
  readonly app: ActiveApp;
}

export function ActiveAppChip({ app }: ActiveAppChipProps): ReactElement {
  return (
    <span className={styles['pillApp']} data-testid="island-active-app">
      {app.iconKey === null ? null : (
        <AppImage source="active" id={app.iconKey} loadBytes={activeIconBytes} size={16} className={styles['pillAppIcon']} />
      )}
      <span className={styles['pillAppName']}>{app.name}</span>
    </span>
  );
}
