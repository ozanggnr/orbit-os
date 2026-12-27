// @vitest-environment jsdom
import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState } from 'react';
import type { ReactElement } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { useToastStore } from '../../state/toast.store';
import { Settings } from '../icons';
import { Badge, Button, Dialog, IconButton, Input, Kbd, Menu, Panel, SegmentedControl, Select, Switch, ToastRegion, Tooltip } from '.';

describe('Button and IconButton', () => {
  it('fires onClick, and not when disabled', async () => {
    const user = userEvent.setup();
    const onClick = vi.fn();
    render(
      <>
        <Button onClick={onClick}>Go</Button>
        <Button disabled onClick={onClick}>
          Stop
        </Button>
      </>,
    );
    await user.click(screen.getByRole('button', { name: 'Go' }));
    await user.click(screen.getByRole('button', { name: 'Stop' }));
    expect(onClick).toHaveBeenCalledTimes(1);
  });

  it('is reachable by Tab and activates with Enter and Space', async () => {
    const user = userEvent.setup();
    const onClick = vi.fn();
    render(<Button onClick={onClick}>Go</Button>);
    await user.tab();
    expect(screen.getByRole('button', { name: 'Go' })).toHaveFocus();
    await user.keyboard('{Enter}');
    await user.keyboard(' ');
    expect(onClick).toHaveBeenCalledTimes(2);
  });

  it('gives an icon button its accessible name and a described tooltip', () => {
    render(<IconButton icon={Settings} label="Settings" />);
    const button = screen.getByRole('button', { name: 'Settings' });
    expect(button).toHaveAttribute('aria-describedby', screen.getByRole('tooltip', { hidden: true }).id);
  });
});

describe('Tooltip', () => {
  it('opens on focus and closes with Escape', async () => {
    const user = userEvent.setup();
    render(
      <Tooltip content="Hint">
        <Button>Target</Button>
      </Tooltip>,
    );
    const tip = screen.getByRole('tooltip', { hidden: true });
    expect(tip).toHaveAttribute('data-open', 'false');
    await user.tab();
    await waitFor(() => expect(tip).toHaveAttribute('data-open', 'true'));
    await user.keyboard('{Escape}');
    expect(tip).toHaveAttribute('data-open', 'false');
  });
});

describe('Switch', () => {
  function Harness({ disabled = false }: { readonly disabled?: boolean }): ReactElement {
    const [checked, setChecked] = useState(false);
    return <Switch label="Autostart" description="Later." checked={checked} onCheckedChange={setChecked} disabled={disabled} />;
  }

  it('exposes role switch with a name and description, and toggles by keyboard', async () => {
    const user = userEvent.setup();
    render(<Harness />);
    const control = screen.getByRole('switch', { name: 'Autostart' });
    expect(control).toHaveAccessibleDescription('Later.');
    expect(control).toHaveAttribute('aria-checked', 'false');
    await user.tab();
    await user.keyboard(' ');
    expect(control).toHaveAttribute('aria-checked', 'true');
    await user.keyboard('{Enter}');
    expect(control).toHaveAttribute('aria-checked', 'false');
  });

  it('is skipped by Tab when disabled', async () => {
    const user = userEvent.setup();
    render(<Harness disabled />);
    await user.tab();
    expect(screen.getByRole('switch')).toBeDisabled();
    expect(screen.getByRole('switch')).not.toHaveFocus();
  });
});

describe('SegmentedControl', () => {
  const options = [
    { value: 'a', label: 'Alpha' },
    { value: 'b', label: 'Beta' },
    { value: 'c', label: 'Gamma' },
  ] as const;

  function Harness(): ReactElement {
    const [value, setValue] = useState<'a' | 'b' | 'c'>('a');
    return <SegmentedControl ariaLabel="Letters" options={options} value={value} onValueChange={setValue} />;
  }

  it('is a radiogroup with a roving tab stop', () => {
    render(<Harness />);
    expect(screen.getByRole('radiogroup', { name: 'Letters' })).toBeInTheDocument();
    expect(screen.getByRole('radio', { name: 'Alpha' })).toHaveAttribute('tabindex', '0');
    expect(screen.getByRole('radio', { name: 'Beta' })).toHaveAttribute('tabindex', '-1');
  });

  it('moves and selects with arrows, wraps, and jumps with Home and End', async () => {
    const user = userEvent.setup();
    render(<Harness />);
    await user.tab();
    await user.keyboard('{ArrowRight}');
    expect(screen.getByRole('radio', { name: 'Beta' })).toBeChecked();
    expect(screen.getByRole('radio', { name: 'Beta' })).toHaveFocus();
    await user.keyboard('{End}');
    expect(screen.getByRole('radio', { name: 'Gamma' })).toBeChecked();
    await user.keyboard('{ArrowRight}');
    expect(screen.getByRole('radio', { name: 'Alpha' })).toBeChecked();
    await user.keyboard('{ArrowLeft}');
    expect(screen.getByRole('radio', { name: 'Gamma' })).toHaveFocus();
    await user.keyboard('{Home}');
    expect(screen.getByRole('radio', { name: 'Alpha' })).toBeChecked();
  });
});

