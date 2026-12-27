// All user-facing text for updates (M11, ADR-0033). Nothing here shows a URL, a note or a raw error.
import type { UpdateStatus_Serialize as UpdateStatus } from '../../ipc/generated';

/** One line at first run. It states what is contacted and what is not sent. */
export const UPDATE_DISCLOSURE =
  'Orbit OS checks GitHub for updates about once a day. No personal data is sent. You can turn this off in Settings.';

export const UPDATE_SWITCH_LABEL = 'Check for updates automatically';
export const UPDATE_SWITCH_DESCRIPTION =
  'Contacts GitHub about once a day. No personal data is sent. Nothing installs without your click.';

/** The one-line status under the buttons. Empty when there is nothing to say. */
export function updateStatusLine(status: UpdateStatus): string {
  switch (status.kind) {
    case 'idle':
      return '';
    case 'checking':
      return 'Checking for updates...';
    case 'upToDate':
      return 'Orbit OS is up to date.';
    case 'downloading':
      return `Downloading version ${status.version}...`;
    case 'ready':
      return `Version ${status.version} is ready.`;
    case 'manualOnly':
      return `Version ${status.version} is available. This install updates from the release page: download the new .deb or AppImage.`;
    case 'offline':
      return 'Could not reach GitHub. Orbit OS will try again later.';
    case 'failed':
      return 'The update could not be checked or verified. Nothing was installed.';
    case 'blocked':
      return `Version ${status.version} did not start reliably and was stopped. Automatic updates to it are off.`;
  }
}
