// Widgets tab (UI-3b, ADR-0035): up to four world clocks (formatted here with Intl, so DST follows the platform's
// zone data), the battery when there is one, and CPU, memory, free disk space and uptime. The numbers are read
// once a second only while the tab is visible; leaving the tab stops the reads and resets the CPU baseline.
// No weather and no network.
import { useEffect, useState } from 'react';
import type { ReactElement } from 'react';
import { ipc } from '../../../ipc/client';
import type { WidgetStats_Serialize as WidgetStats } from '../../../ipc/generated';
import { useMinuteNow } from '../../../shared/useMinuteNow';
import { Battery, BatteryCharging, Clock, Cpu, HardDrive, MemoryStick } from '../../../ui/icons';
import {
  SAMPLE_INTERVAL_MS,
  dayText,
  formatDisk,
  formatMemory,
  formatUptime,
  formatZoneClock,
  isValidZone,
} from './widgetsModel';
import styles from './WidgetsTab.module.css';

export interface WidgetsTabProps {
  /** True while the island is open. Stats are read only then. */
  readonly visible: boolean;
  /** IANA zone names from Settings, at most four. */
  readonly worldClocks: readonly string[];
}

type Phase = 'loading' | 'ready' | 'unavailable' | 'failed';

function useWidgetStats(visible: boolean): { readonly phase: Phase; readonly stats: WidgetStats | null } {
  const [phase, setPhase] = useState<Phase>('loading');
  const [stats, setStats] = useState<WidgetStats | null>(null);

  useEffect(() => {
    if (!visible) return () => undefined;
    let active = true;
    const read = (): void => {
      void ipc.widgets.sample().then((res) => {
        if (!active) return;
        if (!res.ok) return setPhase('failed');
        setStats(res.value);
        setPhase(res.value.available ? 'ready' : 'unavailable');
      });
    };
    read();
    const id = window.setInterval(read, SAMPLE_INTERVAL_MS);
    return () => {
      active = false;
      window.clearInterval(id);
      void ipc.widgets.reset();
    };
  }, [visible]);

  return { phase, stats };
}

function Clocks({ zones }: { readonly zones: readonly string[] }): ReactElement {
  const nowMs = useMinuteNow();
  const valid = zones.filter(isValidZone);
  if (valid.length === 0) {
    return <p className={styles['hint']}>No world clocks yet. Add up to four in Settings, under Island.</p>;
  }
  return (
    <ul className={styles['rows']} aria-label="World clocks">
      {valid.map((zone) => {
        const clock = formatZoneClock(nowMs, zone);
        return (
          <li key={zone} className={styles['row']}>
            <Clock size={16} aria-hidden="true" className={styles['rowIcon']} />
            <span className={styles['rowText']}>
              <span className={styles['rowTitle']} title={zone}>
                {clock.city}
              </span>
              <span className={styles['rowSub']}>
                {dayText(clock.day)}, {clock.offset}
              </span>
            </span>
            <span className={styles['value']}>{clock.time}</span>
          </li>
        );
      })}
    </ul>
  );
}

interface StatRowProps {
  readonly icon: ReactElement;
  readonly label: string;
  readonly value: string;
  /** 0 to 100, drawn as a thin bar. Omitted for rows that are not a share. */
  readonly percent?: number | undefined;
}

function StatRow({ icon, label, value, percent }: StatRowProps): ReactElement {
  return (
    <li className={styles['row']}>
      <span className={styles['rowIcon']} aria-hidden="true">
        {icon}
      </span>
      <span className={styles['rowText']}>
        <span className={styles['rowTitle']}>{label}</span>
        {percent === undefined ? null : (
          <span className={styles['bar']} aria-hidden="true">
            <span className={styles['barFill']} style={{ width: `${Math.min(100, Math.max(0, percent))}%` }} />
          </span>
        )}
      </span>
      <span className={styles['value']}>{value}</span>
    </li>
  );
}

function Stats({ stats }: { readonly stats: WidgetStats }): ReactElement {
  const battery = stats.battery;
  return (
    <ul className={styles['rows']} aria-label="This PC">
      <StatRow
        icon={<Cpu size={16} />}
        label="CPU"
        value={stats.cpuPercent === null ? '…' : `${stats.cpuPercent}%`}
        percent={stats.cpuPercent ?? 0}
      />
      <StatRow
        icon={<MemoryStick size={16} />}
        label="Memory"
        value={formatMemory(stats.memoryUsedMib, stats.memoryTotalMib)}
        percent={stats.memoryPercent}
      />
      <StatRow
        icon={<HardDrive size={16} />}
        label="Disk"
        value={formatDisk(stats.diskFreeGib, stats.diskTotalGib)}
      />
      <StatRow icon={<Clock size={16} />} label="Uptime" value={formatUptime(stats.uptimeSecs)} />
      {battery === null ? null : (
        <StatRow
          icon={battery.charging ? <BatteryCharging size={16} /> : <Battery size={16} />}
          label={battery.charging ? 'Battery, charging' : battery.onAc ? 'Battery, plugged in' : 'Battery'}
          value={battery.percent === null ? 'Unknown' : `${battery.percent}%`}
          percent={battery.percent ?? undefined}
        />
      )}
    </ul>
  );
}

export default function WidgetsTab({ visible, worldClocks }: WidgetsTabProps): ReactElement {
  const { phase, stats } = useWidgetStats(visible);
  return (
    <div className={styles['panel']} data-testid="widgets-tab" role="region" aria-label="Widgets" tabIndex={0}>
      <section className={styles['group']} aria-label="World clocks">
        <h3 className={styles['heading']}>World clocks</h3>
        <Clocks zones={worldClocks} />
      </section>
      <section className={styles['group']} aria-label="System">
        <h3 className={styles['heading']}>This PC</h3>
        {phase === 'loading' ? <p className={styles['hint']}>Reading system numbers…</p> : null}
        {phase === 'unavailable' ? (
          <p className={styles['hint']}>System numbers are not available on this platform.</p>
        ) : null}
        {phase === 'failed' && stats === null ? (
          <p className={styles['hint']} role="alert">
            System numbers could not be read.
          </p>
        ) : null}
        {stats !== null && stats.available ? <Stats stats={stats} /> : null}
      </section>
    </div>
  );
}
