// Settings → Dock section (UI-4, ADR-0026): enable toggle, visibility mode, magnification,
// running apps, battery readout, optional global dock slot hotkeys, and pinned apps list.
import type { ReactElement } from 'react';
import type { DockHotkeyModifier, DockVisibility } from '../../ipc/generated';
import { usePlanetsStore } from '../../state/planets.store';
import { useSettingsStore } from '../../state/settings.store';
import { useShellStore } from '../../state/shell.store';
import { ArrowDown, ArrowUp, Trash2 } from '../../ui/icons';
import { IconButton, SegmentedControl, Select, Switch } from '../../ui/primitives';
import type { SegmentOption, SelectOption } from '../../ui/primitives';
import { movePinByOffset } from '../dock/dockMath';
import styles from './Settings.module.css';

const VISIBILITY_OPTIONS: readonly SegmentOption<DockVisibility>[] = [
  { value: 'smart', label: 'Smart' },
  { value: 'always', label: 'Always' },
  { value: 'autohide', label: 'Auto-hide' },
];

const HOTKEY_OPTIONS: readonly SelectOption<DockHotkeyModifier>[] = [
  { value: 'off', label: 'Off (default)' },
  { value: 'ctrl-alt', label: 'Ctrl + Alt + 0..9' },
  { value: 'ctrl-alt-shift', label: 'Ctrl + Alt + Shift + 0..9' },
  { value: 'alt-shift', label: 'Alt + Shift + 0..9' },
];

const NO_CONFLICTS: readonly string[] = [];

export function DockSection(): ReactElement {
  const values = useSettingsStore((state) => state.values);
  const {
    setDockEnabled,
    setDockVisibility,
    setDockMagnification,
    setDockShowRunning,
    setDockShowBattery,
    setDockHotkeys,
    setDockPins,
  } = useSettingsStore.getState();
  const display = usePlanetsStore((state) => state.display);
  const conflicts = useShellStore((state) => state.status?.hotkeyConflicts ?? NO_CONFLICTS);
  const dockConflicts = conflicts.filter((c) => /\+[0-9]$/.test(c));

  const labelForPin = (key: string): string => {
    const meta = display.get(key);
    if (meta?.title) return meta.title;
    if (key.startsWith('apps:')) return key.slice(5);
    return `Pinned app (${key.slice(0, 10)})`;
  };

  return (
    <div className={styles['section']}>
      <h2 id="settings-dock" className={styles['heading']}>
        Dock
      </h2>
      <Switch
        label="Show bottom dock"
        description="Floating bar above the taskbar for pinned and running apps. Off in safe mode."
        checked={values.dockEnabled}
        onCheckedChange={(on) => void setDockEnabled(on)}
      />
      <div className={styles['field']}>
        <span className={styles['label']}>Visibility</span>
        <SegmentedControl
          ariaLabel="Dock visibility"
          options={VISIBILITY_OPTIONS}
          value={values.dockVisibility}
          onValueChange={(mode) => void setDockVisibility(mode)}
        />
        <p className={styles['note']}>
          Smart tucks the dock under maximized windows; hover the bottom edge to reveal.
        </p>
      </div>
      <Switch
        label="Hover magnification"
        description="Zooms tiles on hover. Off under reduced motion."
        checked={values.dockMagnification}
        onCheckedChange={(on) => void setDockMagnification(on)}
      />
      <Switch
        label="Show running apps"
        description="Show open unpinned apps after a divider."
        checked={values.dockShowRunning}
        onCheckedChange={(on) => void setDockShowRunning(on)}
      />
      <Switch
        label="Show battery status"
        description="Show charge on laptops; hidden on desktops."
        checked={values.dockShowBattery}
        onCheckedChange={(on) => void setDockShowBattery(on)}
      />
      <Select
        label="Quick-jump hotkeys (slots 1–9)"
        hint="1–9 open or focus an item; 0 moves the keyboard into the dock, then arrows, Enter and Esc work. Standard OS shortcuts only (no Win+digit or keyboard hooks)."
        options={HOTKEY_OPTIONS}
        value={values.dockHotkeys}
        onValueChange={(modifier) => void setDockHotkeys(modifier)}
      />
      {dockConflicts.length > 0 ? (
        <p className={styles['note']} role="alert">
          Already in use by another app: {dockConflicts.join(', ')}
        </p>
      ) : null}
      <div className={styles['field']}>
        <span className={styles['label']}>Pinned apps ({values.dockPins.length})</span>
        {values.dockPins.length === 0 ? (
          <p className={styles['note']}>No pinned apps yet. Right-click a running app in the dock to keep it.</p>
        ) : (
          <ul className={styles['list']} aria-label="Pinned dock apps">
            {values.dockPins.map((key, idx) => {
              const title = labelForPin(key);
              return (
                <li key={key} className={styles['row']}>
                  <span>{title}</span>
                  <div className={styles['rowActions']}>
                    <IconButton
                      icon={ArrowUp}
                      label={`Move ${title} up`}
                      disabled={idx === 0}
                      onClick={() => void setDockPins([...movePinByOffset(values.dockPins, key, -1)])}
                    />
                    <IconButton
                      icon={ArrowDown}
                      label={`Move ${title} down`}
                      disabled={idx === values.dockPins.length - 1}
                      onClick={() => void setDockPins([...movePinByOffset(values.dockPins, key, 1)])}
                    />
                    <IconButton
                      icon={Trash2}
                      label={`Remove ${title} from dock`}
                      onClick={() => void setDockPins(values.dockPins.filter((k) => k !== key))}
                    />
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </div>
  );
}