describe('Input and Select', () => {
  it('links label, hint and error, and flags invalid state', () => {
    render(<Input label="Name" hint="Shown in the hub." error="Required." />);
    const input = screen.getByLabelText('Name');
    expect(input).toHaveAccessibleDescription('Shown in the hub. Required.');
    expect(input).toHaveAttribute('aria-invalid', 'true');
  });

  it('does not mark a valid input invalid', () => {
    render(<Input label="Name" />);
    expect(screen.getByLabelText('Name')).not.toHaveAttribute('aria-invalid');
  });

  it('reports the chosen select value', async () => {
    const user = userEvent.setup();
    const onValueChange = vi.fn();
    render(
      <Select
        label="Mode"
        value="engineer"
        options={[
          { value: 'engineer', label: 'Engineer' },
          { value: 'business', label: 'Business' },
        ]}
        onValueChange={onValueChange}
      />,
    );
    await user.selectOptions(screen.getByLabelText('Mode'), 'business');
    expect(onValueChange).toHaveBeenCalledWith('business');
  });
});

describe('static primitives', () => {
  it('renders Badge text, Kbd keys and Panel children', () => {
    render(
      <Panel aria-label="Box">
        <Badge tone="success">Ready</Badge>
        <Kbd keys="Ctrl+Alt+Space" />
      </Panel>,
    );
    expect(screen.getByLabelText('Box')).toHaveTextContent('Ready');
    expect(screen.getAllByText(/^(Ctrl|Alt|Space)$/)).toHaveLength(3);
  });
});

describe('Menu', () => {
  function setup(onSelect = vi.fn()) {
    render(
      <>
        <Menu
          trigger="Actions"
          items={[
            { id: 'open', label: 'Open', onSelect },
            { id: 'off', label: 'Off', disabled: true, onSelect },
            { id: 'pin', label: 'Pin', onSelect },
          ]}
        />
        <button type="button">After</button>
      </>,
    );
    return { onSelect, trigger: screen.getByRole('button', { name: 'Actions' }) };
  }

  it('opens with ArrowDown, focuses the first item and exposes menu roles', async () => {
    const user = userEvent.setup();
    const { trigger } = setup();
    expect(trigger).toHaveAttribute('aria-haspopup', 'menu');
    expect(trigger).toHaveAttribute('aria-expanded', 'false');
    trigger.focus();
    await user.keyboard('{ArrowDown}');
    expect(trigger).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByRole('menu')).toHaveAccessibleName('Actions');
    expect(screen.getByRole('menuitem', { name: 'Open' })).toHaveFocus();
  });

  it('wraps arrows over enabled items only and types ahead', async () => {
    const user = userEvent.setup();
    const { trigger } = setup();
    await user.click(trigger);
    await user.keyboard('{ArrowDown}');
    expect(screen.getByRole('menuitem', { name: 'Pin' })).toHaveFocus();
    await user.keyboard('{ArrowDown}');
    expect(screen.getByRole('menuitem', { name: 'Open' })).toHaveFocus();
    await user.keyboard('{ArrowUp}');
    expect(screen.getByRole('menuitem', { name: 'Pin' })).toHaveFocus();
    await user.keyboard('o');
    expect(screen.getByRole('menuitem', { name: 'Open' })).toHaveFocus();
    await user.keyboard('{End}');
    expect(screen.getByRole('menuitem', { name: 'Pin' })).toHaveFocus();
    await user.keyboard('{Home}');
    expect(screen.getByRole('menuitem', { name: 'Open' })).toHaveFocus();
  });

  it('closes on Escape and returns focus to the trigger', async () => {
    const user = userEvent.setup();
    const { trigger } = setup();
    await user.click(trigger);
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('menu')).not.toBeInTheDocument());
    expect(trigger).toHaveFocus();
  });

  it('keeps focus in the menu on Tab by closing it and restoring the trigger', async () => {
    const user = userEvent.setup();
    const { trigger } = setup();
    await user.click(trigger);
    await user.tab();
    expect(trigger).toHaveFocus();
    await waitFor(() => expect(screen.queryByRole('menu')).not.toBeInTheDocument());
  });

  it('runs the chosen item, closes, and restores focus; outside click also closes', async () => {
    const user = userEvent.setup();
    const { trigger, onSelect } = setup();
    await user.click(trigger);
    await user.click(screen.getByRole('menuitem', { name: 'Pin' }));
    expect(onSelect).toHaveBeenCalledTimes(1);
    expect(trigger).toHaveFocus();
    await user.click(trigger);
    await user.click(screen.getByRole('button', { name: 'After' }));
    await waitFor(() => expect(screen.queryByRole('menu')).not.toBeInTheDocument());
  });
});

