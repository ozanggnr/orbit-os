// Pure rules of the Quick Controls tab (ADR-0035): which groups show, the wording of every outcome, and the
// confirmation timing. No React, no IPC, so each rule has a plain unit test.
import type { ControlsStatus_Serialize as ControlsStatus, PowerAction, PowerOutcome } from '../../../ipc/generated';

/** The backend refuses a token after 5 s. The tab drops its own confirmation a little earlier. */
export const CONFIRM_WINDOW_MS = 4500;
/** The slider sends at most one write per this many milliseconds. */
export const VOLUME_DEBOUNCE_MS = 120;
/** How often the open tab reads the volume. Only runs while the tab is visible. */
export const VOLUME_POLL_MS = 500;

export interface PowerActionMeta {
  readonly action: PowerAction;
  readonly label: string;
  /** Destructive actions are two-step: the first click asks, the second confirms. */
  readonly needsConfirm: boolean;
  readonly confirmLabel: string;
}

export const POWER_ACTIONS: readonly PowerActionMeta[] = [
  { action: 'lock', label: 'Lock', needsConfirm: false, confirmLabel: 'Lock' },
  { action: 'sleep', label: 'Sleep', needsConfirm: false, confirmLabel: 'Sleep' },
  { action: 'signOut', label: 'Sign out', needsConfirm: true, confirmLabel: 'Sign out now' },
  { action: 'restart', label: 'Restart', needsConfirm: true, confirmLabel: 'Restart now' },
  { action: 'shutDown', label: 'Shut down', needsConfirm: true, confirmLabel: 'Shut down now' },
];

export function powerActionMeta(action: PowerAction): PowerActionMeta {
  return POWER_ACTIONS.find((meta) => meta.action === action) ?? POWER_ACTIONS[0]!;
}

export interface VisibleGroups {
  readonly power: boolean;
  readonly volume: boolean;
  readonly launchers: boolean;
  /** Development builds show a note instead of power buttons. */
  readonly devNote: boolean;
  /** Nothing at all can be offered here (for example on Linux). */
  readonly nothing: boolean;
}

/** Controls the platform cannot offer are hidden, never shown disabled. */
export function visibleGroups(status: ControlsStatus | null): VisibleGroups {
  if (status === null) return { power: false, volume: false, launchers: false, devNote: false, nothing: false };
  const power = status.power === 'available';
  const volume = status.volume !== null;
  const launchers = status.launchers;
  const devNote = status.power === 'devBuild';
  return { power, volume, launchers, devNote, nothing: !power && !volume && !launchers && !devNote };
}

/** What the screen reader and the status line say after a power request or confirmation. */
export function describeOutcome(outcome: PowerOutcome, action: PowerAction): string {
  const label = powerActionMeta(action).label.toLowerCase();
  switch (outcome.kind) {
    case 'ran':
      return `${powerActionMeta(action).label} started.`;
    case 'needsConfirm':
      return `Confirm to ${label}. This asks open apps to close and does not save your work.`;
    case 'rateLimited':
      return 'Another power action just ran. Wait a few seconds and try again.';
    case 'expired':
      return 'The confirmation timed out. Nothing happened.';
    case 'invalid':
      return 'The confirmation was not valid. Nothing happened.';
    case 'unavailable':
      return 'This action is not available in this build.';
    case 'failed':
      return `Windows did not accept the request to ${label}.`;
  }
}

export function volumeText(level: number, muted: boolean): string {
  return muted ? `Muted, volume ${level}%` : `Volume ${level}%`;
}

/** The slider keeps its own value while the user drags and takes the system value otherwise. */
export function shownLevel(systemLevel: number, dragLevel: number | null): number {
  return dragLevel ?? systemLevel;
}

export function clampPercent(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(100, Math.max(0, Math.round(value)));
}
