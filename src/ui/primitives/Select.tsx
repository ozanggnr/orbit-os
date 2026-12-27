import type { ReactElement } from 'react';
import { ChevronDown } from '../icons';
import { cx } from './cx';
import type { DemoState } from './cx';
import { Field } from './Field';
import styles from './Field.module.css';

export interface SelectOption<T extends string> {
  readonly value: T;
  readonly label: string;
  readonly disabled?: boolean;
}

export interface SelectProps<T extends string> {
  readonly label: string;
  readonly value: T;
  readonly options: readonly SelectOption<T>[];
  readonly onValueChange: (value: T) => void;
  readonly hint?: string;
  readonly error?: string;
  readonly disabled?: boolean;
  readonly demoState?: DemoState | undefined;
}

/** Native `<select>`: keyboard, typeahead and screen-reader behavior come from the platform. */
export function Select<T extends string>({
  label,
  value,
  options,
  onValueChange,
  hint,
  error,
  disabled,
  demoState,
}: SelectProps<T>): ReactElement {
  return (
    <Field label={label} hint={hint} error={error}>
      {({ controlId, describedBy, invalid }) => (
        <span className={styles['selectWrap']}>
          <select
            id={controlId}
            className={cx(styles['control'], styles['select'])}
            value={value}
            disabled={disabled}
            aria-describedby={describedBy}
            aria-invalid={invalid || undefined}
            data-demo-state={demoState}
            onChange={(event) => onValueChange(event.target.value as T)}
          >
            {options.map((option) => (
              <option key={option.value} value={option.value} disabled={option.disabled}>
                {option.label}
              </option>
            ))}
          </select>
          <ChevronDown aria-hidden="true" size={16} className={styles['chevron']} />
        </span>
      )}
    </Field>
  );
}
