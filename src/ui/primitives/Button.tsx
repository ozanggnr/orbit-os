import { forwardRef } from 'react';
import type { ButtonHTMLAttributes, ReactElement, ReactNode } from 'react';
import styles from './Button.module.css';
import { cx } from './cx';
import type { DemoState } from './cx';

export type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger';
export type ButtonSize = 'sm' | 'md';

export interface ButtonProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'type'> {
  readonly variant?: ButtonVariant;
  readonly size?: ButtonSize;
  readonly icon?: ReactNode;
  readonly type?: 'button' | 'submit';
  readonly demoState?: DemoState | undefined;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant = 'secondary', size = 'md', icon, type = 'button', demoState, className, children, ...rest },
  ref,
): ReactElement {
  return (
    <button
      {...rest}
      ref={ref}
      type={type}
      className={cx(styles['button'], className)}
      data-variant={variant}
      data-size={size}
      data-demo-state={demoState}
    >
      {icon}
      {children}
    </button>
  );
});
