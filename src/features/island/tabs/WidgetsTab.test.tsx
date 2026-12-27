// @vitest-environment jsdom
import { act, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../../../ipc/client', () => ({
  ipc: { widgets: { sample: vi.fn(), reset: vi.fn() } },
}));

import { ipc } from '../../../ipc/client';
import type { WidgetStats_Serialize as WidgetStats } from '../../../ipc/generated';
import WidgetsTab from './WidgetsTab';

const ok = <T,>(value: T): { ok: true; value: T } => ({ ok: true, value });

const STATS: WidgetStats = {
  available: true,
  cpuPercent: 12,
  memoryPercent: 64,
  memoryUsedMib: 10240,
  memoryTotalMib: 16384,
  diskFreeGib: 125,
  diskTotalGib: 475,
  uptimeSecs: 93_784,
  battery: { percent: 81, charging: false, onAc: false },
};

async function flush(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
  });
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.resetAllMocks();
  vi.mocked(ipc.widgets.sample).mockResolvedValue(ok(STATS));
  vi.mocked(ipc.widgets.reset).mockResolvedValue(ok(null));
});

afterEach(() => {
  vi.useRealTimers();
});

describe('WidgetsTab', () => {
  it('shows the system numbers once the first sample arrives', async () => {
    render(<WidgetsTab visible worldClocks={[]} />);
    await flush();
    expect(screen.getByText('12%')).toBeTruthy();
    expect(screen.getByText('10.0 of 16.0 GB')).toBeTruthy();
    expect(screen.getByText('125 GB free of 475 GB')).toBeTruthy();
    expect(screen.getByText('1 d 2 h')).toBeTruthy();
    expect(screen.getByText('81%')).toBeTruthy();
  });

  it('samples once a second while visible', async () => {
    render(<WidgetsTab visible worldClocks={[]} />);
    await flush();
    expect(ipc.widgets.sample).toHaveBeenCalledTimes(1);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(3000);
    });
    expect(ipc.widgets.sample).toHaveBeenCalledTimes(4);
  });

  it('does not sample at all while the island is hidden', async () => {
    render(<WidgetsTab visible={false} worldClocks={[]} />);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5000);
    });
    expect(ipc.widgets.sample).not.toHaveBeenCalled();
  });

  it('stops sampling and resets the baseline when it goes away', async () => {
    const view = render(<WidgetsTab visible worldClocks={[]} />);
    await flush();
    view.unmount();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5000);
    });
    expect(ipc.widgets.sample).toHaveBeenCalledTimes(1);
    expect(ipc.widgets.reset).toHaveBeenCalledTimes(1);
  });

  it('shows "…" for the CPU until a second sample gives a figure', async () => {
    vi.mocked(ipc.widgets.sample).mockResolvedValue(ok({ ...STATS, cpuPercent: null }));
    render(<WidgetsTab visible worldClocks={[]} />);
    await flush();
    expect(screen.getByText('…')).toBeTruthy();
  });

  it('leaves out the battery on a machine without one', async () => {
    vi.mocked(ipc.widgets.sample).mockResolvedValue(ok({ ...STATS, battery: null }));
    render(<WidgetsTab visible worldClocks={[]} />);
    await flush();
    expect(screen.queryByText(/Battery/)).toBeNull();
  });

  it('says so on a platform without system numbers and still shows clocks', async () => {
    vi.mocked(ipc.widgets.sample).mockResolvedValue(
      ok({ ...STATS, available: false, battery: null, cpuPercent: null }),
    );
    render(<WidgetsTab visible worldClocks={['Europe/Istanbul']} />);
    await flush();
    expect(screen.getByText(/not available on this platform/)).toBeTruthy();
    expect(screen.getByText('Istanbul')).toBeTruthy();
    expect(screen.queryByText('CPU')).toBeNull();
  });

  it('says what went wrong when the read fails', async () => {
    vi.mocked(ipc.widgets.sample).mockResolvedValue({ ok: false, error: { code: 'providerFailed', message: 'x' } });
    render(<WidgetsTab visible worldClocks={[]} />);
    await flush();
    expect(screen.getByRole('alert').textContent).toContain('could not be read');
  });

  it('lists the chosen clocks, skips a zone the runtime does not know and explains an empty list', async () => {
    const view = render(<WidgetsTab visible worldClocks={['Europe/Istanbul', 'Mars/Olympus', 'Asia/Tokyo']} />);
    await flush();
    expect(screen.getByRole('list', { name: 'World clocks' }).querySelectorAll('li')).toHaveLength(2);
    view.rerender(<WidgetsTab visible worldClocks={[]} />);
    expect(screen.getByText(/No world clocks yet/)).toBeTruthy();
  });
});
