// @vitest-environment jsdom
import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import type { UpdateSnapshot_Serialize as UpdateSnapshot } from '../../ipc/generated';
import { useUpdateStore } from '../../state/update.store';
import { UpdatesSection } from './UpdatesSection';

function show(status: UpdateSnapshot['status']): void {
  useUpdateStore.setState({ snapshot: { status, currentVersion: '0.1.0', lastCheckedMs: null } });
}

beforeEach(() => useUpdateStore.setState({ snapshot: null }));

describe('UpdatesSection', () => {
  it('shows nothing before Rust has answered', () => {
    const { container } = render(<UpdatesSection />);
    expect(container).toBeEmptyDOMElement();
  });

  it('offers Check now and the version when idle', () => {
    show({ kind: 'idle' });
    render(<UpdatesSection />);
    expect(screen.getByRole('button', { name: 'Check now' })).toBeEnabled();
    expect(screen.getByText('Version 0.1.0')).toBeInTheDocument();
  });

  it('offers only Restart to update when a verified update is ready', () => {
    show({ kind: 'ready', version: '0.2.0' });
    render(<UpdatesSection />);
    expect(screen.getByRole('button', { name: 'Restart to update' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Check now' })).toBeNull();
  });

  it('says quietly that GitHub was not reachable', () => {
    show({ kind: 'offline' });
    render(<UpdatesSection />);
    expect(screen.getByRole('status')).toHaveTextContent('Could not reach GitHub');
  });

  it('disables Check now while checking', () => {
    show({ kind: 'checking' });
    render(<UpdatesSection />);
    expect(screen.getByRole('button', { name: 'Check now' })).toBeDisabled();
  });
});
