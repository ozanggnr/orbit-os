// Snapshot of the exact permissions each window gets (src-tauri/capabilities/*.json).
//
// An allowlist change must fail here until this file is updated on purpose, in the same change
// and with a reason in the review. The Rust test `commands_build_script_and_capability_agree`
// checks the counts and that every command is reachable; this test pins the names and adds the
// negative rules: the island and the dock never get account, settings-write, process or file
// commands.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { APP_IMAGE_URL_SCHEME } from '../../src/shared/appImage/appImageUrl';

interface Capability {
  readonly identifier: string;
  readonly windows: readonly string[];
  readonly permissions: readonly string[];
}

function load(file: string): Capability {
  const path = resolve(process.cwd(), 'src-tauri', 'capabilities', file);
  return JSON.parse(readFileSync(path, 'utf8')) as Capability;
}

const EVENTS = ['core:event:allow-listen', 'core:event:allow-unlisten'];

const MAIN_COMMANDS = [
  'allow-planets-list',
  'allow-diag-report',
  'allow-planet-activate',
  'allow-settings-get',
  'allow-settings-set',
  'allow-providers-status',
  'allow-shell-ready',
  'allow-shell-status',
  'allow-shell-open-overlay',
  'allow-shell-dismiss-overlay',
  'allow-autostart-disable',
  'allow-app-exit-request',
  'allow-app-exit-confirm',
  'allow-lyrics-clear-cache',
  'allow-update-status',
  'allow-update-check',
  'allow-update-install',
  'allow-update-open-previous-release',
  'allow-layout-reset',
  'allow-planet-actions',
  'allow-icon-get',
  'allow-providers-list',
  'allow-provider-set-enabled',
  'allow-provider-pick-folder',
  'allow-provider-pick-file',
  'allow-provider-remove-path',
  'allow-planet-pin',
  'allow-planet-unpin',
  'allow-planet-hide',
  'allow-planet-unhide',
  'allow-planets-hidden',
  'allow-planet-favorite',
  'allow-planet-unfavorite',
  'allow-orbit-set-favorites',
  'allow-orbit-reset-auto-apps',
  'allow-planet-mark-seen',
  'allow-google-status',
  'allow-google-data',
  'allow-google-connect-start',
  'allow-google-connect-cancel',
  'allow-google-disconnect',
  'allow-google-refresh-now',
  'allow-google-set-calendars',
  // UI-7b: the user's switch for writing Google Tasks lives in Settings, never in the island.
  'allow-google-set-task-editing',
  'allow-google-client-info',
  'allow-google-client-save',
  'allow-google-client-remove',
  'allow-google-console-open',
  'allow-feeds-list',
  'allow-feed-add',
  'allow-feed-rename',
  'allow-feed-set-enabled',
  'allow-feed-remove',
  'allow-feed-retry',
  'allow-connections-remove-all',
];

const ISLAND_COMMANDS = [
  'allow-planets-list',
  'allow-planet-activate',
  'allow-settings-get',
  'allow-island-expand',
  'allow-island-collapse',
  'allow-island-focus-input',
  'allow-notes-list',
  'allow-notes-create',
  'allow-notes-update',
  'allow-notes-delete',
  'allow-todos-list',
  'allow-todos-create',
  'allow-todos-set-reminder',
  'allow-todos-snooze',
  'allow-todos-toggle',
  'allow-todos-update',
  'allow-todos-delete',
  'allow-todos-clear-completed',
  'allow-google-status',
  'allow-google-data',
  'allow-google-refresh-now',
  // UI-7b: Google Tasks lists, reads and writes. Writes still need the Settings switch and a granted scope.
  'allow-google-task-lists',
  'allow-google-tasks-list',
  'allow-google-task-create',
  'allow-google-task-update',
  'allow-google-task-set-done',
  'allow-google-task-delete',
  'allow-shell-open-settings-accounts',
  // UI-3b (ADR-0035): Quick Controls, Music, the active-app pill and Widgets. Island only.
  'allow-controls-status',
  'allow-volume-set',
  'allow-volume-set-muted',
  'allow-power-request',
  'allow-power-confirm',
  'allow-power-cancel',
  'allow-app-exit-request',
  'allow-app-exit-confirm',
  'allow-system-launch',
  'allow-media-subscribe',
  'allow-media-unsubscribe',
  'allow-media-command',
  'allow-lyrics-get-for-current',
  'allow-lyrics-open-source',
  'allow-shell-open-settings-lyrics',
  'allow-active-app-get',
  'allow-active-app-icon',
  'allow-widgets-sample',
  'allow-widgets-reset',
];

const DOCK_COMMANDS = [
  'allow-settings-get',
  'allow-icon-get',
  'allow-dock-snapshot',
  'allow-dock-focus-window',
  'allow-dock-close-window',
  'allow-dock-close-app',
  'allow-dock-launch',
  'allow-dock-pin',
  'allow-dock-unpin',
  'allow-dock-reorder',
  'allow-dock-set-interaction',
  'allow-dock-focus-input',
  'allow-dock-blur-input',
];

/** Commands an auxiliary window must never hold. The island reads Google data for the agenda tab
 *  (status, data, refresh) but cannot connect, disconnect or choose calendars. */
