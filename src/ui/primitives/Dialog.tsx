import { AnimatePresence, motion } from 'framer-motion';
import { useEffect, useId, useRef } from 'react';
import type { KeyboardEvent, ReactElement, ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { enterFocus, restoreFocus, trapTab } from '../a11y/focus';
import { useReducedMotion } from '../styles/appearance';
import { tween } from '../tokens/motion';
import styles from './Dialog.module.css';

export interface DialogProps {
  readonly open: boolean;
  readonly onClose: () => void;
  readonly title: string;
  readonly description?: string;
  readonly children?: ReactNode;
  /** Buttons, right-aligned. */
  readonly footer?: ReactNode;
  /** When false, Esc and a click on the scrim do nothing (a decision the user must make). */
  readonly dismissible?: boolean;
}

const APP_ROOT_ID = 'root';
const SCALE_FROM = 0.97;

/** Open dialogs; `inert` comes off the app only when the last one closes. */
let openDialogs = 0;

/** Modal dialog: focus moves in, Tab is trapped, Esc closes, focus returns to what opened it, the app behind is inert. */
export function Dialog({ open, onClose, title, description, children, footer, dismissible = true }: DialogProps): ReactElement {
  const id = useId();
  const reduced = useReducedMotion();
  const dialogRef = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (!open) return undefined;
    const appRoot = document.getElementById(APP_ROOT_ID);
    openDialogs += 1;
    appRoot?.setAttribute('inert', '');
    if (dialogRef.current) opener.current = enterFocus(dialogRef.current);
    return () => {
      openDialogs -= 1;
      if (openDialogs === 0) appRoot?.removeAttribute('inert');
      restoreFocus(opener.current);
      opener.current = null;
    };
  }, [open]);

  const onKeyDown = (event: KeyboardEvent): void => {
    if (event.key === 'Escape' && dismissible) {
      event.stopPropagation();
      onClose();
      return;
    }
    if (dialogRef.current) trapTab(event, dialogRef.current);
  };

  return createPortal(
    <AnimatePresence>
      {open ? (
        <motion.div
          className={styles['scrim']}
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={tween('base')}
          onPointerDown={(event) => {
            if (dismissible && event.target === event.currentTarget) onClose();
          }}
        >
          <motion.div
            ref={dialogRef}
            role="dialog"
            aria-modal="true"
            aria-labelledby={`${id}-title`}
            aria-describedby={description ? `${id}-description` : undefined}
            tabIndex={-1}
            className={styles['dialog']}
            initial={reduced ? { opacity: 0 } : { opacity: 0, scale: SCALE_FROM }}
            animate={{ opacity: 1, scale: 1 }}
            exit={reduced ? { opacity: 0 } : { opacity: 0, scale: SCALE_FROM }}
            transition={tween('base', 'decelerate')}
            onKeyDown={onKeyDown}
          >
            <h2 id={`${id}-title`} className={styles['title']}>
              {title}
            </h2>
            {description ? (
              <p id={`${id}-description`} className={styles['description']}>
                {description}
              </p>
            ) : null}
            {children}
            {footer ? <div className={styles['footer']}>{footer}</div> : null}
          </motion.div>
        </motion.div>
      ) : null}
    </AnimatePresence>,
    document.body,
  );
}
