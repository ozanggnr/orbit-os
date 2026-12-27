// Music tab (UI-3b, ADR-0035): the system's media sessions. It subscribes while it is mounted and lets go when it
// unmounts, so the island watches the player only while this tab is on screen (plus the existing 4 s grace after
// the island collapses). Track text and art stay in this component's state: nothing is logged, stored or sent.
import { useCallback, useEffect, useState } from 'react';
import type { ReactElement } from 'react';
import { ipc } from '../../../ipc/client';
import type { MediaCommand, MediaSession, MediaSnapshot_Serialize as MediaSnapshot } from '../../../ipc/generated';
import { Music, Pause, Play, RefreshCw, SkipBack, SkipForward } from '../../../ui/icons';
import LyricsPanel from './LyricsPanel';
import { clampOffset, nudgeOffset } from './lyricsModel';
import { useLyrics } from './useLyrics';
import { announcement, artistText, needsPicker, pickSession, playPauseLabel, titleText } from './musicModel';
import styles from './MusicTab.module.css';

type Phase = 'starting' | 'ready' | 'unavailable' | 'failed';

function useMediaSessions(): {
  readonly phase: Phase;
  readonly snapshot: MediaSnapshot | null;
  readonly retry: () => void;
} {
  const [phase, setPhase] = useState<Phase>('starting');
  const [snapshot, setSnapshot] = useState<MediaSnapshot | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    void ipc.events
      .onMediaChanged((res) => {
        if (active && res.ok) setSnapshot(res.value);
      })
      .then((fn) => {
        if (active) stop = fn;
        else fn();
      })
      .catch(() => undefined);
    void ipc.media.subscribe().then((res) => {
      if (!active) return;
      if (!res.ok) setPhase('failed');
      else setPhase(res.value.available ? 'ready' : 'unavailable');
    });
    return () => {
      active = false;
      stop?.();
      void ipc.media.unsubscribe();
      setSnapshot(null);
    };
  }, [attempt]);

  const retry = useCallback((): void => {
    setPhase('starting');
    setAttempt((n) => n + 1);
  }, []);
  return { phase, snapshot, retry };
}

/** The two lyrics settings. The island only reads them; Settings in the main window owns them. */
function useLyricsPrefs(): { readonly enabled: boolean; readonly offsetMs: number } {
  const [prefs, setPrefs] = useState({ enabled: false, offsetMs: 0 });
  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    const apply = (values: { lyricsEnabled: boolean; lyricsOffsetMs: number }): void => {
      if (active) setPrefs({ enabled: values.lyricsEnabled, offsetMs: values.lyricsOffsetMs });
    };
    void ipc.settings.get().then((res) => {
      if (res.ok) apply(res.value.values);
    });
    void ipc.events
      .onSettingsChanged((res) => {
        if (res.ok) apply(res.value.values);
      })
      .then((fn) => {
        if (active) stop = fn;
        else fn();
      })
      .catch(() => undefined);
    return () => {
      active = false;
      stop?.();
    };
  }, []);
  return prefs;
}

interface PlayerProps {
  readonly session: MediaSession;
  readonly onCommand: (command: MediaCommand) => void;
}

function Player({ session, onCommand }: PlayerProps): ReactElement {
  return (
    <div className={styles['player']} data-testid="music-player">
      <div className={styles['art']} aria-hidden="true">
        {session.thumbnail === null ? (
          <Music size={24} />
        ) : (
          <img className={styles['artImg']} src={session.thumbnail} alt="" width={48} height={48} />
        )}
      </div>
      <div className={styles['meta']}>
        <span className={styles['title']} title={titleText(session)}>
          {titleText(session)}
        </span>
        <span className={styles['artist']} title={artistText(session)}>
          {artistText(session)}
        </span>
      </div>
      <div className={styles['controls']} role="group" aria-label="Playback">
        <button
          type="button"
          className={styles['iconBtn']}
          aria-label="Previous"
          title="Previous"
          disabled={!session.canPrevious}
          onClick={() => onCommand('previous')}
        >
          <SkipBack size={16} aria-hidden="true" />
        </button>
        <button
          type="button"
          className={styles['iconBtn']}
          data-primary="true"
          aria-label={playPauseLabel(session.state)}
          title={playPauseLabel(session.state)}
          disabled={!session.canPlayPause}
          onClick={() => onCommand('playPause')}
        >
          {session.state === 'playing' ? <Pause size={16} aria-hidden="true" /> : <Play size={16} aria-hidden="true" />}
        </button>
        <button
          type="button"
          className={styles['iconBtn']}
          aria-label="Next"
          title="Next"
          disabled={!session.canNext}
          onClick={() => onCommand('next')}
        >
          <SkipForward size={16} aria-hidden="true" />
        </button>
      </div>
    </div>
  );
}

