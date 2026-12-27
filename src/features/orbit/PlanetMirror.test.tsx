// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import axe from 'axe-core';
import { describe, expect, it, vi } from 'vitest';
import type { MirrorPlanet } from './labels';
import { PlanetMirror } from './PlanetMirror';

const ITEMS: readonly MirrorPlanet[] = [
  { id: 'a', title: 'Terminal', subtitle: 'Windows Terminal', badge: 3, urgency: 'now' },
  { id: 'b', title: 'Orbit OS', subtitle: null, badge: null, urgency: 'none' },
  { id: 'c', title: 'Calendar', subtitle: null, badge: 'new', urgency: 'soon' },
];

function renderMirror(overrides: Partial<Parameters<typeof PlanetMirror>[0]> = {}): {
  onKeyDown: ReturnType<typeof vi.fn>;
  onFocus: ReturnType<typeof vi.fn>;
  onBlur: ReturnType<typeof vi.fn>;
  onActivate: ReturnType<typeof vi.fn>;
  container: HTMLElement;
  unmount: () => void;
} {
  const onKeyDown = vi.fn();
  const onFocus = vi.fn();
  const onBlur = vi.fn();
  const onActivate = vi.fn();
  const { container, unmount } = render(
    <PlanetMirror
      items={ITEMS}
      activeId={null}
      announcement=""
      onKeyDown={onKeyDown}
      onFocus={onFocus}
      onBlur={onBlur}
      onActivate={onActivate}
      {...overrides}
    />,
  );
  return { onKeyDown, onFocus, onBlur, onActivate, container, unmount };
}

describe('PlanetMirror', () => {
  it('is a listbox with one option per planet, labelled from the planet data', () => {
    renderMirror();
    const listbox = screen.getByRole('listbox', { name: 'Planets' });
    expect(listbox).toBeInTheDocument();
    const options = screen.getAllByRole('option');
    expect(options.map((option) => option.textContent)).toEqual([
      'Terminal, Windows Terminal, badge 3, urgent',
      'Orbit OS',
      'Calendar, badge new, due soon',
    ]);
  });

  it('points aria-activedescendant at the active option', () => {
    renderMirror({ activeId: 'b' });
    const listbox = screen.getByRole('listbox');
    const active = screen.getByRole('option', { name: 'Orbit OS' });
    expect(listbox).toHaveAttribute('aria-activedescendant', active.id);
  });

  it('has no aria-activedescendant when nothing is active', () => {
    renderMirror({ activeId: null });
    expect(screen.getByRole('listbox')).not.toHaveAttribute('aria-activedescendant');
  });

  it('is one tab stop and forwards keys, focus and blur', async () => {
    const user = userEvent.setup();
    const { onKeyDown, onFocus, onBlur } = renderMirror();
    const listbox = screen.getByRole('listbox');
    expect(listbox).toHaveAttribute('tabindex', '0');
    await user.tab();
    expect(listbox).toHaveFocus();
    expect(onFocus).toHaveBeenCalledTimes(1);
    await user.keyboard('{ArrowRight}');
    expect(onKeyDown).toHaveBeenCalledTimes(1);
    await user.tab();
    expect(onBlur).toHaveBeenCalledTimes(1);
  });

  it('reports an activated option by planet id (screen reader click)', () => {
    const { onActivate } = renderMirror();
    fireEvent.click(screen.getByRole('option', { name: 'Orbit OS' }));
    expect(onActivate).toHaveBeenCalledExactlyOnceWith('b');
  });

  it('announces changes in a polite live region that is always present', () => {
    const { container } = renderMirror({ announcement: 'Gamma added.' });
    const status = screen.getByRole('status');
    expect(status).toHaveTextContent('Gamma added.');
    expect(status).toHaveAttribute('aria-live', 'polite');
    expect(container.querySelector('[role="status"]')).not.toBeNull();
  });

  it('renders no empty listbox when there are no planets, only the live region', () => {
    renderMirror({ items: [] });
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(screen.getByRole('status')).toBeInTheDocument();
  });

  it('has no axe violations with planets, with an active planet, and when empty', async () => {
    const options = { rules: { 'color-contrast': { enabled: false } } };
    for (const props of [{}, { activeId: 'c' }, { items: [] as readonly MirrorPlanet[] }]) {
      const { container, unmount } = renderMirror(props);
      const result = await axe.run(container, options);
      expect(result.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(' ')).join(' | ')}`)).toEqual([]);
      unmount();
    }
  });
});
