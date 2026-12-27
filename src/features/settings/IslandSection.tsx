import { useId, useState } from 'react';
import type { FormEvent, ReactElement } from 'react';
import type { IslandTabId } from '../../ipc/generated';
import { DEFAULT_ISLAND_TABS, useSettingsStore } from '../../state/settings.store';
import { useShellStore } from '../../state/shell.store';
import { ArrowDown, ArrowUp } from '../../ui/icons';
import { Button, IconButton, Input, Switch } from '../../ui/primitives';
import { X } from '../../ui/icons';
import {
  MAX_WORLD_CLOCKS,
  isValidZone,
  knownZones,
  withZone,
  withoutZone,
  zoneCity,
} from '../island/tabs/widgetsModel';
import { HotkeyField } from './HotkeyField';
import styles from './Settings.module.css';

const TAB_LABELS: Record<IslandTabId, string> = {
  workbench: 'Workbench',
  agenda: 'Calendar',
  search: 'Search',
  notes: 'Notes',
  todo: 'Tasks',
  controls: 'Controls',
  music: 'Music',
  widgets: 'Widgets',
};

const NO_CONFLICTS: readonly string[] = [];

interface WorldClocksFieldProps {
  readonly zones: readonly string[];
  readonly onChange: (zones: string[]) => void;
}

/** Up to four IANA zone names for the Widgets tab. Typing offers the zones the platform knows. */
function WorldClocksField({ zones, onChange }: WorldClocksFieldProps): ReactElement {
  const listId = useId();
  const [draft, setDraft] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const full = zones.length >= MAX_WORLD_CLOCKS;

  const add = (event: FormEvent): void => {
    event.preventDefault();
    const zone = draft.trim();
    if (zone === '') return;
    if (!isValidZone(zone)) return setProblem('That is not a time zone name. Try a name like Europe/Istanbul.');
    if (zones.includes(zone)) return setProblem('That clock is already in the list.');
    setProblem(null);
    setDraft('');
    onChange([...withZone(zones, zone)]);
  };

  return (
    <div className={styles['field']}>
      <span className={styles['label']}>World clocks</span>
      <p className={styles['note']}>Up to four, shown on the Widgets tab. Daylight saving follows each zone.</p>
      <ul className={styles['list']} aria-label="World clocks">
        {zones.map((zone) => (
          <li key={zone} className={styles['row']}>
            <span>{zoneCity(zone)}</span>
            <IconButton icon={X} label={`Remove ${zoneCity(zone)}`} onClick={() => onChange([...withoutZone(zones, zone)])} />
          </li>
        ))}
      </ul>
      <form className={styles['row']} onSubmit={add}>
        <Input
          label="Add a world clock"
          list={listId}
          value={draft}
          disabled={full}
          hint={full ? 'Remove a clock to add another.' : 'For example Europe/Istanbul or America/New_York.'}
          {...(problem === null ? {} : { error: problem })}
          onChange={(event) => setDraft(event.target.value)}
        />
        <datalist id={listId}>
          {knownZones().map((zone) => (
            <option key={zone} value={zone} />
          ))}
        </datalist>
        <Button type="submit" size="sm" disabled={full || draft.trim() === ''}>
          Add
        </Button>
      </form>
    </div>
  );
}

/** Settings for the Option A topmost island: enable toggle, hotkey, visible tabs & order. */
export function IslandSection(): ReactElement {
  const values = useSettingsStore((state) => state.values);
  const { setIslandEnabled, setIslandHotkey, setIslandTabs, setIslandWorldClocks, setIslandActiveApp, setIslandWeekNumbers } =
    useSettingsStore.getState();
  const conflicts = useShellStore((state) => state.status?.hotkeyConflicts ?? NO_CONFLICTS);
  const visible = values.islandTabs;
  const hidden = DEFAULT_ISLAND_TABS.filter((id) => !visible.includes(id));

  const toggleTab = (id: IslandTabId, on: boolean): void => {
    if (on) {
      if (!visible.includes(id)) void setIslandTabs([...visible, id]);
    } else if (visible.length > 1) {
      void setIslandTabs(visible.filter((tab) => tab !== id));
    }
  };

  const moveTab = (index: number, delta: -1 | 1): void => {
    const target = index + delta;
    if (target < 0 || target >= visible.length) return;
    const next = [...visible];
    const current = next[index];
    const swap = next[target];
    if (!current || !swap) return;
    next[index] = swap;
    next[target] = current;
    void setIslandTabs(next);
  };

  return (
    <div className={styles['section']}>
      <h2 id="settings-island" className={styles['heading']}>
        Island
      </h2>
      <Switch
        label="Show top island"
        description="Top pill with Workbench, Calendar, Search, Notes, Tasks, Controls, Music, and Widgets. Off in safe mode."
        checked={values.islandEnabled}
        onCheckedChange={(on) => void setIslandEnabled(on)}
      />
      <Switch
        label="Show the active app in the island pill"
        description="The pill shows the icon and name of the app you are using, never its window title. Off by default."
        checked={values.islandActiveApp}
        onCheckedChange={(on) => void setIslandActiveApp(on)}
      />
      <Switch
        label="Show week numbers in the Calendar tab"
        description="Adds the ISO week number beside each row of the month. Off by default."
        checked={values.islandWeekNumbers}
        onCheckedChange={(on) => void setIslandWeekNumbers(on)}
      />
      <HotkeyField
        label="Island hotkey"
        value={values.islandHotkey}
        conflicts={conflicts.filter((c) => c === values.islandHotkey)}
        onChange={(hotkey) => void setIslandHotkey(hotkey)}
      />
      <div className={styles['field']}>
        <span className={styles['label']}>Visible tabs and order</span>
        <p className={styles['note']}>Keep at least one tab on.</p>
        <ul className={styles['list']} aria-label="Island tabs">
          {visible.map((id, idx) => (
            <li key={id} className={styles['row']}>
              <Switch
                label={TAB_LABELS[id]}
                checked
                disabled={visible.length <= 1}
                onCheckedChange={(on) => toggleTab(id, on)}
              />
              <div className={styles['rowActions']}>
                <IconButton
                  icon={ArrowUp}
                  label={`Move ${TAB_LABELS[id]} up`}
                  disabled={idx === 0}
                  onClick={() => moveTab(idx, -1)}
                />
                <IconButton
                  icon={ArrowDown}
                  label={`Move ${TAB_LABELS[id]} down`}
                  disabled={idx === visible.length - 1}
                  onClick={() => moveTab(idx, 1)}
                />
              </div>
            </li>
          ))}
          {hidden.map((id) => (
            <li key={id} className={styles['row']}>
              <Switch
                label={TAB_LABELS[id]}
                checked={false}
                onCheckedChange={(on) => toggleTab(id, on)}
              />
            </li>
          ))}
        </ul>
      </div>
      <WorldClocksField zones={values.islandWorldClocks} onChange={(zones) => void setIslandWorldClocks(zones)} />
    </div>
  );
}
