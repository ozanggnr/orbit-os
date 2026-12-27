import { useRef } from 'react';
import type { KeyboardEvent, ReactElement, ReactNode } from 'react';
import type { DemoState } from './cx';
import styles from './SegmentedControl.module.css';

export interface SegmentOption<T extends string> {
  readonly value: T;
  readonly label: string;
  readonly icon?: ReactNode;
}

export interface SegmentedControlProps<T extends string> {
  readonly ariaLabel: string;
  readonly options: readonly SegmentOption<T>[];
  readonly value: T;
  readonly onValueChange: (value: T) => void;
  readonly disabled?: boolean;
  /** Forces a visual state on the selected option (dev gallery). */
  readonly demoState?: DemoState | undefined;
}

/** Radio group with a roving tab stop. Arrow keys move and select, Home/End jump (WAI-ARIA radio pattern). */
export function SegmentedControl<T extends string>({
  ariaLabel,
  options,
  value,
  onValueChange,
  disabled = false,
  demoState,
}: SegmentedControlProps<T>): ReactElement {
  const hasSelection = options.some((option) => option.value === value);
  const refs = useRef<Array<HTMLButtonElement | null>>([]);

  const move = (from: number, step: number | 'first' | 'last'): void => {
    const count = options.length;
    const target = step === 'first' ? 0 : step === 'last' ? count - 1 : (from + step + count) % count;
    const next = options[target];
    if (!next) return;
    onValueChange(next.value);
    refs.current[target]?.focus();
  };

  const onKeyDown = (event: KeyboardEvent, index: number): void => {
    const keys: Record<string, number | 'first' | 'last'> = {
      ArrowRight: 1,
      ArrowDown: 1,
      ArrowLeft: -1,
      ArrowUp: -1,
      Home: 'first',
      End: 'last',
    };
    const step = keys[event.key];
    if (step === undefined) return;
    event.preventDefault();
    move(index, step);
  };

  return (
    <div role="radiogroup" aria-label={ariaLabel} className={styles['group']}>
      {options.map((option, index) => {
        const selected = option.value === value;
        return (
          <button
            key={option.value}
            ref={(element) => {
              refs.current[index] = element;
            }}
            type="button"
            role="radio"
            aria-checked={selected}
            tabIndex={selected || (!hasSelection && index === 0) ? 0 : -1}
            disabled={disabled}
            className={styles['option']}
            data-demo-state={selected ? demoState : undefined}
            onClick={() => onValueChange(option.value)}
            onKeyDown={(event) => onKeyDown(event, index)}
          >
            {option.icon}
            {option.label}
          </button>
        );
      })}
    </div>
  );
}
