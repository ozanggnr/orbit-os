// Left section navigation for the two-column Settings layout (UI-5 Direction A, >= 1104px).
import type { ReactElement } from 'react';
import styles from './Settings.module.css';

export interface SettingsNavItem {
  readonly id: string;
  readonly label: string;
}

export interface SettingsNavGroup {
  readonly heading: string;
  readonly items: readonly SettingsNavItem[];
}

export const SETTINGS_NAV_GROUPS: readonly SettingsNavGroup[] = [
  {
    heading: 'Look',
    items: [{ id: 'settings-appearance', label: 'Appearance' }],
  },
  {
    heading: 'Orbit',
    items: [
      { id: 'settings-orbit-apps', label: 'Orbit apps' },
      { id: 'settings-hidden', label: 'Hidden planets' },
    ],
  },
  {
    heading: 'Desktop surfaces',
    items: [
      { id: 'settings-island', label: 'Island' },
      { id: 'settings-dock', label: 'Dock' },
      { id: 'settings-behavior', label: 'Behavior' },
    ],
  },
  {
    heading: 'Providers',
    items: [
      { id: 'settings-accounts', label: 'Connections' },
      { id: 'settings-lyrics', label: 'Synced lyrics' },
      { id: 'settings-providers', label: 'Providers' },
      { id: 'settings-about', label: 'About' },
    ],
  },
];

export interface SettingsNavProps {
  readonly activeId: string;
  readonly onSelect: (id: string) => void;
}

export function SettingsNav({ activeId, onSelect }: SettingsNavProps): ReactElement {
  return (
    <nav className={styles['nav']} aria-label="Settings sections">
      {SETTINGS_NAV_GROUPS.map((group) => (
        <div key={group.heading} className={styles['navGroup']}>
          <span className={styles['navHeading']}>{group.heading}</span>
          <ul className={styles['navList']}>
            {group.items.map((item) => {
              const isCurrent = activeId === item.id;
              return (
                <li key={item.id}>
                  <button
                    type="button"
                    className={styles['navBtn']}
                    data-active={isCurrent}
                    aria-current={isCurrent ? 'location' : undefined}
                    onClick={() => onSelect(item.id)}
                  >
                    {item.label}
                  </button>
                </li>
              );
            })}
          </ul>
        </div>
      ))}
    </nav>
  );
}
