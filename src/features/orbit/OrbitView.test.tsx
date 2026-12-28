// @vitest-environment jsdom
import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { EnginePlanet } from '../../engine';
import type { PlanetDisplay } from '../../ipc/mapping';

vi.mock('../../ipc/client', () => ({
  ipc: {
    planets: { list: vi.fn(), activate: vi.fn(), actions: vi.fn(), favorite: vi.fn(), unfavorite: vi.fn(), markSeen: vi.fn() },
    events: { onPlanetsChanged: vi.fn() },
    shell: { openOverlay: vi.fn(), dismissOverlay: vi.fn() },
  },
}));

import { ipc } from '../../ipc/client';
import type { ShellStatus_Serialize as ShellStatus } from '../../ipc/generated';
import { usePlanetsStore } from '../../state/planets.store';
import { useShellStore } from '../../state/shell.store';
import { useToastStore } from '../../state/toast.store';
import { useUiStore } from '../../state/ui.store';
import { OrbitView } from './OrbitView';
import type { RendererFactory, RendererLike } from './useOrbitRuntime';

const activateMock = vi.mocked(ipc.planets.activate);
const listMock = vi.mocked(ipc.planets.list);
const onChangedMock = vi.mocked(ipc.events.onPlanetsChanged);

function planet(id: string, orbitId: string, overrides: Partial<EnginePlanet> = {}): EnginePlanet {
  return { id, orbitId, weight: 0.5, urgency: 'none', pinnedSlot: null, hidden: false, ...overrides };
}

function display(id: string, title: string, overrides: Partial<PlanetDisplay> = {}): PlanetDisplay {
  return { id, providerId: 'apps', title, subtitle: null, icon: { kind: 'glyph', id: 'orbit' }, badge: null, primaryAction: 'open', ...overrides };
}

const RESTING: ShellStatus = {
  windowMode: 'desktop-bottom',
  state: 'resting',
  visibility: 'visible',
  safeMode: null,
  autostart: 'off',
  hotkeyConflicts: [],
    startupNotice: null,
};

const PLANETS = [
  planet('apps:a', 'favorites'),
  planet('apps:b', 'frequent', { urgency: 'now' }),
  planet('git:repo', 'projects'),
];
const DISPLAY = new Map([
  ['apps:a', display('apps:a', 'Alpha')],
  ['apps:b', display('apps:b', 'Beta', { subtitle: 'Project', badge: 2 })],
  ['git:repo', display('git:repo', 'Repo', { providerId: 'git' })],
]);
const ORBIT_APPS = { favorites: ['apps:a'], frequent: ['apps:b'], newlyAdded: [] };

type FakeRenderer = { readonly [K in keyof RendererLike]: ReturnType<typeof vi.fn> };

function fakeRenderer(): FakeRenderer {
  return { draw: vi.fn(), setIcons: vi.fn(), setPalette: vi.fn(), resize: vi.fn(), destroy: vi.fn() };
}

function mount(options: { factory?: RendererFactory } = {}): { renderer: FakeRenderer; factory: ReturnType<typeof vi.fn> } {
  const renderer = fakeRenderer();
  const factory = vi.fn(async () => renderer);
  render(<OrbitView createRenderer={options.factory ?? (factory as unknown as RendererFactory)} demo={null} />);
  return { renderer, factory };
}

beforeEach(() => {
  vi.resetAllMocks();
  usePlanetsStore.setState({ planets: PLANETS, display: DISPLAY, orbitApps: ORBIT_APPS, status: 'ready', error: null });
  listMock.mockResolvedValue({ ok: true, value: { planets: PLANETS, display: DISPLAY, orbitApps: ORBIT_APPS } });
  onChangedMock.mockResolvedValue(() => undefined);
  activateMock.mockResolvedValue({ ok: true, value: { message: null, usageRecorded: true } });
  useUiStore.setState({ view: 'orbit', onboardingComplete: true });
  useToastStore.getState().clear();
  useShellStore.setState({ status: null });
  vi.mocked(ipc.planets.actions).mockResolvedValue({ ok: true, value: [] });
});

