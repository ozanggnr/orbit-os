// Settings > Synced lyrics (UI-8c, ADR-0040). The switch is off until the user turns it on, and turning it on first
// shows exactly what is sent and to whom. The offset and the cache button live here; the island only reads them.
import { useState } from 'react';
import type { ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import { useSettingsStore } from '../../state/settings.store';
import { Minus, Plus } from '../../ui/icons';
import { Button, Dialog, IconButton, Switch } from '../../ui/primitives';
import { LYRICS_OFFSET_STEP_MS, nudgeOffset, offsetLabel } from '../island/tabs/lyricsModel';
import styles from './Settings.module.css';

export const LYRICS_COPY = {
  heading: 'Synced lyrics',
  switchLabel: 'Show synced lyrics on the Music tab',
  switchHint:
    'Finds the lyrics of the song that is playing and highlights each line in time. Off by default. Needs the internet.',
  dialogTitle: 'Turn on synced lyrics?',
  dialogBody:
    'To find the lyrics, Orbit sends the song title, artist, album and length to lrclib.net, a community lyrics service. ' +
    'lrclib.net can see your IP address. Orbit does not store lyrics on disk. You can turn this off at any time.',
  turnOn: 'Turn on',
  notNow: 'Not now',
  clear: 'Clear lyrics cache',
  cleared: 'Lyrics cache cleared.',
  clearFailed: 'The lyrics cache could not be cleared.',
  clearHint: 'Lyrics are kept in memory only, for the songs you played this session.',
  offsetHeading: 'Lyrics timing',
  offsetHint: 'Shift the lines if they feel early or late. Positive shows each line earlier.',
} as const;

export function LyricsSection(): ReactElement {
  const enabled = useSettingsStore((state) => state.values.lyricsEnabled);
  const offsetMs = useSettingsStore((state) => state.values.lyricsOffsetMs);
  const setEnabled = useSettingsStore((state) => state.setLyricsEnabled);
  const setOffset = useSettingsStore((state) => state.setLyricsOffsetMs);
  const [asking, setAsking] = useState(false);
  const [message, setMessage] = useState('');

  const onSwitch = (on: boolean): void => {
    if (on) setAsking(true);
    else void setEnabled(false);
  };
  const confirm = (): void => {
    setAsking(false);
    void setEnabled(true);
  };
  const clear = (): void => {
    void ipc.lyrics.clearCache().then((res) => setMessage(res.ok ? LYRICS_COPY.cleared : LYRICS_COPY.clearFailed));
  };

  return (
    <div className={styles['section']} data-testid="settings-lyrics-section">
      <h2 id="settings-lyrics" className={styles['heading']}>
        {LYRICS_COPY.heading}
      </h2>
      <Switch
        label={LYRICS_COPY.switchLabel}
        description={LYRICS_COPY.switchHint}
        checked={enabled}
        onCheckedChange={onSwitch}
      />
      <div className={styles['field']}>
        <span className={styles['label']}>{LYRICS_COPY.offsetHeading}</span>
        <p className={styles['note']}>{LYRICS_COPY.offsetHint}</p>
        <div className={styles['row']} role="group" aria-label={LYRICS_COPY.offsetHeading}>
          <IconButton
            icon={Minus}
            label={`Show lyrics later by ${LYRICS_OFFSET_STEP_MS} ms`}
            onClick={() => void setOffset(nudgeOffset(offsetMs, -1))}
          />
          <span role="status">{offsetLabel(offsetMs)}</span>
          <IconButton
            icon={Plus}
            label={`Show lyrics earlier by ${LYRICS_OFFSET_STEP_MS} ms`}
            onClick={() => void setOffset(nudgeOffset(offsetMs, 1))}
          />
        </div>
      </div>
      <div className={styles['field']}>
        <p className={styles['note']}>{LYRICS_COPY.clearHint}</p>
        <div className={styles['rowActions']}>
          <Button size="sm" variant="secondary" onClick={clear}>
            {LYRICS_COPY.clear}
          </Button>
        </div>
        <p role="status" className={styles['note']}>
          {message}
        </p>
      </div>
      <Dialog
        open={asking}
        onClose={() => setAsking(false)}
        title={LYRICS_COPY.dialogTitle}
        description={LYRICS_COPY.dialogBody}
        footer={
          <>
            <Button variant="ghost" onClick={() => setAsking(false)}>
              {LYRICS_COPY.notNow}
            </Button>
            <Button variant="primary" onClick={confirm}>
              {LYRICS_COPY.turnOn}
            </Button>
          </>
        }
      />
    </div>
  );
}
