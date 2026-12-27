// Workbench tab: Git repos, metadata-only Claude sessions, folders, and skills.
import type { ReactElement } from 'react';
import { Folder, GitBranch, Sparkles, Terminal } from '../../../ui/icons';
import { IslandErrorState, IslandSkeleton } from './IslandStates';
import { groupWorkbenchPlanets } from '../islandMachine';
import type { IslandPlanetItem } from '../islandMachine';
import styles from './IslandTabs.module.css';

export interface WorkbenchTabProps {
  readonly planets: readonly IslandPlanetItem[];
  readonly loading: boolean;
  readonly error: string | null;
  readonly onRetry: () => void;
  readonly onActivate: (planetId: string) => void;
}

const MAX_SKILLS_PREVIEW = 12;

interface GroupProps {
  readonly title: string;
  readonly items: readonly IslandPlanetItem[];
  readonly icon: ReactElement;
  readonly onActivate: (planetId: string) => void;
  readonly totalCount?: number;
}

function PlanetGroup({ title, items, icon, onActivate, totalCount }: GroupProps): ReactElement | null {
  if (items.length === 0) return null;
  const countLabel =
    totalCount !== undefined && totalCount > items.length ? `${items.length}/${totalCount}` : String(items.length);
  return (
    <section className={styles['section']} aria-label={title}>
      <div className={styles['sectionHeader']}>
        <span>{title}</span>
        <span>{countLabel}</span>
      </div>
      <ul className={styles['list']}>
        {items.map((item) => (
          <li key={item.id}>
            <button type="button" className={styles['rowBtn']} onClick={() => onActivate(item.id)}>
              <span className={styles['rowIcon']} aria-hidden="true">
                {icon}
              </span>
              <span className={styles['rowText']}>
                <span className={styles['rowTitle']} title={item.title}>{item.title}</span>
                {item.subtitle ? <span className={styles['rowSub']} title={item.subtitle}>{item.subtitle}</span> : null}
              </span>
              {item.badge !== null ? <span className={styles['badge']}>{String(item.badge)}</span> : null}
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function WorkbenchTab({ planets, loading, error, onRetry, onActivate }: WorkbenchTabProps): ReactElement {
  const groups = groupWorkbenchPlanets(planets);
  const total = groups.repos.length + groups.sessions.length + groups.folders.length + groups.skills.length;

  return (
    <div className={styles['panelBody']} data-testid="island-tab-workbench">
      {error && total > 0 ? (
        <p role="alert" className={styles['errorBanner']}>
          {error}
        </p>
      ) : null}
      {error && total === 0 ? (
        <IslandErrorState
          title="Could not load your workbench"
          hint="Try loading your projects and sessions again."
          onRetry={onRetry}
        />
      ) : loading && total === 0 ? (
        <IslandSkeleton label="Loading workbench" />
      ) : total === 0 ? (
        <div className={styles['stateBox']}>
          <GitBranch size={20} aria-hidden="true" />
          <p className={styles['stateTitle']}>No projects or sessions yet</p>
          <p className={styles['stateHint']}>Add a project folder in Settings and it shows up here.</p>
        </div>
      ) : (
        <>
          <PlanetGroup
            title="Repositories"
            items={groups.repos}
            icon={<GitBranch size={16} />}
            onActivate={onActivate}
          />
          <PlanetGroup
            title="Sessions"
            items={groups.sessions}
            icon={<Terminal size={16} />}
            onActivate={onActivate}
          />
          <PlanetGroup
            title="Folders"
            items={groups.folders}
            icon={<Folder size={16} />}
            onActivate={onActivate}
          />
          <PlanetGroup
            title="Skills"
            items={groups.skills.slice(0, MAX_SKILLS_PREVIEW)}
            totalCount={groups.skills.length}
            icon={<Sparkles size={16} />}
            onActivate={onActivate}
          />
        </>
      )}
    </div>
  );
}

export default WorkbenchTab;