describe('OrbitView', () => {
  it('mirrors the planets from the store in a listbox and keeps the canvas host out of the accessibility tree', async () => {
    mount();
    const options = await screen.findAllByRole('option');
    expect(options.map((option) => option.textContent).sort()).toEqual(['Alpha', 'Beta, Project, badge 2, urgent']);
    expect(document.querySelector('[data-orbit-host]')).toHaveAttribute('aria-hidden', 'true');
  });

  it('creates one renderer for the host and destroys it on unmount', async () => {
    const renderer = fakeRenderer();
    const factory = vi.fn(async () => renderer);
    const { unmount } = render(<OrbitView createRenderer={factory as unknown as RendererFactory} demo={null} />);
    await waitFor(() => expect(factory).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(renderer.setIcons).toHaveBeenCalled());
    unmount();
    expect(renderer.destroy).toHaveBeenCalled();
  });

  it('activates the focused planet with Enter through the planet activation command', async () => {
    const user = userEvent.setup();
    mount();
    await screen.findAllByRole('option');
    await user.tab();
    expect(screen.getByRole('listbox')).toHaveFocus();
    await user.keyboard('{ArrowRight}{Enter}');
    await waitFor(() => expect(activateMock).toHaveBeenCalledTimes(1));
    expect(['apps:a', 'apps:b']).toContain(activateMock.mock.calls[0]?.[0]);
  });

  it('moves aria-activedescendant with the arrow keys', async () => {
    const user = userEvent.setup();
    mount();
    await screen.findAllByRole('option');
    await user.tab();
    const first = screen.getByRole('listbox').getAttribute('aria-activedescendant');
    expect(first).toBeTruthy();
    await user.keyboard('{ArrowRight}');
    expect(screen.getByRole('listbox').getAttribute('aria-activedescendant')).toBeTruthy();
    await user.keyboard('{ArrowDown}');
    expect(screen.getByRole('listbox').getAttribute('aria-activedescendant')).not.toBe(first);
  });

  it('shows an error toast when activation fails', async () => {
    const user = userEvent.setup();
    activateMock.mockResolvedValue({ ok: false, error: { code: 'providerFailed', message: 'The provider could not do that.' } });
    mount();
    await screen.findAllByRole('option');
    await user.tab();
    await user.keyboard('{ArrowRight}{Enter}');
    await waitFor(() => expect(useToastStore.getState().toasts[0]?.tone).toBe('danger'));
    expect(useToastStore.getState().toasts[0]?.description).toBe('The provider could not do that.');
  });

  it('opens the action menu with Shift+Enter and runs the primary action from it', async () => {
    const user = userEvent.setup();
    mount();
    await screen.findAllByRole('option');
    await user.tab();
    await user.keyboard('{ArrowRight}{Shift>}{Enter}{/Shift}');
    const item = await screen.findByRole('menuitem', { name: 'Open' });
    expect(item).toHaveFocus();
    await user.keyboard('{Enter}');
    await waitFor(() => expect(activateMock).toHaveBeenCalledTimes(1));
    expect(activateMock.mock.calls[0]?.[1]).toBe('open');
    await waitFor(() => expect(screen.getByRole('listbox')).toHaveFocus());
  });

  it('offers every action Rust lists and runs the chosen one by its id', async () => {
    vi.mocked(ipc.planets.actions).mockResolvedValue({
      ok: true,
      value: [{ id: 'open', title: 'Open folder' }, { id: 'terminal', title: 'Open terminal here' }],
    });
    const user = userEvent.setup();
    mount();
    await user.tab();
    await user.keyboard('{ArrowRight}{Shift>}{Enter}{/Shift}');
    await user.click(await screen.findByRole('menuitem', { name: 'Open terminal here' }));
    await waitFor(() => expect(activateMock).toHaveBeenCalledTimes(1));
    expect(activateMock.mock.calls[0]?.[1]).toBe('terminal');
  });

  it('closes the action menu with Escape and returns focus to the orbit', async () => {
    const user = userEvent.setup();
    mount();
    await screen.findAllByRole('option');
    await user.tab();
    await user.keyboard('{ArrowRight}{Shift>}{Enter}{/Shift}');
    await screen.findByRole('menuitem', { name: 'Open' });
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull());
    await waitFor(() => expect(screen.getByRole('listbox')).toHaveFocus());
    expect(activateMock).not.toHaveBeenCalled();
  });

  it('opens the palette view with the / key', async () => {
    const user = userEvent.setup();
    mount();
    await screen.findAllByRole('option');
    await user.tab();
    await user.keyboard('/');
    expect(useUiStore.getState().view).toBe('palette');
  });

  it('leaves the orbit with Tab', async () => {
    const user = userEvent.setup();
    mount();
    await screen.findAllByRole('option');
    await user.tab();
    await user.tab();
    expect(screen.getByRole('listbox')).not.toHaveFocus();
    expect(screen.getByRole('button', { name: /Add a calendar/ })).toHaveFocus();
  });

  it('shows the empty-state hub text when there are no planets', async () => {
    const emptyOrbitApps = { favorites: [], frequent: [], newlyAdded: [] };
    usePlanetsStore.setState({ planets: [], display: new Map(), orbitApps: emptyOrbitApps, status: 'ready' });
    listMock.mockResolvedValue({ ok: true, value: { planets: [], display: new Map(), orbitApps: emptyOrbitApps } });
    mount();
    expect(await screen.findByText('No orbit apps yet')).toBeInTheDocument();
    expect(screen.queryByRole('listbox')).toBeNull();
  });

  it('does not flash the empty state while the first list is loading', () => {
    usePlanetsStore.setState({
      planets: [],
      display: new Map(),
      orbitApps: { favorites: [], frequent: [], newlyAdded: [] },
      status: 'idle',
    });
    listMock.mockReturnValue(new Promise(() => undefined));
    mount();
    expect(screen.queryByText('No orbit apps yet')).toBeNull();
  });

  it('announces added planets in the live region after the first list', async () => {
    const startPlanets = [planet('apps:a', 'favorites'), planet('git:repo', 'projects')];
    const startOrbitApps = { favorites: ['apps:a'], frequent: [], newlyAdded: [] };
    usePlanetsStore.setState({ planets: startPlanets, display: DISPLAY, orbitApps: startOrbitApps, status: 'ready' });
    listMock.mockResolvedValue({ ok: true, value: { planets: startPlanets, display: DISPLAY, orbitApps: startOrbitApps } });
    mount();
    await screen.findAllByRole('option');
    act(() => {
      usePlanetsStore.setState({
        planets: [...startPlanets, planet('apps:c', 'frequent')],
        display: new Map([...DISPLAY, ['apps:c', display('apps:c', 'Gamma')]]),
        orbitApps: { favorites: ['apps:a'], frequent: ['apps:c'], newlyAdded: ['apps:c'] },
      });
    });
    await waitFor(() => expect(screen.getByRole('status')).toHaveTextContent('Gamma added.'));
  });

  it('does not announce the first list', async () => {
    mount();
    await screen.findAllByRole('option');
    expect(screen.getByRole('status')).toHaveTextContent('');
  });

  it('shows a degraded message and a plain list of planets when the renderer cannot start', async () => {
    const user = userEvent.setup();
    const factory: RendererFactory = () => Promise.reject(new Error('no webgl'));
    mount({ factory });
    expect(await screen.findByRole('alert')).toHaveTextContent(/graphics/i);
    await user.click(await screen.findByRole('button', { name: 'Alpha' }));
    await waitFor(() => expect(activateMock).toHaveBeenCalledWith('apps:a', null));
  });

  it('focuses the planets when the overlay opens on the desktop, and drops the focus when it closes', async () => {
    useShellStore.setState({ status: RESTING });
    mount();
    await screen.findAllByRole('option');
    expect(screen.getByRole('listbox')).not.toHaveFocus();
    act(() => useShellStore.setState({ status: { ...RESTING, state: 'overlay' } }));
    expect(screen.getByRole('listbox')).toHaveFocus();
    act(() => useShellStore.setState({ status: RESTING }));
    expect(document.body).toHaveFocus();
  });

  it('leaves the focus of a floating window alone', async () => {
    useShellStore.setState({ status: { ...RESTING, windowMode: 'floating', state: 'overlay' } });
    mount();
    await screen.findAllByRole('option');
    expect(screen.getByRole('listbox')).not.toHaveFocus();
  });

  it('dismisses the overlay with Escape and opens it with a click on empty space', async () => {
    const user = userEvent.setup();
    mount();
    await screen.findAllByRole('option');
    await user.tab();
    await user.keyboard('{Escape}');
    expect(ipc.shell.dismissOverlay).toHaveBeenCalledTimes(1);
    const host = document.querySelector('[data-orbit-host]');
    if (host === null) throw new Error('no host');
    await user.pointer({ keys: '[MouseLeft]', target: host, coords: { offsetX: 5000, offsetY: 5000 } });
    expect(ipc.shell.openOverlay).toHaveBeenCalledTimes(1);
  });

  it('opens the Orbit menu on a right-click in empty space, cancels the native one, and closes with Escape', async () => {
    const user = userEvent.setup();
    mount();
    await screen.findAllByRole('option');
    const host = document.querySelector('[data-orbit-host]');
    if (host === null) throw new Error('no host');
    let prevented = false;
    document.addEventListener('contextmenu', (event) => {
      prevented = event.defaultPrevented;
    });
    await user.pointer({ keys: '[MouseRight]', target: host, coords: { offsetX: 5000, offsetY: 5000 } });
    expect(prevented).toBe(true);
    expect(await screen.findByRole('menu')).toBeInTheDocument();
    expect(screen.getAllByRole('menuitem').map((item) => item.textContent)).toEqual(['Add app', 'Settings']);
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull());
    expect(ipc.shell.openOverlay).not.toHaveBeenCalled();
  });

  it('Settings in the empty-space menu goes to settings', async () => {
    const user = userEvent.setup();
    mount();
    await screen.findAllByRole('option');
    const host = document.querySelector('[data-orbit-host]');
    if (host === null) throw new Error('no host');
    await user.pointer({ keys: '[MouseRight]', target: host, coords: { offsetX: 5000, offsetY: 5000 } });
    await user.click(await screen.findByRole('menuitem', { name: 'Settings' }));
    expect(useUiStore.getState().view).toBe('settings');
  });

  it('goes to settings from the toolbar button', async () => {
    const user = userEvent.setup();
    mount();
    await user.click(await screen.findByRole('button', { name: 'Settings' }));
    expect(useUiStore.getState().view).toBe('settings');
  });

  it('closing the action menu with an outside click does not steal focus to the listbox', async () => {
    const user = userEvent.setup();
    mount();
    await screen.findAllByRole('option');
    await user.tab();
    await user.keyboard('{Shift>}{Enter}{/Shift}');
    expect(await screen.findByRole('menu')).toBeInTheDocument();
    await user.pointer({ keys: '[MouseLeft]', target: document.body });
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull());
    expect(screen.getByRole('listbox')).not.toHaveFocus();
  });
});

describe('first frame', () => {
  beforeEach(() => useUiStore.setState({ hasDrawnOrbit: false }));

  it('is reported after the renderer has drawn, even while the window is still hidden', async () => {
    useShellStore.setState({ status: { ...RESTING, visibility: 'hidden' } });
    const { renderer } = mount();
    await waitFor(() => expect(useUiStore.getState().hasDrawnOrbit).toBe(true));
    expect(renderer.draw).toHaveBeenCalled();
  });

  it('is reported for the degraded panel when the renderer cannot start', async () => {
    mount({ factory: () => Promise.reject(new Error('no webgl')) });
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(useUiStore.getState().hasDrawnOrbit).toBe(true);
  });
});
