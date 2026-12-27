import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ipc } from './client';
import { decodeIconBytes, decodeIpcError, decodeProviderStatuses } from './decode';

const PROVIDERS = [{ id: 'git', name: 'Git repos', enabled: true, pathKind: 'folders', paths: ['C:\\code'] }];

// Tauri's mocks attach to `window`, and these tests run in Node.
beforeEach(() => vi.stubGlobal('window', globalThis));
afterEach(() => {
  clearMocks();
  vi.unstubAllGlobals();
});

describe('provider, action, pin/hide and icon commands', () => {
  it('sends each call under its Rust name and arguments', async () => {
    const calls: unknown[] = [];
    mockIPC((command, args) => {
      calls.push([command, args]);
      if (command === 'planet_actions') return [{ id: 'open', title: 'Open' }];
      if (command === 'planets_hidden') return [{ planetId: 'git:a', orbit: 'projects', title: 'orbit-os' }];
      if (command.startsWith('planet_')) return null;
      return command === 'icon_get' ? [137, 80] : PROVIDERS;
    });

    const actions = await ipc.planets.actions('git:a');
    const icon = await ipc.icons.get('00ff');
    const listed = await ipc.providers.settings();
    await ipc.providers.setEnabled('git', false);
    await ipc.providers.pickFolder('git');
    await ipc.providers.pickFile('skills');
    await ipc.providers.removePath('git', 0);
    await ipc.planets.pin('git:a', 'projects', 3);
    await ipc.planets.unpin('git:a');
    await ipc.planets.hide('git:a', 'projects');
    await ipc.planets.unhide('git:a');
    const hidden = await ipc.planets.hidden();

    expect(actions).toEqual({ ok: true, value: [{ id: 'open', title: 'Open' }] });
    expect(icon).toEqual({ ok: true, value: new Uint8Array([137, 80]) });
    expect(listed).toEqual({ ok: true, value: PROVIDERS });
    expect(hidden).toEqual({ ok: true, value: [{ planetId: 'git:a', orbit: 'projects', title: 'orbit-os' }] });
    expect(calls).toEqual([
      ['planet_actions', { planetId: 'git:a' }],
      ['icon_get', { key: '00ff' }],
      ['providers_list', {}],
      ['provider_set_enabled', { providerId: 'git', enabled: false }],
      ['provider_pick_folder', { providerId: 'git' }],
      ['provider_pick_file', { providerId: 'skills' }],
      ['provider_remove_path', { providerId: 'git', index: 0 }],
      ['planet_pin', { planetId: 'git:a', orbit: 'projects', slot: 3 }],
      ['planet_unpin', { planetId: 'git:a' }],
      ['planet_hide', { planetId: 'git:a', orbit: 'projects' }],
      ['planet_unhide', { planetId: 'git:a' }],
      ['planets_hidden', {}],
    ]);
  });
});

describe('new wire values', () => {
  it('accepts the timeout code and the new degraded reasons', () => {
    expect(decodeIpcError({ code: 'timeout', message: 'late' }).code).toBe('timeout');
    for (const reason of ['timeout', 'stale']) {
      const entry = { providerId: 'a', name: 'A', status: { state: 'degraded', reason } };
      expect(decodeProviderStatuses([entry])[0]?.status).toEqual({ state: 'degraded', reason });
    }
  });

  it('refuses icon data that is not a list of bytes', () => {
    expect(() => decodeIconBytes([256])).toThrow();
    expect(() => decodeIconBytes('png')).toThrow();
  });
});
