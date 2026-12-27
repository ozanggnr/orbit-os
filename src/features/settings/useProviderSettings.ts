import { useCallback, useEffect, useState } from 'react';
import { ipc } from '../../ipc/client';
import type { IpcResult } from '../../ipc/client';
import type { PathKind, ProviderSettings } from '../../ipc/generated';

export interface ProviderSettingsState {
  /** Empty until the first answer. */
  readonly providers: readonly ProviderSettings[];
  readonly hasLoadFailed: boolean;
  /** The message of a refused change, by provider id. */
  readonly errors: Readonly<Record<string, string>>;
  readonly setEnabled: (id: string, enabled: boolean) => void;
  readonly pickPath: (id: string, kind: Exclude<PathKind, 'none'>) => void;
  readonly removePath: (id: string, index: number) => void;
}

/** Rust validates and stores every change and answers with the new list. */
export function useProviderSettings(): ProviderSettingsState {
  const [providers, setProviders] = useState<readonly ProviderSettings[]>([]);
  const [hasLoadFailed, setHasLoadFailed] = useState(false);
  const [errors, setErrors] = useState<Readonly<Record<string, string>>>({});

  useEffect(() => {
    let active = true;
    void ipc.providers.settings().then((result) => {
      if (!active) return;
      if (result.ok) setProviders(result.value);
      else setHasLoadFailed(true);
    });
    return () => {
      active = false;
    };
  }, []);

  const apply = useCallback(async (id: string, change: Promise<IpcResult<ProviderSettings[]>>): Promise<void> => {
    const result = await change;
    if (result.ok) setProviders(result.value);
    setErrors((current) => ({ ...current, [id]: result.ok ? '' : result.error.message }));
  }, []);

  return {
    providers,
    hasLoadFailed,
    errors,
    setEnabled: (id, enabled) => void apply(id, ipc.providers.setEnabled(id, enabled)),
    pickPath: (id, kind) =>
      void apply(id, kind === 'folders' ? ipc.providers.pickFolder(id) : ipc.providers.pickFile(id)),
    removePath: (id, index) => void apply(id, ipc.providers.removePath(id, index)),
  };
}
