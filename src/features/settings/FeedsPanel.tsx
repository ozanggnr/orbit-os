// Settings > Connections > Calendar links (UI-7a, ADR-0036). A feed address is a secret: the page sends it
// once, then only ever sees the site name with the rest hidden. Errors name the feed, never the address.
import { useCallback, useEffect, useState } from 'react';
import type { FormEvent, ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import type { FeedInfo_Serialize as FeedInfo, FeedResult_Serialize as FeedResult } from '../../ipc/generated';
import type { IpcResult } from '../../ipc/client';
import { Calendar, CircleAlert, CircleCheck, Plus, RefreshCw } from '../../ui/icons';
import { Button, Input, Switch } from '../../ui/primitives';
import { useMinuteNow } from '../../shared/useMinuteNow';
import { formatLastUpdated } from '../google/agendaHelpers';
import { CONNECTIONS_COPY, FEED_ERROR_COPY } from '../google/copy';
import styles from './Settings.module.css';

const MAX_FEEDS = 5;

function useFeeds(refreshKey: number): {
  readonly feeds: readonly FeedInfo[];
  readonly loaded: boolean;
  readonly error: string | null;
  readonly busyId: string | null;
  readonly run: (id: string | null, action: () => Promise<IpcResult<FeedResult>>) => Promise<boolean>;
} {
  const [feeds, setFeeds] = useState<readonly FeedInfo[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    void ipc.connections.feedsList().then((res) => {
      if (!active) return;
      if (res.ok) setFeeds(res.value.feeds);
      setLoaded(true);
    });
    return () => {
      active = false;
    };
  }, [refreshKey]);

  const run = useCallback(async (id: string | null, action: () => Promise<IpcResult<FeedResult>>): Promise<boolean> => {
    setBusyId(id ?? 'new');
    setError(null);
    const res = await action();
    setBusyId(null);
    if (!res.ok) {
      setError(res.error.message);
      return false;
    }
    setFeeds(res.value.feeds);
    const kind = res.value.error;
    if (kind) {
      const name = res.value.feeds.find((feed) => feed.id === id)?.name ?? '';
      setError(FEED_ERROR_COPY(name)[kind] ?? null);
    }
    return kind === null;
  }, []);

  return { feeds, loaded, error, busyId, run };
}

interface FeedRowProps {
  readonly feed: FeedInfo;
  readonly busy: boolean;
  readonly nowMs: number;
  readonly run: (id: string | null, action: () => Promise<IpcResult<FeedResult>>) => Promise<boolean>;
}

function FeedRow({ feed, busy, nowMs, run }: FeedRowProps): ReactElement {
  const [renaming, setRenaming] = useState(false);
  const [name, setName] = useState(feed.name);
  const [confirming, setConfirming] = useState(false);
  const failed = feed.lastError !== null;
  const errorText = feed.lastError ? FEED_ERROR_COPY(feed.name)[feed.lastError] : null;
  const status = feed.refreshing
    ? CONNECTIONS_COPY.refreshing
    : feed.lastUpdatedMs === null
      ? CONNECTIONS_COPY.neverUpdated
      : `${formatLastUpdated(feed.lastUpdatedMs, nowMs)} · ${CONNECTIONS_COPY.eventsCount(feed.eventCount)}`;

  const submitName = (event: FormEvent): void => {
    event.preventDefault();
    void run(feed.id, () => ipc.connections.feedRename(feed.id, name)).then((ok) => {
      if (ok) setRenaming(false);
    });
  };

  return (
    <li className={styles['feedItem']} data-testid="feed-row">
      <div className={styles['row']}>
        <span className={styles['appRowLabel']}>
          {failed ? (
            <CircleAlert size={16} aria-hidden="true" className={styles['statusWarnIcon']} />
          ) : (
            <CircleCheck size={16} aria-hidden="true" className={styles['statusOkIcon']} />
          )}
          <span className={styles['label']}>{feed.name}</span>
          <span className={styles['pathText']} title={feed.maskedUrl}>{feed.maskedUrl}</span>
        </span>
        <Switch
          label={`${feed.name} ${CONNECTIONS_COPY.enabledSuffix}`}
          checked={feed.enabled}
          disabled={busy}
          onCheckedChange={(enabled) => void run(feed.id, () => ipc.connections.feedSetEnabled(feed.id, enabled))}
        />
      </div>
      <p className={styles['note']} role="status">
        {failed ? errorText : status}
      </p>
      {renaming ? (
        <form className={styles['inlineForm']} onSubmit={submitName}>
          <Input label={CONNECTIONS_COPY.feedNameLabel} value={name} maxLength={60} onChange={(event) => setName(event.target.value)} />
          <div className={styles['rowActions']}>
            <Button type="submit" size="sm" variant="primary" disabled={busy}>
              {CONNECTIONS_COPY.saveName}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setRenaming(false)}>
              {CONNECTIONS_COPY.cancel}
            </Button>
          </div>
        </form>
      ) : confirming ? (
        <div className={styles['rowActions']}>
          <Button size="sm" variant="danger" disabled={busy} onClick={() => void run(feed.id, () => ipc.connections.feedRemove(feed.id))}>
            {CONNECTIONS_COPY.removeConfirm}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setConfirming(false)}>
            {CONNECTIONS_COPY.keep}
          </Button>
        </div>
      ) : (
        <div className={styles['rowActions']}>
          {failed ? (
            <Button
              size="sm"
              variant="secondary"
              icon={<RefreshCw size={14} aria-hidden="true" />}
              disabled={busy}
              aria-label={`${CONNECTIONS_COPY.retry} ${feed.name}`}
              onClick={() => void run(feed.id, () => ipc.connections.feedRetry(feed.id))}
            >
              {CONNECTIONS_COPY.retry}
            </Button>
          ) : null}
          <Button size="sm" variant="ghost" aria-label={`${CONNECTIONS_COPY.rename} ${feed.name}`} onClick={() => setRenaming(true)}>
            {CONNECTIONS_COPY.rename}
          </Button>
          <Button size="sm" variant="ghost" aria-label={`${CONNECTIONS_COPY.remove} ${feed.name}`} onClick={() => setConfirming(true)}>
            {CONNECTIONS_COPY.remove}
          </Button>
        </div>
      )}
    </li>
  );
}

