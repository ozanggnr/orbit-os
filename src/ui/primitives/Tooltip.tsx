import { cloneElement, useCallback, useEffect, useId, useRef, useState } from 'react';
import type { KeyboardEvent, ReactElement } from 'react';
import { DURATIONS_MS } from '../tokens/motion';
import styles from './Tooltip.module.css';

export interface TooltipProps {
  readonly content: string;
  /** One focusable element. It gets `aria-describedby`. */
  readonly children: ReactElement<{ 'aria-describedby'?: string }>;
  /** Forces the tooltip open (dev gallery). */
  readonly forceOpen?: boolean;
}

/** Hover opens after one `base` duration, focus opens at once. Esc dismisses (WCAG 1.4.13); hovering the tip keeps it. */
export function Tooltip({ content, children, forceOpen = false }: TooltipProps): ReactElement {
  const id = useId();
  const [open, setOpen] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  const clear = useCallback(() => clearTimeout(timer.current), []);
  useEffect(() => clear, [clear]);

  // Esc dismisses a hover-opened tooltip too (WCAG 1.4.13), wherever focus is.
  useEffect(() => {
    if (!open) return undefined;
    const onKey = (event: globalThis.KeyboardEvent): void => {
      if (event.key !== 'Escape') return;
      event.preventDefault(); // this Esc is used up: it must not close the overlay as well
      setOpen(false);
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [open]);

  const show = (delay: number): void => {
    clear();
    timer.current = setTimeout(() => setOpen(true), delay);
  };
  const hide = (): void => {
    clear();
    setOpen(false);
  };
  const onKeyDown = (event: KeyboardEvent): void => {
    if (event.key === 'Escape' && open) {
      event.stopPropagation();
      hide();
    }
  };

  return (
    <span
      className={styles['wrap']}
      onPointerEnter={() => show(DURATIONS_MS.base)}
      onPointerLeave={hide}
      onFocus={() => show(0)}
      onBlur={hide}
      onKeyDown={onKeyDown}
    >
      {cloneElement(children, {
        'aria-describedby': [children.props['aria-describedby'], id].filter(Boolean).join(' '),
      })}
      <span role="tooltip" id={id} className={styles['tip']} data-open={open || forceOpen}>
        {content}
      </span>
    </span>
  );
}
