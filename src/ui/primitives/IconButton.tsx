import { forwardRef } from 'react';
import type { ReactElement } from 'react';
import { Button } from './Button';
import type { ButtonProps } from './Button';
import styles from './Button.module.css';
import { cx } from './cx';
import { Tooltip } from './Tooltip';
import type { LucideIcon } from '../icons';

export interface IconButtonProps extends Omit<ButtonProps, 'icon' | 'children' | 'aria-label'> {
  readonly icon: LucideIcon;
  /** Accessible name and tooltip text. Required: an icon alone has no name. */
  readonly label: string;
  readonly tooltip?: boolean;
}

export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(function IconButton(
  { icon: Icon, label, tooltip = true, className, variant = 'ghost', ...rest },
  ref,
): ReactElement {
  const button = (
    <Button {...rest} ref={ref} variant={variant} className={cx(styles['iconOnly'], className)} aria-label={label}>
      <Icon aria-hidden="true" size={16} />
    </Button>
  );
  return tooltip ? <Tooltip content={label}>{button}</Tooltip> : button;
});
