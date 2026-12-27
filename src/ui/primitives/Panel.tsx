import { forwardRef } from 'react';
import type { HTMLAttributes, ReactElement } from 'react';
import { cx } from './cx';
import styles from './Panel.module.css';

export interface PanelProps extends HTMLAttributes<HTMLElement> {
  /** `flat`: opaque surface. `glass`: translucent material fill (native material arrives in M6). */
  readonly material?: 'flat' | 'glass';
  /** Blurs what is behind. Use on at most one panel per view. */
  readonly blur?: boolean;
  readonly elevation?: 0 | 1 | 2 | 3;
  readonly padded?: boolean;
  readonly as?: 'div' | 'section' | 'aside' | 'article';
}

export const Panel = forwardRef<HTMLElement, PanelProps>(function Panel(
  { material = 'flat', blur = false, elevation = 0, padded = true, as: Tag = 'div', className, ...rest },
  ref,
): ReactElement {
  return (
    <Tag
      {...rest}
      ref={ref as never}
      className={cx(styles['panel'], className)}
      data-material={material}
      data-blur={blur}
      data-elevation={elevation}
      data-padded={padded}
    />
  );
});
