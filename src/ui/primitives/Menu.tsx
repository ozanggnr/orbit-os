import { AnimatePresence, motion } from 'framer-motion';
import { useEffect, useId, useRef, useState } from 'react';
import type { KeyboardEvent, ReactElement, ReactNode } from 'react';
import { useReducedMotion } from '../styles/appearance';
import { tween } from '../tokens/motion';
import { Button } from './Button';
import styles from './Menu.module.css';

export interface MenuItem {
  readonly id: string;
  readonly label: string;
  readonly icon?: ReactNode;
  readonly disabled?: boolean;
  readonly danger?: boolean;
  readonly onSelect: () => void;
}

export type MenuCloseReason = 'outside' | 'escape' | 'select' | 'toggle';

export interface MenuProps {
  /** Visible trigger content. */
  readonly trigger: ReactNode;
  readonly items: readonly MenuItem[];
  readonly ariaLabel?: string;
  /** Controlled mode: the caller owns `open` (for example a keyboard shortcut opens the menu). */
  readonly open?: boolean;
  readonly onOpenChange?: (open: boolean) => void;
  /** Called right before `onOpenChange(false)` when dismissed by clicking outside the menu. */
  readonly onOutsideDismiss?: () => void;
  /**
   * Hides the trigger from view and from assistive technology, for a menu that something else opens.
   * Closing then does not move focus: the caller puts it back where it belongs.
   */
  readonly hideTrigger?: boolean;
}

const RISE_PX = 4;

/**
 * Menu button pattern (WAI-ARIA APG). Focus moves into the menu on open and returns to the trigger on
 * close. Arrows wrap, Home/End jump, a letter jumps to the next match, Esc and Tab close.
 */
export function Menu({
  trigger,
  items,
  ariaLabel,
  open: openProp,
  onOpenChange,
  onOutsideDismiss,
  hideTrigger = false,
}: MenuProps): ReactElement {
  const id = useId();
  const [openState, setOpenState] = useState(false);
  const open = openProp ?? openState;
  const setOpen = (next: boolean | ((current: boolean) => boolean)): void => {
    const value = typeof next === 'function' ? next(open) : next;
    if (openProp === undefined) setOpenState(value);
    onOpenChange?.(value);
  };
  const reduced = useReducedMotion();
  const wrapRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const setOpenRef = useRef(setOpen);
  const onOutsideRef = useRef(onOutsideDismiss);
  useEffect(() => {
    setOpenRef.current = setOpen;
    onOutsideRef.current = onOutsideDismiss;
  });
  const openFromKey = useRef<'first' | 'last'>('first');
  const itemRefs = useRef<Array<HTMLButtonElement | null>>([]);

  const enabled = (): HTMLButtonElement[] => itemRefs.current.filter((el): el is HTMLButtonElement => !!el && !el.disabled);

  const close = (restore: boolean): void => {
    setOpen(false);
    if (restore && !hideTrigger) triggerRef.current?.focus();
  };

  useEffect(() => {
    if (!open) return undefined;
    const items = enabled();
    (openFromKey.current === 'last' ? items.at(-1) : items[0])?.focus();
    openFromKey.current = 'first';
    const onPointerDown = (event: PointerEvent): void => {
      if (!wrapRef.current?.contains(event.target as Node)) {
        onOutsideRef.current?.();
        setOpenRef.current(false);
      }
    };
    document.addEventListener('pointerdown', onPointerDown);
    return () => document.removeEventListener('pointerdown', onPointerDown);
  }, [open]);

  const focusAt = (list: HTMLButtonElement[], index: number): void => {
    list[(index + list.length) % list.length]?.focus();
  };

  const onMenuKeyDown = (event: KeyboardEvent): void => {
    const list = enabled();
    const current = list.indexOf(document.activeElement as HTMLButtonElement);
    switch (event.key) {
      case 'ArrowDown':
        event.preventDefault();
        focusAt(list, current + 1);
        break;
      case 'ArrowUp':
        event.preventDefault();
        focusAt(list, current - 1);
        break;
      case 'Home':
        event.preventDefault();
        focusAt(list, 0);
        break;
      case 'End':
        event.preventDefault();
        focusAt(list, -1);
        break;
      case 'Escape':
        event.preventDefault();
        event.stopPropagation();
        close(true);
        break;
      case 'Tab':
        event.preventDefault();
        close(true);
        break;
      default:
        if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
          const letter = event.key.toLowerCase();
          const ordered = [...list.slice(current + 1), ...list.slice(0, current + 1)];
          ordered.find((el) => el.textContent?.trim().toLowerCase().startsWith(letter))?.focus();
        }
    }
  };

  const onTriggerKeyDown = (event: KeyboardEvent): void => {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      openFromKey.current = event.key === 'ArrowUp' ? 'last' : 'first';
      setOpen(true);
    }
  };

  const choose = (item: MenuItem): void => {
    close(true);
    item.onSelect();
  };

  return (
    <div ref={wrapRef} className={styles['wrap']}>
      <Button
        ref={triggerRef}
        id={`${id}-trigger`}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? `${id}-menu` : undefined}
        aria-label={ariaLabel}
        className={hideTrigger ? styles['triggerHidden'] : undefined}
        tabIndex={hideTrigger ? -1 : undefined}
        aria-hidden={hideTrigger ? true : undefined}
        onClick={() => setOpen((value) => !value)}
        onKeyDown={onTriggerKeyDown}
      >
        {trigger}
      </Button>
      <AnimatePresence>
        {open ? (
          <motion.div
            id={`${id}-menu`}
            role="menu"
            aria-labelledby={`${id}-trigger`}
            className={styles['popup']}
            initial={reduced ? { opacity: 0 } : { opacity: 0, y: -RISE_PX }}
            animate={{ opacity: 1, y: 0 }}
            exit={reduced ? { opacity: 0 } : { opacity: 0, y: -RISE_PX }}
            transition={tween('fast', 'decelerate')}
            onKeyDown={onMenuKeyDown}
          >
            {items.map((item, index) => (
              <button
                key={item.id}
                ref={(element) => {
                  itemRefs.current[index] = element;
                }}
                type="button"
                role="menuitem"
                tabIndex={-1}
                disabled={item.disabled}
                className={styles['item']}
                data-danger={item.danger}
                onClick={() => choose(item)}
              >
                {item.icon}
                {item.label}
              </button>
            ))}
          </motion.div>
        ) : null}
      </AnimatePresence>
    </div>
  );
}
