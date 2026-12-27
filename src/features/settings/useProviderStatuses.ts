import { useEffect, useState } from 'react';
import { ipc } from '../../ipc/client';
import type { IpcFailure } from '../../ipc/client';
import type { ProviderStatusEntry } from '../../ipc/generated';

export type ProviderListState =
  | { readonly kind: 'loading' }
  | { readonly kind: 'error'; readonly error: IpcFailure }
  | { readonly kind: 'ready'; readonly entries: readonly ProviderStatusEntry[] };

function upsert(entries: readonly ProviderStatusEntry[], next: ProviderStatusEntry): ProviderStatusEntry[] {
  const exists = entries.some((entry) => entry.providerId === next.providerId);
  return exists ? entries.map((entry) => (entry.providerId === next.providerId ? next : entry)) : [...entries, next];
}

/** Startup order from the ipc contract: subscribe first, then read, so no change in between is lost. */
export function useProviderStatuses(): ProviderListState {
  const [state, setState] = useState<ProviderListState>({ kind: 'loading' });

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    let latestRead = 0;
    /** Events that arrive before the first read finishes are replayed over its result. */
    let buffered: ProviderStatusEntry[] = [];

    const refresh = async (): Promise<void> => {
      latestRead += 1;
      const mine = latestRead;
      const result = await ipc.providers.status();
      if (!active || mine !== latestRead) return; // a newer read superseded this one
      if (!result.ok) {
        setState({ kind: 'error', error: result.error });
        return;
      }
      const entries = buffered.reduce<readonly ProviderStatusEntry[]>(upsert, result.value);
      buffered = [];
      setState({ kind: 'ready', entries });
    };

    ipc.events
      .onProviderStatus((change) => {
        if (!active) return;
        if (!change.ok) {
          void refresh();
          return;
        }
        const entry = change.value;
        setState((current) => {
          if (current.kind === 'ready') return { kind: 'ready', entries: upsert(current.entries, entry) };
          buffered = [...buffered, entry];
          return current;
        });
      })
      .then((stop) => {
        if (active) unlisten = stop;
        else stop();
        return refresh();
      })
      .catch(() => {
        // Outside Tauri the event bridge is missing: still show the (failed) read.
        void refresh();
      });

    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  return state;
}
