import { useId } from 'react';
import type { ReactElement, ReactNode } from 'react';
import styles from './Field.module.css';

export interface FieldProps {
  readonly label: string;
  readonly hint?: string | undefined;
  readonly error?: string | undefined;
  /** Receives the ids to wire the control to its label and messages. */
  readonly children: (ids: FieldIds) => ReactNode;
}

export interface FieldIds {
  readonly controlId: string;
  /** `aria-describedby` value, or undefined when there is no hint or error. */
  readonly describedBy: string | undefined;
  readonly invalid: boolean;
}

export function Field({ label, hint, error, children }: FieldProps): ReactElement {
  const base = useId();
  const controlId = `${base}-control`;
  const hintId = `${base}-hint`;
  const errorId = `${base}-error`;
  const describedBy = [hint ? hintId : null, error ? errorId : null].filter(Boolean).join(' ') || undefined;
  return (
    <div className={styles['field']}>
      <label htmlFor={controlId} className={styles['label']}>
        {label}
      </label>
      {children({ controlId, describedBy, invalid: Boolean(error) })}
      {hint ? (
        <span id={hintId} className={styles['hint']}>
          {hint}
        </span>
      ) : null}
      {error ? (
        <span id={errorId} className={styles['error']}>
          {error}
        </span>
      ) : null}
    </div>
  );
}
