import { useId, useState } from 'react';
import type { KeyboardEvent, ReactElement } from 'react';
import { Button, Kbd } from '../../ui/primitives';
import { SAFE_MODE_HOTKEY, hotkeyFrom } from './hotkey';
import styles from './Settings.module.css';

export interface HotkeyFieldProps {
  readonly label?: string;
  readonly value: string;
  /** Hotkeys that another app already owns. */
  readonly conflicts: readonly string[];
  readonly onChange: (hotkey: string) => void;
}

/** Shows a hotkey field. "Change" records the next combination; Esc keeps the old one. */
export function HotkeyField({ label = 'Hotkey', value, conflicts, onChange }: HotkeyFieldProps): ReactElement {
  const base = useId();
  const labelId = `${base}-label`;
  const noteId = `${base}-note`;
  const [isRecording, setIsRecording] = useState(false);

  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>): void => {
    if (!isRecording || event.key === 'Tab') return;
    event.preventDefault();
    if (event.key === 'Escape') {
      setIsRecording(false);
      return;
    }
    const hotkey = hotkeyFrom(event);
    if (hotkey === null) return;
    setIsRecording(false);
    if (hotkey !== value) onChange(hotkey);
  };

  return (
    <div className={styles['field']}>
      <span id={labelId} className={styles['label']}>
        {label}
      </span>
      <div className={styles['row']}>
        <Kbd keys={value} />
        <Button
          size="sm"
          aria-labelledby={`${labelId} ${base}-button`}
          aria-describedby={noteId}
          id={`${base}-button`}
          onClick={() => setIsRecording(true)}
          onKeyDown={onKeyDown}
          onBlur={() => setIsRecording(false)}
        >
          {isRecording ? 'Press the new keys' : 'Change'}
        </Button>
      </div>
      <p id={noteId} className={styles['note']}>
        Use two or more modifiers (Ctrl, Alt, Shift, Win). Safe mode: {SAFE_MODE_HOTKEY}.
      </p>
      {conflicts.length > 0 ? (
        <p role="alert" className={styles['error']}>
          Already in use: {conflicts.join(', ')}.
          {conflicts.includes(value) ? ' Choose Change to pick another.' : ''}
        </p>
      ) : null}
    </div>
  );
}
