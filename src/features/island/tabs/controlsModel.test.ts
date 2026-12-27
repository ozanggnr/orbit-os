import { describe, expect, it } from 'vitest';
import type { ControlsStatus_Serialize as ControlsStatus } from '../../../ipc/generated';
import {
  CONFIRM_WINDOW_MS,
  POWER_ACTIONS,
  clampPercent,
  describeOutcome,
  powerActionMeta,
  shownLevel,
  visibleGroups,
  volumeText,
} from './controlsModel';

const full: ControlsStatus = { power: 'available', volume: { level: 40, muted: false }, launchers: true };

describe('visibleGroups', () => {
  it('shows nothing until the first status arrives', () => {
    expect(visibleGroups(null)).toEqual({
      power: false,
      volume: false,
      launchers: false,
      devNote: false,
      nothing: false,
    });
  });

  it('shows every group when the platform offers every control', () => {
    expect(visibleGroups(full)).toMatchObject({ power: true, volume: true, launchers: true, nothing: false });
  });

  it('hides what the platform cannot offer and says so when nothing is left', () => {
    const none: ControlsStatus = { power: 'unsupported', volume: null, launchers: false };
    expect(visibleGroups(none)).toMatchObject({ power: false, volume: false, launchers: false, nothing: true });
  });

  it('shows a note, not buttons, for development builds', () => {
    const dev: ControlsStatus = { ...full, power: 'devBuild' };
    expect(visibleGroups(dev)).toMatchObject({ power: false, devNote: true, nothing: false });
  });
});

describe('power actions', () => {
  it('asks twice for exactly sign out, restart and shut down', () => {
    const asking = POWER_ACTIONS.filter((meta) => meta.needsConfirm).map((meta) => meta.action);
    expect(asking).toEqual(['signOut', 'restart', 'shutDown']);
  });

  it('drops the confirmation before the backend token expires', () => {
    expect(CONFIRM_WINDOW_MS).toBeLessThan(5000);
  });

  it('names the confirm button after the action', () => {
    expect(powerActionMeta('restart').confirmLabel).toBe('Restart now');
  });
});

describe('describeOutcome', () => {
  it('words every kind of outcome without a token', () => {
    const kinds = ['ran', 'rateLimited', 'expired', 'invalid', 'unavailable', 'failed'] as const;
    for (const kind of kinds) {
      expect(describeOutcome({ kind }, 'restart').length).toBeGreaterThan(10);
    }
    const ask = describeOutcome({ kind: 'needsConfirm', token: 'secret-token' }, 'shutDown');
    expect(ask).toContain('shut down');
    expect(ask).not.toContain('secret-token');
  });
});

describe('volume mapping', () => {
  it('reads out the level and the mute state', () => {
    expect(volumeText(40, false)).toBe('Volume 40%');
    expect(volumeText(40, true)).toBe('Muted, volume 40%');
  });

  it('prefers the dragged value over the system value while dragging', () => {
    expect(shownLevel(40, 75)).toBe(75);
    expect(shownLevel(40, null)).toBe(40);
  });

  it('keeps writes inside 0 to 100', () => {
    expect(clampPercent(-5)).toBe(0);
    expect(clampPercent(101)).toBe(100);
    expect(clampPercent(33.6)).toBe(34);
    expect(clampPercent(Number.NaN)).toBe(0);
  });
});
