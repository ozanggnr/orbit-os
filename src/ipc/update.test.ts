import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ipc } from './client';

// Tauri's mocks attach to `window`, and these tests run in Node.
beforeEach(() => vi.stubGlobal('window', globalThis));
afterEach(() => {
  clearMocks();
  vi.unstubAllGlobals();
});

const base = { currentVersion: '0.1.0', lastCheckedMs: null };

describe('update status over IPC', () => {
  it.each([
    [{ kind: 'idle' }],
    [{ kind: 'checking' }],
    [{ kind: 'upToDate' }],
    [{ kind: 'offline' }],
    [{ kind: 'failed' }],
    [{ kind: 'downloading', version: '0.2.0' }],
    [{ kind: 'ready', version: '0.2.0' }],
    [{ kind: 'blocked', version: '0.2.0', previousUrl: null }],
    [{ kind: 'blocked', version: '0.2.0', previousUrl: 'https://github.com/o/r/releases/tag/v0.1.0' }],
  ])('accepts %j', async (status) => {
    mockIPC(() => ({ ...base, status }));
    expect(await ipc.update.status()).toEqual({ ok: true, value: { ...base, status } });
  });

  it('rejects an unknown kind, a missing version and unknown fields', async () => {
    for (const status of [{ kind: 'installing' }, { kind: 'ready' }, { kind: 'idle', extra: 1 }]) {
      mockIPC(() => ({ ...base, status }));
      expect(await ipc.update.status()).toMatchObject({ ok: false, error: { code: 'transport' } });
    }
  });
});

describe('update commands', () => {
  it('sends each call under its Rust name', async () => {
    const calls: string[] = [];
    mockIPC((command) => {
      calls.push(command);
      return command === 'update_status' ? { ...base, status: { kind: 'idle' } } : null;
    });
    const results = [
      await ipc.update.status(),
      await ipc.update.check(),
      await ipc.update.install(),
      await ipc.update.openPreviousRelease(),
    ];
    expect(results.every((result) => result.ok)).toBe(true);
    expect(calls).toEqual(['update_status', 'update_check', 'update_install', 'update_open_previous_release']);
  });
});
