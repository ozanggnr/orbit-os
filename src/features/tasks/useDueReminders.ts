// How many tasks on this PC are due now, for the island's pill (UI-8a). It works without any system toast, so a reminder
// is never lost to Focus Assist. One timer is armed for the next reminder; nothing polls. After sleep the late timer
// fires on wake, and a visibility change re-reads the clock too.
import { useEffect, useState } from 'react';
import { ipc } from '../../ipc/client';
import { countDueNow, nextReminderIn } from './reminderModel';
import type { Remindable } from './reminderModel';

/** The longest wait in one piece, so a changed system clock is noticed within the hour. */
const MAX_WAIT_MS = 60 * 60 * 1000;

export function useDueReminders(): number {
  const [rows, setRows] = useState<readonly Remindable[]>([]);
  const [nowMs, setNowMs] = useState(() => Date.now());

  useEffect(() => {
    let active = true;
    const load = (): void => {
      void ipc.todos.list().then((res) => {
        if (!active || !res.ok) return;
        setRows(res.value.map((t) => ({ done: t.done, remindAt: t.remindAt ?? null })));
        setNowMs(Date.now());
      });
    };
    load();
    let stop: (() => void) | undefined;
    void ipc.events
      .onTodosChanged(load)
      .then((off) => {
        if (active) stop = off;
        else off();
      })
      .catch(() => undefined);
    const onVisible = (): void => setNowMs(Date.now());
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      active = false;
      stop?.();
      document.removeEventListener('visibilitychange', onVisible);
    };
  }, []);

  useEffect(() => {
    const wait = nextReminderIn(rows, nowMs);
    if (wait === null) return undefined;
    const timer = window.setTimeout(() => setNowMs(Date.now()), Math.min(wait, MAX_WAIT_MS) + 50);
    return () => window.clearTimeout(timer);
  }, [rows, nowMs]);

  return countDueNow(rows, nowMs);
}