describe('Dialog', () => {
  function Harness({ dismissible = true }: { readonly dismissible?: boolean }): ReactElement {
    const [open, setOpen] = useState(false);
    return (
      <div id="root">
        <Button onClick={() => setOpen(true)}>Open</Button>
        <Dialog
          open={open}
          onClose={() => setOpen(false)}
          title="Confirm"
          description="Are you sure?"
          dismissible={dismissible}
          footer={
            <>
              <Button onClick={() => setOpen(false)}>Cancel</Button>
              <Button variant="primary" onClick={() => setOpen(false)}>
                Yes
              </Button>
            </>
          }
        />
      </div>
    );
  }

  it('is a labelled modal dialog, moves focus in and makes the app inert', async () => {
    const user = userEvent.setup();
    render(<Harness />);
    await user.click(screen.getByRole('button', { name: 'Open' }));
    const dialog = await screen.findByRole('dialog', { name: 'Confirm' });
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    expect(dialog).toHaveAccessibleDescription('Are you sure?');
    expect(screen.getByRole('button', { name: 'Cancel' })).toHaveFocus();
    expect(document.getElementById('root')).toHaveAttribute('inert');
  });

  it('traps Tab and Shift+Tab inside the dialog', async () => {
    const user = userEvent.setup();
    render(<Harness />);
    await user.click(screen.getByRole('button', { name: 'Open' }));
    await screen.findByRole('dialog');
    await user.tab();
    expect(screen.getByRole('button', { name: 'Yes' })).toHaveFocus();
    await user.tab();
    expect(screen.getByRole('button', { name: 'Cancel' })).toHaveFocus();
    await user.tab({ shift: true });
    expect(screen.getByRole('button', { name: 'Yes' })).toHaveFocus();
  });

  it('closes on Escape and restores focus to the opener', async () => {
    const user = userEvent.setup();
    render(<Harness />);
    const opener = screen.getByRole('button', { name: 'Open' });
    await user.click(opener);
    await screen.findByRole('dialog');
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(opener).toHaveFocus();
    expect(document.getElementById('root')).not.toHaveAttribute('inert');
  });

  it('ignores Escape when not dismissible', async () => {
    const user = userEvent.setup();
    render(<Harness dismissible={false} />);
    await user.click(screen.getByRole('button', { name: 'Open' }));
    await screen.findByRole('dialog');
    await user.keyboard('{Escape}');
    expect(screen.getByRole('dialog')).toBeInTheDocument();
  });
});

describe('Toast', () => {
  it('announces calm toasts politely and errors as alerts, and dismisses on request', async () => {
    const user = userEvent.setup();
    render(<ToastRegion />);
    act(() => {
      useToastStore.getState().clear();
      useToastStore.getState().push({ title: 'Saved', tone: 'success' });
      useToastStore.getState().push({ title: 'Failed', tone: 'danger', description: 'Try again.' });
    });
    expect(screen.getByRole('status')).toHaveTextContent('Saved');
    expect(screen.getByRole('alert')).toHaveTextContent('Failed');
    const dismissButtons = screen.getAllByRole('button', { name: 'Dismiss notification' });
    await user.click(dismissButtons[0] as HTMLElement);
    await waitFor(() => expect(screen.queryByText('Saved')).not.toBeInTheDocument());
  });
});

describe('Menu: controlled mode', () => {
  it('opens and closes from the outside and reports changes without moving focus when the trigger is hidden', async () => {
    const user = userEvent.setup();
    const onOpenChange = vi.fn();
    const onSelect = vi.fn();
    const items = [{ id: 'open', label: 'Open', onSelect }];
    const { rerender } = render(<Menu trigger="Actions" items={items} open={false} onOpenChange={onOpenChange} hideTrigger />);
    expect(screen.queryByRole('menu')).toBeNull();
    expect(screen.queryByRole('button')).toBeNull();

    rerender(<Menu trigger="Actions" items={items} open onOpenChange={onOpenChange} hideTrigger />);
    expect(await screen.findByRole('menuitem', { name: 'Open' })).toHaveFocus();

    await user.keyboard('{Escape}');
    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(document.activeElement).not.toBe(document.querySelector('button[aria-haspopup]'));
  });

  it('runs the selected item and asks to close', async () => {
    const user = userEvent.setup();
    const onOpenChange = vi.fn();
    const onSelect = vi.fn();
    render(<Menu trigger="Actions" items={[{ id: 'open', label: 'Open', onSelect }]} open onOpenChange={onOpenChange} hideTrigger />);
    await user.click(await screen.findByRole('menuitem', { name: 'Open' }));
    expect(onSelect).toHaveBeenCalledTimes(1);
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });
});
