// Bottom command bar: refined pill-shaped palette entry with hotkey hint, plus Settings trigger
// when TopStatusStrip is hidden (island active).
import type { ReactElement } from 'react';
import { Search, Settings } from '../../ui/icons';
import { IconButton, Kbd } from '../../ui/primitives';
import styles from './ShellLayout.module.css';

export interface CommandBarProps {
  readonly hotkey: string;
  readonly onOpenPalette: () => void;
  readonly onOpenSettings?: () => void;
}

export function CommandBar({ hotkey, onOpenPalette, onOpenSettings }: CommandBarProps): ReactElement {
  return (
    <footer className={styles['commandBar']} aria-label="Command bar">
      <button
        type="button"
        className={styles['paletteTrigger']}
        onClick={onOpenPalette}
        aria-label="Search apps, projects, events… — Open command palette"
        title={`Search with / or summon with ${hotkey}`}
      >
        <span className={styles['palettePrompt']}>
          <Search size={16} aria-hidden="true" />
          <span>Search apps, projects, events…</span>
        </span>
        <span aria-hidden="true">
          <Kbd keys="/" />
        </span>
      </button>
      {onOpenSettings ? <IconButton icon={Settings} label="Settings" onClick={onOpenSettings} /> : null}
    </footer>
  );
}
