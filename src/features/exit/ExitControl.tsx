// "Exit Orbit OS" (UI-8b, ADR-0039). Two steps: the first press asks Rust for a one-time token (valid five seconds),
// the second press spends it. The confirmation says what happens in plain words. Esc, or waiting too long, cancels.
import { useCallback, useEffect, useRef, useState } from 'react';
import type { KeyboardEvent, MutableRefObject, ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import type { ExitOutcome } from '../../ipc/generated';
import styles from './ExitControl.module.css';

/** The token lives five seconds in Rust. The prompt closes a little earlier so it never offers a spent token. */
export const EXIT_PROMPT_MS = 4_500;

export const EXIT_COPY = {
  button: 'Exit Orbit OS',
  title: 'Exit Orbit OS?',
  body: 'This closes Orbit for this session and brings back the normal Windows view. Orbit starts again at your next sign-in, unless you turn that off in Settings.',
  keep: 'Keep running',
  confirm: 'Exit Orbit OS',
  expired: 'That took too long, so Orbit is still running. Press Exit Orbit OS to try again.',
  refused: 'Orbit could not exit just now. Wait a moment and try again.',
  exiting: 'Closing Orbit OS…',
} as const;

export interface ExitControlProps {
  /** The island asks this before it collapses on Esc: it closes an open prompt and returns true, else false. */
  readonly escapeRef?: MutableRefObject<(() => boolean) | null>;
}

function describe(outcome: ExitOutcome): string {
  switch (outcome.kind) {
    case 'exiting':
      return EXIT_COPY.exiting;
    case 'expired':
      return EXIT_COPY.expired;
    case 'needsConfirm':
      return '';
    case 'rateLimited':
    case 'invalid':
      return EXIT_COPY.refused;
  }
}

export function ExitControl({ escapeRef }: ExitControlProps): ReactElement {
  const [token, setToken] = useState<string | null>(null);
  const [note, setNote] = useState('');
  const timer = useRef<number | null>(null);
  const keepRef = useRef<HTMLButtonElement | null>(null);
  const openRef = useRef<HTMLButtonElement | null>(null);
  const wasOpen = useRef(false);
  const [busy, setBusy] = useState(false);

  const clearTimer = useCallback((): void => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
  }, []);

  const close = useCallback(
    (message: string): void => {
      clearTimer();
      setToken(null);
      setNote(message);
    },
    [clearTimer],
  );

  useEffect(() => {
    if (escapeRef === undefined) return undefined;
    escapeRef.current = (): boolean => {
      if (token === null) return false;
      close('');
      return true;
    };
    return () => {
      escapeRef.current = null;
    };
  }, [escapeRef, token, close]);

  useEffect(() => clearTimer, [clearTimer]);
  useEffect(() => {
    if (token !== null) keepRef.current?.focus();
    // The prompt closed without leaving: give focus back to the button that opened it.
    else if (wasOpen.current) openRef.current?.focus();
    wasOpen.current = token !== null;
  }, [token]);

  const request = (): void => {
    if (busy) return;
    setBusy(true);
    void ipc.app.exitRequest().then((res) => {
      setBusy(false);
      if (!res.ok) return setNote(EXIT_COPY.refused);
      if (res.value.kind !== 'needsConfirm') return setNote(describe(res.value));
      setNote('');
      setToken(res.value.token);
      timer.current = window.setTimeout(() => close(EXIT_COPY.expired), EXIT_PROMPT_MS);
    });
  };

  const confirm = (): void => {
    if (token === null) return;
    const spent = token;
    clearTimer();
    setToken(null);
    void ipc.app.exitConfirm(spent).then((res) => {
      setNote(res.ok ? describe(res.value) : EXIT_COPY.refused);
    });
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    if (event.key !== 'Escape' || token === null) return;
    event.stopPropagation();
    close('');
  };

  return (
    <div className={styles['root']} data-testid="exit-control">
      {token === null ? (
        <button
          type="button"
          ref={openRef}
          className={styles['button']}
          data-tone="danger"
          disabled={busy}
          onClick={request}
        >
          {EXIT_COPY.button}
        </button>
      ) : (
        <div className={styles['confirm']} role="group" aria-label={EXIT_COPY.title} onKeyDown={onKeyDown}>
          <p className={styles['title']}>{EXIT_COPY.title}</p>
          <p className={styles['text']}>{EXIT_COPY.body}</p>
          <div className={styles['actions']}>
            <button type="button" ref={keepRef} className={styles['button']} onClick={() => close('')}>
              {EXIT_COPY.keep}
            </button>
            <button type="button" className={styles['button']} data-tone="danger" onClick={confirm}>
              {EXIT_COPY.confirm}
            </button>
          </div>
        </div>
      )}
      <p className={styles['note']} role="status" aria-live="polite" data-testid="exit-note">
        {note}
      </p>
    </div>
  );
}
