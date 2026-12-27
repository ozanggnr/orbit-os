import { useMinuteNow } from '../../shared/useMinuteNow';
import type { ReactElement } from 'react';
import type { EnginePlanet } from '../../engine';
import type { PlanetDisplay } from '../../ipc/mapping';
import { collapsedSetupHints } from '../../layout';
import { Calendar, GitBranch } from '../../ui/icons';
import styles from './OrbitView.module.css';
import { middleEllipsis } from './truncate';

export interface HubOverlayProps {
  readonly planets: readonly EnginePlanet[];
  readonly display: ReadonlyMap<string, PlanetDisplay>;
  readonly onOpenSettings: () => void;
}

export function formatCountdown(targetMs: number, nowMs: number): string {
  const diffMin = Math.round((targetMs - nowMs) / 60_000);
  if (diffMin <= 0) return 'Now';
  if (diffMin < 60) return `in ${diffMin}m`;
  const hours = Math.floor(diffMin / 60);
  const mins = diffMin % 60;
  return mins === 0 ? `in ${hours}h` : `in ${hours}h ${mins}m`;
}

function nextMeeting(
  planets: readonly EnginePlanet[],
  display: ReadonlyMap<string, PlanetDisplay>,
  nowMs: number,
): { readonly title: string; readonly countdown: string } | null {
  let soonest: EnginePlanet | null = null;
  for (const planet of planets) {
    if (planet.hidden || planet.orbitId !== 'day') continue;
    const startsAt = planet.startsAt;
    if (typeof startsAt !== 'number' || !Number.isFinite(startsAt)) continue;
    const endsAt = planet.endsAt;
    const stillRelevant = typeof endsAt === 'number' ? endsAt > nowMs : startsAt >= nowMs - 5 * 60_000;
    if (!stillRelevant) continue;
    if (soonest === null || startsAt < (soonest.startsAt ?? Infinity)) soonest = planet;
  }
  if (soonest === null || typeof soonest.startsAt !== 'number') return null;
  const entry = display.get(soonest.id);
  if (entry === undefined) return null;
  return { title: entry.title, countdown: formatCountdown(soonest.startsAt, nowMs) };
}

function parseProjectState(subtitle: string | null): { readonly branch: string; readonly dirty: boolean } {
  if (!subtitle) return { branch: 'project', dirty: false };
  const parts = subtitle.split('·').map((s) => s.trim());
  const branch = parts[0] || 'project';
  const lower = subtitle.toLowerCase();
  const dirty = lower.includes('dirty') || lower.includes('modified');
  return { branch, dirty };
}

function activeProject(
  planets: readonly EnginePlanet[],
  display: ReadonlyMap<string, PlanetDisplay>,
): { readonly title: string; readonly branch: string; readonly dirty: boolean } | null {
  let best: EnginePlanet | null = null;
  for (const planet of planets) {
    if (planet.hidden || planet.orbitId !== 'projects') continue;
    if (best === null || planet.weight > best.weight) best = planet;
  }
  if (best === null) return null;
  const entry = display.get(best.id);
  if (entry === undefined) return null;
  const parsed = parseProjectState(entry.subtitle);
  return { title: entry.title, branch: parsed.branch, dirty: parsed.dirty || (typeof entry.badge === 'number' && entry.badge > 0) };
}

type Meeting = { readonly title: string; readonly countdown: string };
type Project = { readonly title: string; readonly branch: string; readonly dirty: boolean };

interface ReadoutProps {
  readonly meeting: Meeting | null;
  readonly project: Project | null;
}

/** Longest branch name shown whole; longer ones lose their middle so both the prefix and the tail stay readable. */
const BRANCH_MAX_CHARS = 13;

/**
 * Branch chip: one line, middle-ellipsis, with the full name in the tooltip and as the accessible name
 * (the shortened text is aria-hidden; a visually hidden copy carries the whole name).
 */
function BranchChip({ project }: { readonly project: Project }): ReactElement {
  return (
    <span className={styles['hubChip']} title={project.branch}>
      {project.dirty ? <span className={styles['dirtyDot']} aria-hidden="true" /> : null}
      <span className={styles['hubChipText']} aria-hidden="true">{middleEllipsis(project.branch, BRANCH_MAX_CHARS)}</span>
      <span className={styles['visuallyHidden']}>{project.branch}</span>
    </span>
  );
}

/** One primary line (the countdown), then single-line rows led by an icon; every row truncates with its full text in a tooltip. */
function HubReadout({ meeting, project }: ReadoutProps): ReactElement {
  return (
    <>
      <div className={styles['hubBlock']}>
        {meeting ? (
          <>
            <span className={styles['hubNumeral']} title={meeting.countdown}>{meeting.countdown}</span>
            <span className={styles['hubRow']} title={meeting.title}>
              <Calendar size={12} aria-hidden="true" className={styles['hubRowIconTime']} />
              <span className={styles['hubRowText']}>{meeting.title}</span>
            </span>
          </>
        ) : (
          <span className={styles['hubMuted']}>No meetings</span>
        )}
      </div>
      <span className={styles['hubDivider']} aria-hidden="true" />
      <div className={styles['hubBlock']}>
        {project ? (
          <>
            <span className={styles['hubRow']} title={project.title}>
              <GitBranch size={12} aria-hidden="true" className={styles['hubRowIconEng']} />
              <span className={styles['hubRowTextStrong']}>{project.title}</span>
            </span>
            <BranchChip project={project} />
          </>
        ) : (
          <span className={styles['hubMuted']}>No active project</span>
        )}
      </div>
    </>
  );
}

/** Central glass-lens hub readout: Next meeting (amber) + Active project with mono branch chip (cyan). */
export function HubOverlay({ planets, display, onOpenSettings }: HubOverlayProps): ReactElement {
  const nowMs = useMinuteNow();
  const meeting = nextMeeting(planets, display, nowMs);
  const project = activeProject(planets, display);
  const hints = collapsedSetupHints(planets);
  const quiet = meeting === null && project === null;

  return (
    <>
      <div className={styles['hub']} aria-live="off" data-testid="hub-overlay">
        {quiet ? <span className={styles['hubQuiet']}>Clear for now</span> : <HubReadout meeting={meeting} project={project} />}
      </div>
      {hints.length > 0 && planets.length > 0 ? (
        <div className={styles['orbitHints']}>
          {hints.map((hint) => (
            <button key={hint.orbitId} type="button" className={styles['orbitHint']} onClick={onOpenSettings}>
              {hint.label}: {hint.text}
            </button>
          ))}
        </div>
      ) : null}
    </>
  );
}
