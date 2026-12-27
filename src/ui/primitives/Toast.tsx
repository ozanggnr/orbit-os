import { AnimatePresence, motion } from 'framer-motion';
import { useEffect, useRef } from 'react';
import type { ReactElement } from 'react';
import { useToastStore } from '../../state/toast.store';
import type { Toast as ToastData, ToastTone } from '../../state/toast.store';
import { CircleAlert, CircleCheck, Info, TriangleAlert, X } from '../icons';
import type { LucideIcon } from '../icons';
import { TOAST_DISMISS_MS, isKeyboardModality, toastLifetimeMs, trackInputModality } from '../a11y/toastTiming';
import { useReducedMotion } from '../styles/appearance';
import { tween } from '../tokens/motion';
import { IconButton } from './IconButton';
import styles from './Toast.module.css';

export { TOAST_DISMISS_MS };
const RISE_PX = 8;

const ICONS: Readonly<Record<ToastTone, LucideIcon>> = {
  neutral: Info,
  success: CircleCheck,
  warning: TriangleAlert,
  danger: CircleAlert,
};

function ToastItem({ toast }: { readonly toast: ToastData }): ReactElement {
  const dismiss = useToastStore((state) => state.dismiss);
  const reduced = useReducedMotion();
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const Icon = ICONS[toast.tone];

  const hovered = useRef(false);
  const focused = useRef(false);

  const start = (): void => {
    clearTimeout(timer.current);
    // Hover or focus pauses the timer; errors and keyboard users' notices stay until dismissed (WCAG 2.2.1).
    const lifetime = toastLifetimeMs(toast.tone, isKeyboardModality());
    if (lifetime === null || hovered.current || focused.current) return;
    timer.current = setTimeout(() => dismiss(toast.id), lifetime);
  };
  const pause = (): void => clearTimeout(timer.current);

  useEffect(() => {
    trackInputModality(window);
    start();
    return pause;
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the timer starts once per toast
  }, []);

  return (
    <motion.div
      layout={!reduced}
      className={styles['toast']}
      data-tone={toast.tone}
      initial={reduced ? { opacity: 0 } : { opacity: 0, y: RISE_PX }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0 }}
      transition={tween('base', 'decelerate')}
      onPointerEnter={() => {
        hovered.current = true;
        pause();
      }}
      onPointerLeave={() => {
        hovered.current = false;
        start();
      }}
      onFocus={() => {
        focused.current = true;
        pause();
      }}
      onBlur={() => {
        focused.current = false;
        start();
      }}
    >
      <Icon aria-hidden="true" size={16} className={styles['icon']} />
      <div className={styles['body']}>
        <span className={styles['title']}>{toast.title}</span>
        {toast.description ? <span className={styles['description']}>{toast.description}</span> : null}
      </div>
      <IconButton icon={X} label="Dismiss notification" size="sm" onClick={() => dismiss(toast.id)} />
    </motion.div>
  );
}

/**
 * Renders the toast queue. Errors go to an assertive `alert` region, everything else to a polite `status`
 * region. Both regions stay mounted so screen readers pick up new children.
 */
export function ToastRegion(): ReactElement {
  const toasts = useToastStore((state) => state.toasts);
  const urgent = toasts.filter((toast) => toast.tone === 'danger');
  const calm = toasts.filter((toast) => toast.tone !== 'danger');
  return (
    <div className={styles['region']}>
      <div role="status" aria-live="polite" className={styles['live']}>
        <AnimatePresence initial={false}>
          {calm.map((toast) => (
            <ToastItem key={toast.id} toast={toast} />
          ))}
        </AnimatePresence>
      </div>
      <div role="alert" className={styles['live']}>
        <AnimatePresence initial={false}>
          {urgent.map((toast) => (
            <ToastItem key={toast.id} toast={toast} />
          ))}
        </AnimatePresence>
      </div>
    </div>
  );
}
