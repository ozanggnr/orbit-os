import { useId } from 'react';
import type { ReactElement } from 'react';
import type { DemoState } from './cx';
import styles from './Switch.module.css';

export interface SwitchProps {
  readonly checked: boolean;
  readonly onCheckedChange: (checked: boolean) => void;
  readonly label: string;
  readonly description?: string;
  readonly disabled?: boolean;
  readonly demoState?: DemoState | undefined;
}

/** `role="switch"` on a native button: Space and Enter toggle it, a disabled switch leaves the tab order. */
export function Switch({ checked, onCheckedChange, label, description, disabled, demoState }: SwitchProps): ReactElement {
  const base = useId();
  const labelId = `${base}-label`;
  const descriptionId = `${base}-description`;
  return (
    <div className={styles['row']}>
      <button
        type="button"
        role="switch"
        className={styles['track']}
        aria-checked={checked}
        aria-labelledby={labelId}
        aria-describedby={description ? descriptionId : undefined}
        disabled={disabled}
        data-demo-state={demoState}
        onClick={() => onCheckedChange(!checked)}
      />
      <span className={styles['text']}>
        <span id={labelId} className={styles['label']}>
          {label}
        </span>
        {description ? (
          <span id={descriptionId} className={styles['description']}>
            {description}
          </span>
        ) : null}
      </span>
    </div>
  );
}