const FORBIDDEN_FOR_AUXILIARY = [
  /^allow-google-(connect|disconnect|set|client|console)/,
  /^allow-feed/,
  /^allow-connections-/,
  /^allow-settings-set$/,
  /^allow-provider-/,
  /^allow-autostart/,
  /^allow-layout-reset$/,
  /^allow-orbit-/,
  /^allow-planet-(pin|unpin|hide|unhide|favorite|unfavorite|mark-seen)$/,
  /^allow-shell-(open-overlay|dismiss-overlay|ready)$/,
  /^allow-diag-/,
];

describe('capability allowlists', () => {
  it('main window: exactly these commands and the two event permissions', () => {
    const capability = load('default.json');
    expect(capability.windows).toEqual(['main']);
    expect(capability.permissions).toEqual([...EVENTS, ...MAIN_COMMANDS]);
  });

  it('island window: exactly these commands and the two event permissions', () => {
    const capability = load('island.json');
    expect(capability.windows).toEqual(['island']);
    expect(capability.permissions).toEqual([...EVENTS, ...ISLAND_COMMANDS]);
  });

  it('dock window: exactly these commands and the two event permissions', () => {
    const capability = load('dock.json');
    expect(capability.windows).toEqual(['dock']);
    expect(capability.permissions).toEqual([...EVENTS, ...DOCK_COMMANDS]);
  });

  it.each(['default.json', 'island.json', 'dock.json'])(
    '%s grants no core, fs, shell, process, dialog or http permission beyond events',
    (file) => {
      const outside = load(file).permissions.filter(
        (permission) => !permission.startsWith('allow-') && !EVENTS.includes(permission),
      );
      expect(outside).toEqual([]);
    },
  );

  it.each(['island.json', 'dock.json'])(
    '%s has no account, settings-write, provider path, autostart or layout command',
    (file) => {
      const held = load(file).permissions.filter((permission) =>
        FORBIDDEN_FOR_AUXILIARY.some((pattern) => pattern.test(permission)),
      );
      expect(held).toEqual([]);
    },
  );

  it.each(['dock.json', 'default.json'])(
    '%s holds none of the island feature commands (power, volume, media, widgets, active app)',
    (file) => {
      const feature = /^allow-(controls-status|volume-|power-|system-launch|media-|lyrics-get-|lyrics-open-|shell-open-settings-lyrics|widgets-|active-app-)/;
      expect(load(file).permissions.filter((permission) => feature.test(permission))).toEqual([]);
    },
  );

  it('the dock holds no Google command at all', () => {
    expect(load('dock.json').permissions.filter((p) => p.includes('google'))).toEqual([]);
  });

  it('no window may be named by two capability files', () => {
    const windows = ['default.json', 'island.json', 'dock.json'].flatMap((f) => load(f).windows);
    expect(new Set(windows).size).toBe(windows.length);
  });
});

/** Every window that renders `AppImage`, its capability file, required IPC commands, and consumer source files. */
const APP_IMAGE_CONSUMERS = [
  {
    window: 'main',
    capabilityFile: 'default.json',
    commands: ['allow-icon-get', 'allow-settings-get'],
    files: ['src/features/onboarding/AppIcon.tsx'],
  },
  {
    window: 'island',
    capabilityFile: 'island.json',
    commands: ['allow-active-app-icon', 'allow-settings-get'],
    files: ['src/features/island/ActiveAppChip.tsx'],
  },
  {
    window: 'dock',
    capabilityFile: 'dock.json',
    commands: ['allow-icon-get', 'allow-settings-get'],
    files: ['src/features/dock/DockApp.tsx', 'src/features/dock/DockCard.tsx'],
  },
] as const;

function parseImgSrcTokens(csp: string): readonly string[] {
  const directive = csp
    .split(';')
    .map((part) => part.trim())
    .find((part) => part.startsWith('img-src '));
  return directive ? directive.slice('img-src '.length).trim().split(/\s+/) : [];
}

describe('AppImage capabilities and CSP', () => {
  it('permits the AppImage URL scheme in both production and dev CSP img-src without blob:', () => {
    const tauriConf = JSON.parse(
      readFileSync(resolve(process.cwd(), 'src-tauri', 'tauri.conf.json'), 'utf8'),
    ) as { app: { security: { csp: string; devCsp: string } } };
    for (const [name, policy] of [
      ['csp', tauriConf.app.security.csp],
      ['devCsp', tauriConf.app.security.devCsp],
    ] as const) {
      const tokens = parseImgSrcTokens(policy);
      expect(tokens, `${name} img-src must permit ${APP_IMAGE_URL_SCHEME}`).toContain(APP_IMAGE_URL_SCHEME);
      expect(APP_IMAGE_URL_SCHEME).toBe('data:');
    }
  });

  it.each(APP_IMAGE_CONSUMERS)(
    '$window window permits every command AppImage needs and its consumers render AppImage',
    ({ capabilityFile, commands, files }) => {
      const cap = load(capabilityFile);
      for (const command of commands) {
        expect(cap.permissions, `${capabilityFile} must include ${command}`).toContain(command);
      }
      for (const file of files) {
        const source = readFileSync(resolve(process.cwd(), file), 'utf8');
        expect(source, `${file} must use shared AppImage`).toContain('AppImage');
      }
    },
  );
});
