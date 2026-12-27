import type { ReactElement } from 'react';
import type { ProviderSettings, ProviderStatus } from '../../ipc/generated';
import { Badge, Switch } from '../../ui/primitives';
import type { BadgeTone } from '../../ui/primitives';
import { ProviderPaths } from './ProviderPaths';
import { useProviderSettings } from './useProviderSettings';
import { useProviderStatuses } from './useProviderStatuses';
import styles from './Settings.module.css';

interface StatusView {
  readonly tone: BadgeTone;
  readonly text: string;
}

export function describeStatus(status: ProviderStatus): StatusView {
  switch (status.state) {
    case 'ready':
      return { tone: 'success', text: 'Ready' };
    case 'needsAuth':
      return { tone: 'warning', text: 'Needs sign-in' };
    case 'degraded':
      return { tone: 'warning', text: `Degraded: ${status.reason}` };
    case 'disabled':
      return { tone: 'neutral', text: 'Disabled' };
  }
}

export function ProvidersSection(): ReactElement {
  const state = useProviderStatuses();
  const settings = useProviderSettings();
  const entries = state.kind === 'ready' ? state.entries : [];
  const configurable = new Set(settings.providers.map((provider) => provider.id));
  const others = entries.filter((entry) => !configurable.has(entry.providerId));
  const isEmpty = state.kind === 'ready' && entries.length === 0 && settings.providers.length === 0;
  return (
    <div className={styles['section']}>
      <h2 id="settings-providers" className={styles['heading']}>
        Providers
      </h2>
      {state.kind === 'loading' ? <p className={styles['note']}>Loading providers.</p> : null}
      {state.kind === 'error' ? <p className={styles['note']}>Provider status is unavailable right now.</p> : null}
      {settings.hasLoadFailed ? (
        <p role="alert" className={styles['error']}>
          Provider settings are unavailable right now.
        </p>
      ) : null}
      {isEmpty ? <p className={styles['note']}>No providers yet.</p> : null}
      <ul className={styles['list']}>
        {settings.providers.map((provider) => (
          <ProviderRow
            key={provider.id}
            provider={provider}
            status={entries.find((entry) => entry.providerId === provider.id)?.status}
            error={settings.errors[provider.id]}
            onEnabled={(isOn) => settings.setEnabled(provider.id, isOn)}
            onPick={() => {
              if (provider.pathKind !== 'none') settings.pickPath(provider.id, provider.pathKind);
            }}
            onRemove={(index) => settings.removePath(provider.id, index)}
          />
        ))}
        {others.map((entry) => (
          <li key={entry.providerId} className={styles['row']}>
            <span>{entry.name}</span>
            <StatusBadge status={entry.status} />
          </li>
        ))}
      </ul>
    </div>
  );
}

interface ProviderRowProps {
  readonly provider: ProviderSettings;
  readonly status: ProviderStatus | undefined;
  /** Why Rust refused the last change. */
  readonly error: string | undefined;
  readonly onEnabled: (isOn: boolean) => void;
  readonly onPick: () => void;
  readonly onRemove: (index: number) => void;
}

function ProviderRow({ provider, status, error, onEnabled, onPick, onRemove }: ProviderRowProps): ReactElement {
  const hasPaths = provider.pathKind !== 'none';
  return (
    <li className={styles['section']}>
      <div className={styles['row']}>
        <Switch label={provider.name} checked={provider.enabled} onCheckedChange={onEnabled} />
        {status === undefined ? null : <StatusBadge status={status} />}
      </div>
      {provider.pathKind === 'none' ? null : (
        <ProviderPaths
          name={provider.name}
          kind={provider.pathKind}
          paths={provider.paths}
          error={error}
          onPick={onPick}
          onRemove={onRemove}
        />
      )}
      {!hasPaths && error ? (
        <p role="alert" className={styles['error']}>
          {error}
        </p>
      ) : null}
    </li>
  );
}

function StatusBadge({ status }: { readonly status: ProviderStatus }): ReactElement {
  const view = describeStatus(status);
  return <Badge tone={view.tone}>{view.text}</Badge>;
}
