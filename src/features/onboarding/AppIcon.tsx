// Lazy-loaded app icon for visible picker & settings rows (IntersectionObserver + ipc.icons.get).
// Falls back to a deterministic monogram badge (P1-9) when extraction is pending or no icon exists.
import type { ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import type { IconRef } from '../../ipc/generated';
import { AppImage } from '../../shared/appImage/AppImage';
import { Monitor } from '../../ui/icons';
import { appMonogram } from '../../ui/monogram';
import styles from './AppIcon.module.css';

async function iconBytes(key: string): Promise<Uint8Array<ArrayBuffer> | null> {
  const result = await ipc.icons.get(key);
  return result.ok && result.value.byteLength > 0 ? result.value : null;
}

export interface AppIconProps {
  readonly icon: IconRef;
  /** App title used for the deterministic monogram fallback when no app icon is available. */
  readonly label?: string | undefined;
  readonly className?: string | undefined;
}

export function AppIcon({ icon, label, className }: AppIconProps): ReactElement {
  const mono = label ? appMonogram(label) : null;
  const fallback =
    mono !== null ? (
      <span className={styles['monogram']} data-letters={mono.letters} data-tone={mono.tone} aria-hidden="true" />
    ) : (
      <Monitor size={20} />
    );
  return (
    <span className={className} aria-hidden="true">
      {icon.kind === 'app' ? (
        <AppImage source="app" id={icon.id} loadBytes={iconBytes} size={24} className={styles['image']} placeholder={fallback} lazy />
      ) : (
        fallback
      )}
    </span>
  );
}
