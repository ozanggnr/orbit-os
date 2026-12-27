import type { ReactElement } from 'react';
import { useSettingsStore } from '../../state/settings.store';
import { useShellStore } from '../../state/shell.store';
import { useToastStore } from '../../state/toast.store';
import { useUpdateStore } from '../../state/update.store';
import { SafeModeBanner, UpdateBlockedNotice } from './SafeModeBanner';

async function run(action: () => Promise<boolean>, done: string): Promise<void> {
  const isDone = await action();
  useToastStore.getState().push(isDone ? { tone: 'success', title: done } : { tone: 'danger', title: 'That did not work' });
}

/** The banner, shown while Rust reports safe mode, and the notice of a stopped update. */
export function SafeMode(): ReactElement | null {
  const reason = useShellStore((state) => state.status?.safeMode ?? null);
  const status = useUpdateStore((state) => state.snapshot?.status ?? null);
  const { disableAutostart, resetLayout } = useSettingsStore.getState();
  const { openPreviousRelease } = useUpdateStore.getState();
  if (reason === null) return null;
  return (
    <>
      <SafeModeBanner
        reason={reason}
        onDisableAutostart={() => void run(disableAutostart, 'Autostart is off')}
        onResetLayout={() => void run(resetLayout, 'The layout was reset')}
      />
      {status?.kind === 'blocked' ? (
        <UpdateBlockedNotice version={status.version} onOpenPreviousRelease={() => void openPreviousRelease()} />
      ) : null}
    </>
  );
}
