// What the Calendar tab says when nothing at all is scheduled: the right next step for the state of the account
// connection. The month grid itself is always shown, because it works with no calendar and no Google.
import type { ReactElement } from 'react';
import type { GoogleStatusSnapshot } from '../../ipc/generated';
import { Calendar, RefreshCw } from '../../ui/icons';
import { AGENDA_COPY } from '../google/copy';
import tabStyles from '../island/tabs/IslandTabs.module.css';

export interface CalendarEmptyProps {
  readonly status: GoogleStatusSnapshot | null;
  readonly onOpenAccounts: () => void;
  readonly onRefreshGoogle: () => void;
}

export function CalendarEmpty({ status, onOpenAccounts, onRefreshGoogle }: CalendarEmptyProps): ReactElement {
  const state = status?.state ?? 'disconnected';
  if (state === 'connected') {
    return (
      <div className={tabStyles['stateBox']} data-testid="agenda-empty-connected">
        <Calendar size={20} aria-hidden="true" />
        <p className={tabStyles['stateTitle']}>{AGENDA_COPY.emptyConnectedTitle}</p>
        <p className={tabStyles['stateHint']}>{AGENDA_COPY.emptyConnectedHint}</p>
        <button type="button" className={tabStyles['actionBtn']} onClick={onRefreshGoogle}>
          <RefreshCw size={14} aria-hidden="true" />
          <span>{AGENDA_COPY.refreshButton}</span>
        </button>
      </div>
    );
  }
  const copy =
    state === 'notConfigured'
      ? { title: AGENDA_COPY.noSourceTitle, hint: AGENDA_COPY.noSourceHint }
      : state === 'connecting'
        ? { title: AGENDA_COPY.connectingTitle, hint: AGENDA_COPY.connectingHint }
        : state === 'reauthNeeded'
          ? { title: AGENDA_COPY.reauthTitle, hint: AGENDA_COPY.reauthHint }
          : { title: AGENDA_COPY.disconnectedTitle, hint: AGENDA_COPY.disconnectedHint };
  return (
    <div className={tabStyles['stateBox']} data-testid={`agenda-empty-${state}`}>
      <Calendar size={20} aria-hidden="true" />
      <p className={tabStyles['stateTitle']}>{copy.title}</p>
      <p className={tabStyles['stateHint']}>{copy.hint}</p>
      <button
        type="button"
        className={tabStyles['actionBtn']}
        data-tone={state === 'notConfigured' ? undefined : 'primary'}
        onClick={onOpenAccounts}
      >
        <span>{AGENDA_COPY.openSettingsButton}</span>
      </button>
    </div>
  );
}
