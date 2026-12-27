// Controls tab (UI-3b, ADR-0035): lock, sleep, sign out, restart, shut down, the default speaker's volume and
// mute, and two fixed launchers. Every outcome is announced in a polite live region. Sign out, restart and shut
// down ask first: the backend issues a 5 s one-time token and the tab asks again before it uses it.
import { useCallback, useEffect, useRef, useState } from 'react';
import type { MutableRefObject, ReactElement } from 'react';
import { ipc } from '../../../ipc/client';
import type { ControlsStatus_Serialize as ControlsStatus, LaunchTarget, PowerAction, PowerOutcome } from '../../../ipc/generated';
import { Lock, LogOut, Moon, Power, RotateCcw, Scissors, Settings, Volume2, VolumeX } from '../../../ui/icons';
import {
  CONFIRM_WINDOW_MS,
  POWER_ACTIONS,
  VOLUME_DEBOUNCE_MS,
  VOLUME_POLL_MS,
  clampPercent,
  describeOutcome,
  powerActionMeta,
  shownLevel,
  visibleGroups,
  volumeText,
} from './controlsModel';
import { ExitControl } from '../../exit';
import styles from './ControlsTab.module.css';

export interface ControlsTabProps {
  /** True while the island is open. The volume is read only then. */
  readonly visible: boolean;
  /**
   * The island asks the registered guard before it collapses on Esc. The guard returns true when it closed a
   * confirmation instead. The tab registers on mount and passes null on unmount.
   */
  readonly onEscapeGuard: (guard: (() => boolean) | null) => void;
}

interface PendingConfirm {
  readonly action: PowerAction;
  readonly token: string;
}

const POWER_ICONS: Record<PowerAction, ReactElement> = {
  lock: <Lock size={16} aria-hidden="true" />,
  sleep: <Moon size={16} aria-hidden="true" />,
  signOut: <LogOut size={16} aria-hidden="true" />,
  restart: <RotateCcw size={16} aria-hidden="true" />,
  shutDown: <Power size={16} aria-hidden="true" />,
};

function useControlsStatus(visible: boolean): {
  readonly status: ControlsStatus | null;
  readonly failed: boolean;
  readonly reload: () => void;
} {
  const [status, setStatus] = useState<ControlsStatus | null>(null);
  const [failed, setFailed] = useState(false);
  const alive = useRef(true);

  const reload = useCallback((): void => {
    void ipc.controls.status().then((res) => {
      if (!alive.current) return;
      setFailed(!res.ok);
      if (res.ok) setStatus(res.value);
    });
  }, []);

  useEffect(() => {
    alive.current = true;
    if (!visible) return () => undefined;
    reload();
    const id = window.setInterval(reload, VOLUME_POLL_MS);
    return () => {
      alive.current = false;
      window.clearInterval(id);
    };
  }, [visible, reload]);

  return { status, failed, reload };
}

interface VolumeRowProps {
  readonly level: number;
  readonly muted: boolean;
  readonly onLevel: (level: number) => void;
  readonly onToggleMute: () => void;
}

function VolumeRow({ level, muted, onLevel, onToggleMute }: VolumeRowProps): ReactElement {
  return (
    <section className={styles['group']} aria-label="Volume">
      <div className={styles['volumeRow']}>
        <button
          type="button"
          className={styles['iconBtn']}
          aria-pressed={muted}
          aria-label="Mute"
          title={muted ? 'Unmute' : 'Mute'}
          onClick={onToggleMute}
        >
          {muted ? <VolumeX size={16} aria-hidden="true" /> : <Volume2 size={16} aria-hidden="true" />}
        </button>
        <input
          type="range"
          className={styles['slider']}
          min={0}
          max={100}
          step={1}
          value={level}
          aria-label="Volume"
          aria-valuetext={volumeText(level, muted)}
          onChange={(event) => onLevel(clampPercent(Number(event.target.value)))}
        />
        <span className={styles['volumeValue']} aria-hidden="true">
          {level}%
        </span>
      </div>
    </section>
  );
}

