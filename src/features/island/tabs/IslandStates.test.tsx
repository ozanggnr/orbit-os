// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { IslandErrorState, IslandSkeleton } from './IslandStates';

afterEach(cleanup);

describe('island states', () => {
  it('announces a skeleton by its label and draws the requested rows', () => {
    render(<IslandSkeleton label="Loading workbench" rows={3} />);
    const status = screen.getByRole('status', { name: 'Loading workbench' });
    expect(status.children).toHaveLength(3);
  });

  it('shows one alert with a title, a next step, and an optional Retry action', async () => {
    const user = userEvent.setup();
    const onRetry = vi.fn();
    render(<IslandErrorState title="Could not load" hint="Try loading again." onRetry={onRetry} />);
    expect(screen.getByRole('alert').textContent).toContain('Could not load');
    expect(screen.getByRole('alert').textContent).toContain('Try loading again.');
    await user.click(screen.getByRole('button', { name: 'Retry' }));
    expect(onRetry).toHaveBeenCalledOnce();
  });

  it('omits the Retry button when no handler is provided', () => {
    render(<IslandErrorState title="Could not load" hint="No retry available." />);
    expect(screen.queryByRole('button', { name: 'Retry' })).toBeNull();
  });
});
