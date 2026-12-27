// @vitest-environment jsdom
import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../../ipc/client', () => ({
  ipc: { app: { exitRequest: vi.fn(), exitConfirm: vi.fn() } },
}));

import { ipc } from '../../ipc/client';
import { ExitControl, EXIT_COPY, EXIT_PROMPT_MS } from './ExitControl';

const ok = <T,>(value: T): { ok: true; value: T } => ({ ok: true, value });

beforeEach(() => {
  vi.resetAllMocks();
});
afterEach(() => {
  vi.useRealTimers();
});

describe('ExitControl', () => {
  it('asks first, says what happens, and exits only after the second press', async () => {
    const user = userEvent.setup();
    vi.mocked(ipc.app.exitRequest).mockResolvedValue(ok({ kind: 'needsConfirm', token: 't1' }));
    vi.mocked(ipc.app.exitConfirm).mockResolvedValue(ok({ kind: 'exiting' }));
    render(<ExitControl />);
    await user.click(screen.getByRole('button', { name: 'Exit Orbit OS' }));
    expect(ipc.app.exitConfirm).not.toHaveBeenCalled();
    expect(screen.getByText(/restores the normal Windows view|brings back the normal Windows view/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Keep running' })).toHaveFocus();
    await user.click(screen.getAllByRole('button', { name: 'Exit Orbit OS' })[0]!);
    expect(ipc.app.exitConfirm).toHaveBeenCalledExactlyOnceWith('t1');
    expect(await screen.findByText(EXIT_COPY.exiting)).toBeInTheDocument();
  });

  it('Keep running closes the prompt without exiting', async () => {
    const user = userEvent.setup();
    vi.mocked(ipc.app.exitRequest).mockResolvedValue(ok({ kind: 'needsConfirm', token: 't1' }));
    render(<ExitControl />);
    await user.click(screen.getByRole('button', { name: 'Exit Orbit OS' }));
    await user.click(screen.getByRole('button', { name: 'Keep running' }));
    expect(screen.queryByRole('group')).toBeNull();
    expect(ipc.app.exitConfirm).not.toHaveBeenCalled();
  });

  it('Esc closes the prompt', async () => {
    const user = userEvent.setup();
    vi.mocked(ipc.app.exitRequest).mockResolvedValue(ok({ kind: 'needsConfirm', token: 't1' }));
    render(<ExitControl />);
    await user.click(screen.getByRole('button', { name: 'Exit Orbit OS' }));
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('group')).toBeNull();
  });

  it('the prompt expires before the token does', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    vi.mocked(ipc.app.exitRequest).mockResolvedValue(ok({ kind: 'needsConfirm', token: 't1' }));
    render(<ExitControl />);
    await act(async () => {
      screen.getByRole('button', { name: 'Exit Orbit OS' }).click();
    });
    await waitFor(() => expect(screen.getByRole('group')).toBeInTheDocument());
    act(() => {
      vi.advanceTimersByTime(EXIT_PROMPT_MS + 10);
    });
    expect(screen.queryByRole('group')).toBeNull();
    expect(screen.getByTestId('exit-note')).toHaveTextContent(EXIT_COPY.expired);
    expect(EXIT_PROMPT_MS).toBeLessThan(5_000);
  });

  it('tells the user when Rust refuses', async () => {
    const user = userEvent.setup();
    vi.mocked(ipc.app.exitRequest).mockResolvedValue(ok({ kind: 'rateLimited' }));
    render(<ExitControl />);
    await user.click(screen.getByRole('button', { name: 'Exit Orbit OS' }));
    expect(await screen.findByText(EXIT_COPY.refused)).toBeInTheDocument();
    expect(screen.queryByRole('group')).toBeNull();
  });
});
