import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { PlanetsChanged } from '../ipc/generated';
import type { MappedPlanets } from '../ipc/mapping';

vi.mock('../ipc/client', () => ({
  ipc: {
    planets: { list: vi.fn() },
    events: { onPlanetsChanged: vi.fn() },
  },
}));

import { ipc } from '../ipc/client';
import type { IpcResult } from '../ipc/client';
import { usePlanetsStore } from './planets.store';

const listMock = vi.mocked(ipc.planets.list);
const onChangedMock = vi.mocked(ipc.events.onPlanetsChanged);

function mapped(ids: readonly string[]): MappedPlanets {
  return {
    planets: ids.map((id) => ({
      id,
      orbitId: 'projects',
      weight: 0.5,
      urgency: 'none' as const,
      pinnedSlot: null,
      hidden: false,
    })),
    display: new Map(
      ids.map((id) => [
        id,
        {
          id,
          providerId: 'fake',
          title: id,
          subtitle: null,
          icon: { kind: 'glyph' as const, id: 'orbit' },
          badge: null,
          primaryAction: 'open',
        },
      ]),
    ),
    orbitApps: { favorites: [], frequent: [], newlyAdded: [] },
  };
}

beforeEach(() => {
  vi.resetAllMocks();
  usePlanetsStore.setState({ planets: [], display: new Map(), status: 'idle', error: null });
});

describe('planets store', () => {
  it('starts empty and idle', () => {
    expect(usePlanetsStore.getState()).toMatchObject({ planets: [], status: 'idle', error: null });
  });

  it('loads engine planets and display data through the ipc client', async () => {
    listMock.mockResolvedValue({ ok: true, value: mapped(['a', 'b']) });
    await usePlanetsStore.getState().load();
    const state = usePlanetsStore.getState();
    expect(state.status).toBe('ready');
    expect(state.planets.map((planet) => planet.id)).toEqual(['a', 'b']);
    expect(state.display.get('a')?.title).toBe('a');
  });

  it('is loading only during the first list, not during reloads', async () => {
    const seen: string[] = [];
    const unsubscribe = usePlanetsStore.subscribe((state) => seen.push(state.status));
    listMock.mockResolvedValue({ ok: true, value: mapped(['a']) });
    await usePlanetsStore.getState().load();
    await usePlanetsStore.getState().load();
    unsubscribe();
    expect(seen.filter((status) => status === 'loading')).toHaveLength(1);
  });

  it('keeps the old planets and reports the error when a load fails', async () => {
    listMock.mockResolvedValueOnce({ ok: true, value: mapped(['a']) });
    await usePlanetsStore.getState().load();
    listMock.mockResolvedValueOnce({ ok: false, error: { code: 'transport', message: 'down' } });
    await usePlanetsStore.getState().load();
    const state = usePlanetsStore.getState();
    expect(state.status).toBe('error');
    expect(state.error?.code).toBe('transport');
    expect(state.planets.map((planet) => planet.id)).toEqual(['a']);
  });

  it('subscribes to planet changes first and lists only after that', async () => {
    const order: string[] = [];
    onChangedMock.mockImplementation(async () => {
      order.push('subscribe');
      return () => order.push('unlisten');
    });
    listMock.mockImplementation(async () => {
      order.push('list');
      return { ok: true, value: mapped(['a']) };
    });
    const stop = await usePlanetsStore.getState().start();
    expect(order).toEqual(['subscribe', 'list']);
    stop();
    expect(order).toEqual(['subscribe', 'list', 'unlisten']);
  });

  it('lists again when planets changed, and also when the event could not be read', async () => {
    let handler: (change: IpcResult<PlanetsChanged>) => void = () => undefined;
    onChangedMock.mockImplementation(async (next) => {
      handler = next;
      return () => undefined;
    });
    listMock.mockResolvedValue({ ok: true, value: mapped(['a']) });
    await usePlanetsStore.getState().start();
    expect(listMock).toHaveBeenCalledTimes(1);

    listMock.mockResolvedValue({ ok: true, value: mapped(['a', 'b']) });
    handler({ ok: true, value: { providerIds: ['fake'] } });
    await vi.waitFor(() => expect(usePlanetsStore.getState().planets).toHaveLength(2));

    handler({ ok: false, error: { code: 'transport', message: 'bad payload' } });
    await vi.waitFor(() => expect(listMock).toHaveBeenCalledTimes(3));
  });

  it('still loads when the event subscription fails (no Tauri in a plain browser)', async () => {
    onChangedMock.mockRejectedValue(new Error('no tauri'));
    listMock.mockResolvedValue({ ok: false, error: { code: 'transport', message: 'down' } });
    const stop = await usePlanetsStore.getState().start();
    expect(listMock).toHaveBeenCalledTimes(1);
    expect(usePlanetsStore.getState().status).toBe('error');
    expect(() => stop()).not.toThrow();
  });

  it('ignores a slow earlier list that finishes after a newer one', async () => {
    let releaseSlow: (result: IpcResult<MappedPlanets>) => void = () => undefined;
    listMock.mockReturnValueOnce(new Promise((resolve) => (releaseSlow = resolve)));
    listMock.mockResolvedValueOnce({ ok: true, value: mapped(['new']) });
    const slow = usePlanetsStore.getState().load();
    await usePlanetsStore.getState().load();
    releaseSlow({ ok: true, value: mapped(['old']) });
    await slow;
    expect(usePlanetsStore.getState().planets.map((planet) => planet.id)).toEqual(['new']);
  });
});
