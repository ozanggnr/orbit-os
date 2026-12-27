import { forwardRef } from 'react';
import type { InputHTMLAttributes, ReactElement, TextareaHTMLAttributes } from 'react';
import { cx } from './cx';
import type { DemoState } from './cx';
import { Field } from './Field';
import styles from './Field.module.css';

export interface InputProps extends Omit<InputHTMLAttributes<HTMLInputElement>, 'id' | 'aria-label'> {
  readonly label: string;
  readonly hint?: string;
  readonly error?: string;
  readonly demoState?: DemoState | undefined;
}

export const Input = forwardRef<HTMLInputElement, InputProps>(function Input(
  { label, hint, error, demoState, className, ...rest },
  ref,
): ReactElement {
  return (
    <Field label={label} hint={hint} error={error}>
      {({ controlId, describedBy, invalid }) => (
        <input
          {...rest}
          ref={ref}
          id={controlId}
          className={cx(styles['control'], className)}
          aria-describedby={describedBy}
          aria-invalid={invalid || undefined}
          data-demo-state={demoState}
        />
      )}
    </Field>
  );
});

export interface TextAreaProps extends Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, 'id' | 'aria-label'> {
  readonly label: string;
  readonly hint?: string;
  readonly error?: string | undefined;
}

export function TextArea({ label, hint, error, className, ...rest }: TextAreaProps): ReactElement {
  return (
    <Field label={label} hint={hint} error={error}>
      {({ controlId, describedBy, invalid }) => (
        <textarea
          {...rest}
          id={controlId}
          className={cx(styles['control'], styles['area'], className)}
          aria-describedby={describedBy}
          aria-invalid={invalid || undefined}
        />
      )}
    </Field>
  );
}
