// First-run question (UI-8b, ADR-0039): "Use Orbit as your desktop?" Nothing changes until one of the two buttons
// is pressed, and the answer is stored with the rest of the first-run answers.
import type { ReactElement } from 'react';
import { Orbit } from '../../ui/icons';
import { Button, Panel, Switch } from '../../ui/primitives';
import { UPDATE_DISCLOSURE } from '../settings/updateCopy';
import styles from './Onboarding.module.css';

/** What the first-run screen decided about the desktop. */
export interface DesktopAnswer {
  readonly desktopMode: 'desktop' | 'window';
  readonly hideTaskbar: boolean;
  readonly wantsAutostart: boolean;
}

/** The answer of "Keep Windows as it is": a normal window, no autostart, the taskbar untouched. */
export const KEEP_WINDOWS: DesktopAnswer = { desktopMode: 'window', hideTaskbar: false, wantsAutostart: false };

export const CONSENT_COPY = {
  title: 'Use Orbit as your desktop?',
  summary: [
    'Orbit covers your main screen. Your other windows open on top of it.',
    'The Windows taskbar hides until you point at the edge of the screen.',
    'Orbit starts when you sign in.',
  ],
  undo: 'You can undo this at any time: use Exit Orbit OS, change it in Settings, press Ctrl+Alt+Shift+Esc for safe mode, or uninstall Orbit.',
  autostart: 'Start Orbit OS when I sign in',
  taskbar: 'Hide the Windows taskbar',
  yes: 'Use Orbit as my desktop',
  no: 'Keep Windows as it is',
} as const;

export interface ConsentStepProps {
  readonly titleId: string;
  readonly canAutostart: boolean;
  readonly wantsAutostart: boolean;
  readonly hidesTaskbar: boolean;
  readonly onToggleAutostart: (next: boolean) => void;
  readonly onToggleTaskbar: (next: boolean) => void;
  readonly onAnswer: (answer: DesktopAnswer) => void;
}

export function ConsentStep({
  titleId,
  canAutostart,
  wantsAutostart,
  hidesTaskbar,
  onToggleAutostart,
  onToggleTaskbar,
  onAnswer,
}: ConsentStepProps): ReactElement {
  return (
    <main className={styles['page']} aria-labelledby={titleId}>
      <Panel
        as="section"
        material="glass"
        elevation={2}
        padded={false}
        className={`${styles['card']} ${styles['cardHero']}`}
      >
        <div className={styles['cardBody']}>
          <div className={styles['lens']} aria-hidden="true" data-testid="onboarding-lens">
            <span className={styles['lensTicks']} />
            <Orbit size={20} className={styles['lensMark']} />
          </div>
          <span className={styles['stepMeta']}>Step 1 of 3</span>
          <h1 id={titleId} className={styles['title']}>
            {CONSENT_COPY.title}
          </h1>
          <ul className={styles['summary']}>
            {CONSENT_COPY.summary.map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
          <p className={styles['body']}>{CONSENT_COPY.undo}</p>
          <div className={styles['toggles']}>
            <Switch
              label={CONSENT_COPY.autostart}
              description={canAutostart ? 'Change any time in Settings.' : 'Not available in this build.'}
              checked={canAutostart && wantsAutostart}
              disabled={!canAutostart}
              onCheckedChange={onToggleAutostart}
            />
            <Switch
              label={CONSENT_COPY.taskbar}
              description="It comes back when you exit Orbit or switch to a normal window."
              checked={hidesTaskbar}
              onCheckedChange={onToggleTaskbar}
            />
          </div>
          <p className={styles['disclosure']}>{UPDATE_DISCLOSURE}</p>
        </div>
        <div className={styles['cardFooter']} data-testid="consent-actions">
          <Button
            variant="primary"
            onClick={() =>
              onAnswer({ desktopMode: 'desktop', hideTaskbar: hidesTaskbar, wantsAutostart: canAutostart && wantsAutostart })
            }
          >
            {CONSENT_COPY.yes}
          </Button>
          <Button variant="secondary" onClick={() => onAnswer(KEEP_WINDOWS)}>
            {CONSENT_COPY.no}
          </Button>
        </div>
      </Panel>
    </main>
  );
}