export function FeedsPanel({ refreshKey }: { readonly refreshKey: number }): ReactElement {
  const { feeds, loaded, error, busyId, run } = useFeeds(refreshKey);
  const nowMs = useMinuteNow();
  const [name, setName] = useState('');
  const [url, setUrl] = useState('');

  const add = (event: FormEvent): void => {
    event.preventDefault();
    void run(null, () => ipc.connections.feedAdd(name, url)).then((ok) => {
      if (!ok) return;
      setName('');
      setUrl('');
    });
  };

  return (
    <div className={styles['accountBody']} data-testid="feeds-panel">
      <div className={styles['accountHeader']}>
        <span className={styles['appRowLabel']}>
          <Calendar size={16} aria-hidden="true" />
          <h3 className={styles['subheading']}>{CONNECTIONS_COPY.feedsHeading}</h3>
        </span>
        <p className={styles['note']}>{CONNECTIONS_COPY.feedsIntro}</p>
      </div>
      {loaded && feeds.length === 0 ? (
        <div className={styles['field']} data-testid="feeds-empty">
          <span className={styles['label']}>{CONNECTIONS_COPY.feedsEmptyTitle}</span>
          <p className={styles['note']}>{CONNECTIONS_COPY.feedsEmptyHint}</p>
        </div>
      ) : (
        <ul className={styles['list']} aria-label={CONNECTIONS_COPY.feedsHeading}>
          {feeds.map((feed) => (
            <FeedRow key={feed.id} feed={feed} busy={busyId === feed.id} nowMs={nowMs} run={run} />
          ))}
        </ul>
      )}
      {feeds.length < MAX_FEEDS ? (
        <form className={styles['clientForm']} onSubmit={add}>
          <Input label={CONNECTIONS_COPY.feedNameLabel} value={name} maxLength={60} autoComplete="off" onChange={(event) => setName(event.target.value)} />
          <Input
            label={CONNECTIONS_COPY.feedUrlLabel}
            hint={CONNECTIONS_COPY.feedUrlHint}
            type="password"
            value={url}
            autoComplete="off"
            spellCheck={false}
            onChange={(event) => setUrl(event.target.value)}
          />
          <div className={styles['rowActions']}>
            <Button
              type="submit"
              size="sm"
              variant="primary"
              icon={<Plus size={14} aria-hidden="true" />}
              disabled={busyId !== null || name.trim() === '' || url.trim() === ''}
            >
              {busyId === 'new' ? CONNECTIONS_COPY.adding : CONNECTIONS_COPY.addFeed}
            </Button>
          </div>
        </form>
      ) : null}
      {error ? (
        <p role="alert" className={styles['error']}>
          {error}
        </p>
      ) : null}
    </div>
  );
}
