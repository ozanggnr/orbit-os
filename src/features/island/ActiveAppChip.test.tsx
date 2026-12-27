// @vitest-environment jsdom
import { act, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../../ipc/client', () => ({
  ipc: {
    activeApp: { get: vi.fn(), icon: vi.fn() },
    events: { onActiveAppChanged: vi.fn() },
  },
}));

// The picture itself is composed on a canvas, which jsdom lacks. The shared path has its own tests; here the
// composed URL is replaced by a stub that still asks for the icon bytes, as the real one does.
vi.mock('../../shared/appImage/useAppImageChoice', () => ({ useAppImageChoice: () => 'auto' }));
vi.mock('../../shared/appImage/appImageUrl', () => ({
  cachedAppImageUrl: () => null,
  appImageUrl: async (_source: string, id: string, _choice: string, load: (id: string) => Promise<unknown>) => {
    await load(id);
    return 'blob:icon';
  },
}));

import { ipc } from '../../ipc/client';
import type { ActiveApp_Serialize as ActiveApp } from '../../ipc/generated';
import { ActiveAppChip, useActiveApp } from './ActiveAppChip';

const ok = <T,>(value: T): { ok: true; value: T } => ({ ok: true, value });
type Handler = (result: { ok: true; value: ActiveApp | null }) => void;

let push: Handler = () => undefined;

function Probe(): ReturnType<typeof ActiveAppChip> | null {
  const app = useActiveApp();
  return app === null ? null : <ActiveAppChip app={app} />;
}

beforeEach(() => {
  vi.resetAllMocks();
  push = () => undefined;
  vi.mocked(ipc.events.onActiveAppChanged).mockImplementation((handler) => {
    push = handler as Handler;
    return Promise.resolve(() => undefined);
  });
  vi.mocked(ipc.activeApp.get).mockResolvedValue(ok(null));
  vi.mocked(ipc.activeApp.icon).mockResolvedValue(ok(new Uint8Array(0)));
});

describe('ActiveAppChip', () => {
  it('renders nothing while the setting is off (Rust answers null)', async () => {
    render(<Probe />);
    await waitFor(() => expect(ipc.activeApp.get).toHaveBeenCalled());
    expect(screen.queryByTestId('island-active-app')).toBeNull();
    expect(ipc.activeApp.icon).not.toHaveBeenCalled();
  });

  it('shows the name that Rust sent and nothing else', async () => {
    vi.mocked(ipc.activeApp.get).mockResolvedValue(ok({ name: 'Notepad', iconKey: null }));
    render(<Probe />);
    expect((await screen.findByTestId('island-active-app')).textContent).toBe('Notepad');
    expect(ipc.activeApp.icon).not.toHaveBeenCalled();
  });

  it('follows change events and clears when Rust sends null', async () => {
    render(<Probe />);
    await waitFor(() => expect(ipc.activeApp.get).toHaveBeenCalled());
    act(() => push(ok({ name: 'Code', iconKey: null })));
    expect((await screen.findByTestId('island-active-app')).textContent).toBe('Code');
    act(() => push(ok(null)));
    await waitFor(() => expect(screen.queryByTestId('island-active-app')).toBeNull());
  });

  it('fetches the icon for the key it was given and draws it as decoration', async () => {
    vi.mocked(ipc.activeApp.icon).mockResolvedValue(ok(new Uint8Array([1, 2, 3])));
    const { container } = render(<ActiveAppChip app={{ name: 'Code', iconKey: 'abc' }} />);
    await waitFor(() => expect(container.querySelector('img')?.getAttribute('src')).toBe('blob:icon'));
    expect(ipc.activeApp.icon).toHaveBeenCalledWith('abc');
    expect(container.querySelector('img')?.getAttribute('aria-hidden')).toBe('true');
  });
});