interface ConfirmRowProps {
  readonly pending: PendingConfirm;
  readonly cancelRef: MutableRefObject<HTMLButtonElement | null>;
  readonly onConfirm: () => void;
  readonly onCancel: () => void;
}

function ConfirmRow({ pending, cancelRef, onConfirm, onCancel }: ConfirmRowProps): ReactElement {
  const meta = powerActionMeta(pending.action);
  return (
    <div className={styles['confirmRow']} role="group" aria-label={`Confirm ${meta.label.toLowerCase()}`}>
      <span className={styles['confirmText']}>
        {meta.label}? Open apps are asked to close and may lose unsaved work.
      </span>
      <button type="button" ref={cancelRef} className={styles['textBtn']} onClick={onCancel}>
        Cancel
      </button>
      <button type="button" className={styles['textBtn']} data-tone="danger" onClick={onConfirm}>
        {meta.confirmLabel}
      </button>
    </div>
  );
}

function usePowerFlow(
  onEscapeGuard: (guard: (() => boolean) | null) => void,
  setNote: (note: string) => void,
): {
  readonly pending: PendingConfirm | null;
  readonly cancelRef: MutableRefObject<HTMLButtonElement | null>;
  readonly request: (action: PowerAction) => void;
  readonly confirm: () => void;
  readonly cancel: (announce: boolean) => void;
} {
  const [pending, setPending] = useState<PendingConfirm | null>(null);
  const pendingRef = useRef<PendingConfirm | null>(null);
  const timer = useRef<number | null>(null);
  const cancelRef = useRef<HTMLButtonElement | null>(null);

  const clearTimer = (): void => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
  };

  const cancel = useCallback(
    (announce: boolean): void => {
      clearTimer();
      if (pendingRef.current === null) return;
      pendingRef.current = null;
      setPending(null);
      void ipc.controls.powerCancel();
      if (announce) setNote('Cancelled. Nothing happened.');
    },
    [setNote],
  );

  const request = useCallback(
    (action: PowerAction): void => {
      cancel(false);
      void ipc.controls.powerRequest(action).then((res) => {
        if (!res.ok) return setNote(describeOutcome({ kind: 'failed' }, action));
        const outcome: PowerOutcome = res.value;
        setNote(describeOutcome(outcome, action));
        if (outcome.kind !== 'needsConfirm') return;
        const next = { action, token: outcome.token };
        pendingRef.current = next;
        setPending(next);
        timer.current = window.setTimeout(() => {
          pendingRef.current = null;
          setPending(null);
          setNote(describeOutcome({ kind: 'expired' }, action));
        }, CONFIRM_WINDOW_MS);
      });
    },
    [cancel, setNote],
  );

  const confirm = useCallback((): void => {
    const current = pendingRef.current;
    if (current === null) return;
    clearTimer();
    pendingRef.current = null;
    setPending(null);
    void ipc.controls.powerConfirm(current.token).then((res) => {
      setNote(describeOutcome(res.ok ? res.value : { kind: 'failed' }, current.action));
    });
  }, [setNote]);

  // The cancel button gets focus so a stray Enter does not shut the machine down; focus stays in the island.
  useEffect(() => {
    if (pending !== null) cancelRef.current?.focus();
  }, [pending]);

  useEffect(() => {
    onEscapeGuard((): boolean => {
      if (pendingRef.current === null) return false;
      cancel(true);
      return true;
    });
    return () => {
      onEscapeGuard(null);
      if (pendingRef.current !== null) void ipc.controls.powerCancel();
      clearTimer();
    };
  }, [onEscapeGuard, cancel]);

  return { pending, cancelRef, request, confirm, cancel };
}

