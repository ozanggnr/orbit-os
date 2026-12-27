import type { ReactElement } from 'react';
import styles from './Kbd.module.css';

export interface KbdProps {
  /** Key combination such as `Ctrl+Alt+Space`; each part renders as its own key. */
  readonly keys: string;
}

export function Kbd({ keys }: KbdProps): ReactElement {
  return (
    <span className={styles['group']}>
      {keys.split('+').map((part, index) => (
        <kbd key={`${part}-${index}`} className={styles['kbd']}>
          {part}
        </kbd>
      ))}
    </span>
  );
}