interface PickerProps {
  readonly sessions: readonly MediaSession[];
  readonly shownId: string;
  readonly onPick: (id: string) => void;
}

function Picker({ sessions, shownId, onPick }: PickerProps): ReactElement {
  return (
    <div className={styles['picker']} role="group" aria-label="Media session">
      {sessions.map((session) => (
        <button
          key={session.id}
          type="button"
          className={styles['pickBtn']}
          aria-pressed={session.id === shownId}
          title={session.source}
          onClick={() => onPick(session.id)}
        >
          {session.source}
        </button>
      ))}
    </div>
  );
}

export default function MusicTab(): ReactElement {
  const { phase, snapshot, retry } = useMediaSessions();
  const [pickedId, setPickedId] = useState<string | null>(null);
  const session = pickSession(snapshot, pickedId);
  const note = announcement(session);
  const prefs = useLyricsPrefs();
  const [hidden, setHidden] = useState(false);
  // A nudge from the keyboard lasts until the tab closes; the saved offset in Settings is the lasting one.
  const [nudgeMs, setNudgeMs] = useState(0);
  const offsetMs = clampOffset(prefs.offsetMs + nudgeMs);
  const lyrics = useLyrics({ session, enabled: prefs.enabled, hidden, offsetMs });
  const nudge = useCallback(
    (direction: 1 | -1): void => setNudgeMs(nudgeOffset(prefs.offsetMs + nudgeMs, direction) - prefs.offsetMs),
    [prefs.offsetMs, nudgeMs],
  );

  const send = useCallback(
    (command: MediaCommand): void => {
      if (session !== null) void ipc.media.command(session.id, command);
    },
    [session],
  );

  return (
    <div className={styles['panel']} data-testid="music-tab">
      {phase === 'starting' ? <p className={styles['hint']}>Looking for players…</p> : null}
      {phase === 'unavailable' ? <p className={styles['hint']}>Media controls are not available on this platform.</p> : null}
      {phase === 'failed' ? (
        <div className={styles['state']} role="alert">
          <p className={styles['hint']}>Media sessions could not be read.</p>
          <button type="button" className={styles['textBtn']} onClick={retry}>
            <RefreshCw size={16} aria-hidden="true" />
            <span>Try again</span>
          </button>
        </div>
      ) : null}
      {phase === 'ready' && snapshot !== null && session === null ? (
        <div className={styles['state']}>
          <Music size={24} aria-hidden="true" />
          <p className={styles['hint']}>Nothing is playing. Start music or a video and it shows up here.</p>
        </div>
      ) : null}
      {phase === 'ready' && session !== null ? (
        <>
          {needsPicker(snapshot) && snapshot !== null ? (
            <Picker sessions={snapshot.sessions} shownId={session.id} onPick={setPickedId} />
          ) : null}
          <Player session={session} onCommand={send} />
          <LyricsPanel
            enabled={prefs.enabled}
            hidden={hidden}
            view={lyrics.view}
            index={lyrics.index}
            offsetMs={offsetMs}
            onToggleHidden={() => setHidden((value) => !value)}
            onNudge={nudge}
            onOpenSettings={() => void ipc.lyrics.openSettings()}
            onOpenSource={() => void ipc.lyrics.openSource()}
          />
        </>
      ) : null}
      <p className={styles['live']} role="status" aria-live="polite" data-testid="music-live">
        {phase === 'ready' ? note : ''}
      </p>
    </div>
  );
}