function useVolumeWrites(
  system: { readonly level: number; readonly muted: boolean } | null,
  reload: () => void,
): { readonly level: number; readonly onLevel: (level: number) => void; readonly onToggleMute: () => void } {
  const [drag, setDrag] = useState<number | null>(null);
  const timer = useRef<number | null>(null);

  useEffect(
    () => () => {
      if (timer.current !== null) window.clearTimeout(timer.current);
    },
    [],
  );

  const onLevel = useCallback(
    (next: number): void => {
      setDrag(next);
      if (timer.current !== null) window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => {
        void ipc.controls.setVolume(next).then(() => {
          setDrag(null);
          reload();
        });
      }, VOLUME_DEBOUNCE_MS);
    },
    [reload],
  );

  const onToggleMute = useCallback((): void => {
    void ipc.controls.setMuted(!(system?.muted ?? false)).then(reload);
  }, [system?.muted, reload]);

  return { level: shownLevel(system?.level ?? 0, drag), onLevel, onToggleMute };
}

export default function ControlsTab({ visible, onEscapeGuard }: ControlsTabProps): ReactElement {
  const { status, failed, reload } = useControlsStatus(visible);
  const [note, setNote] = useState('');
  const exitEscape = useRef<(() => boolean) | null>(null);
  const guard = useCallback(
    (next: (() => boolean) | null): void => {
      onEscapeGuard(next === null ? null : () => next() || (exitEscape.current?.() ?? false));
    },
    [onEscapeGuard],
  );
  const flow = usePowerFlow(guard, setNote);
  const volume = useVolumeWrites(status?.volume ?? null, reload);
  const groups = visibleGroups(status);

  const launch = (target: LaunchTarget): void => {
    void ipc.controls.launch(target).then((res) => {
      if (!res.ok) setNote('Windows did not open that.');
    });
  };

  return (
    <div className={styles['panel']} data-testid="controls-tab">
      {status === null && !failed ? <p className={styles['hint']}>Reading system controls…</p> : null}
      {failed && status === null ? <p className={styles['hint']}>System controls could not be read.</p> : null}
      {groups.nothing ? <p className={styles['hint']}>Quick controls are not available on this platform.</p> : null}
      {groups.devNote ? (
        <p className={styles['hint']}>Power actions are switched off in development builds.</p>
      ) : null}

      {groups.power ? (
        <section className={styles['group']} aria-label="Power">
          <div className={styles['powerGrid']}>
            {POWER_ACTIONS.map((meta) => (
              <button
                key={meta.action}
                type="button"
                className={styles['powerBtn']}
                data-confirm={meta.needsConfirm || undefined}
                aria-pressed={flow.pending?.action === meta.action}
                onClick={() => flow.request(meta.action)}
              >
                {POWER_ICONS[meta.action]}
                <span>{meta.label}</span>
              </button>
            ))}
          </div>
          {flow.pending !== null ? (
            <ConfirmRow
              pending={flow.pending}
              cancelRef={flow.cancelRef}
              onConfirm={flow.confirm}
              onCancel={() => flow.cancel(true)}
            />
          ) : null}
        </section>
      ) : null}

      {groups.volume && status?.volume ? (
        <VolumeRow
          level={volume.level}
          muted={status.volume.muted}
          onLevel={volume.onLevel}
          onToggleMute={volume.onToggleMute}
        />
      ) : null}

      {groups.launchers ? (
        <section className={styles['group']} aria-label="Shortcuts">
          <div className={styles['launchRow']}>
            <button type="button" className={styles['textBtn']} onClick={() => launch('snip')}>
              <Scissors size={16} aria-hidden="true" />
              <span>Screen snip</span>
            </button>
            <button type="button" className={styles['textBtn']} onClick={() => launch('settings')}>
              <Settings size={16} aria-hidden="true" />
              <span>System settings</span>
            </button>
          </div>
        </section>
      ) : null}

      <section className={styles['group']} aria-label="Orbit OS">
        <ExitControl escapeRef={exitEscape} />
      </section>

      <p className={styles['live']} role="status" aria-live="polite" data-testid="controls-live">
        {note}
      </p>
    </div>
  );
}
