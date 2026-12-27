// The lyrics area of the Music tab (UI-8c, ADR-0040). Three lines for synced lyrics (previous and next dimmed, the
// current one emphasised), calm messages for every other state, a small scrollable list for lyrics without
// timing, and the attribution link. The lines are not a live region: they change with the song, and a screen
// reader reads them when the user goes there. Nothing here copies, saves or exports lyric text.
import type { KeyboardEvent, ReactElement } from 'react';
import { ChevronDown, ChevronUp, Minus, Plus } from '../../../ui/icons';
import {
  LYRICS_ATTRIBUTION,
  PLAIN_NOTE,
  offsetLabel,
  regionLabel,
  stateMessage,
  windowAround,
} from './lyricsModel';
import type { LyricsView } from './lyricsModel';
import styles from './LyricsPanel.module.css';

interface LyricsPanelProps {
  readonly enabled: boolean;
  readonly hidden: boolean;
  readonly view: LyricsView;
  readonly index: number;
  /** Saved offset plus the keyboard nudge. */
  readonly offsetMs: number;
  readonly onToggleHidden: () => void;
  readonly onNudge: (direction: 1 | -1) => void;
  readonly onOpenSettings: () => void;
  readonly onOpenSource: () => void;
}

function SyncedLines({ view, index }: { readonly view: Extract<LyricsView, { kind: 'synced' }>; readonly index: number }): ReactElement {
  const { previous, current, next } = windowAround(view.lines, index);
  return (
    <div className={styles['lines']}>
      <p className={styles['dim']}>{previous ?? '\u00a0'}</p>
      <p className={styles['current']} key={index} data-testid="lyrics-current">
        {current ?? '\u00a0'}
      </p>
      <p className={styles['dim']}>{next ?? '\u00a0'}</p>
    </div>
  );
}

function Body({ view, index }: { readonly view: LyricsView; readonly index: number }): ReactElement | null {
  if (view.kind === 'synced') return <SyncedLines view={view} index={index} />;
  if (view.kind === 'plain') {
    return (
      <div className={styles['plain']}>
        <p className={styles['note']}>{PLAIN_NOTE}</p>
        <div className={styles['plainList']} tabIndex={0} role="group" aria-label="Lyrics text">
          {view.text}
        </div>
      </div>
    );
  }
  const message = stateMessage(view);
  return (
    <div className={styles['lines']} data-state={view.kind}>
      <p className={styles['message']}>{message}</p>
    </div>
  );
}

function Toolbar({ hidden, offsetMs, synced, onToggleHidden, onNudge, onOpenSource }: {
  readonly hidden: boolean;
  readonly offsetMs: number;
  readonly synced: boolean;
  readonly onToggleHidden: () => void;
  readonly onNudge: (direction: 1 | -1) => void;
  readonly onOpenSource: () => void;
}): ReactElement {
  return (
    <div className={styles['toolbar']}>
      <button type="button" className={styles['textBtn']} onClick={onToggleHidden}>
        {hidden ? <ChevronDown size={16} aria-hidden="true" /> : <ChevronUp size={16} aria-hidden="true" />}
        <span>{hidden ? 'Show lyrics' : 'Hide lyrics'}</span>
      </button>
      {hidden ? null : (
        <div className={styles['offset']} role="group" aria-label="Lyrics timing">
          <button type="button" className={styles['iconBtn']} aria-label="Show lyrics later" title="Show lyrics later" disabled={!synced} onClick={() => onNudge(-1)}>
            <Minus size={16} aria-hidden="true" />
          </button>
          <span className={styles['offsetText']}>{offsetLabel(offsetMs)}</span>
          <button type="button" className={styles['iconBtn']} aria-label="Show lyrics earlier" title="Show lyrics earlier" disabled={!synced} onClick={() => onNudge(1)}>
            <Plus size={16} aria-hidden="true" />
          </button>
        </div>
      )}
      {hidden ? null : (
        <button type="button" className={styles['link']} onClick={onOpenSource}>
          {LYRICS_ATTRIBUTION}
        </button>
      )}
    </div>
  );
}

export default function LyricsPanel(props: LyricsPanelProps): ReactElement {
  const { enabled, hidden, view, index, offsetMs, onToggleHidden, onNudge, onOpenSettings, onOpenSource } = props;

  if (!enabled) {
    return (
      <div className={styles['root']} data-testid="lyrics-off">
        <button type="button" className={styles['textBtn']} onClick={onOpenSettings}>
          Show lyrics
        </button>
      </div>
    );
  }

  const onKeyDown = (event: KeyboardEvent<HTMLElement>): void => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.key === '+' || event.key === '=') onNudge(1);
    else if (event.key === '-' || event.key === '_') onNudge(-1);
  };

  return (
    <div className={styles['root']} data-testid="lyrics">
      {hidden ? null : (
        <section
          className={styles['region']}
          aria-label={regionLabel(view, index >= 0)}
          tabIndex={view.kind === 'synced' ? 0 : undefined}
          aria-keyshortcuts={view.kind === 'synced' ? '+ -' : undefined}
          onKeyDown={view.kind === 'synced' ? onKeyDown : undefined}
        >
          <Body view={view} index={index} />
        </section>
      )}
      <Toolbar
        hidden={hidden}
        offsetMs={offsetMs}
        synced={view.kind === 'synced'}
        onToggleHidden={onToggleHidden}
        onNudge={onNudge}
        onOpenSource={onOpenSource}
      />
    </div>
  );
}
