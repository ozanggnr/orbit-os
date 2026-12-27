// Pure rules of the Widgets tab (ADR-0035): world-clock formatting with Intl (so DST comes from the platform's
// time zone data), uptime and size wording, and the zone-name checks the Settings screen uses.
// No React and no IPC.

export const MAX_WORLD_CLOCKS = 4;
/** The stats are read this often while the tab is on screen, and not at all otherwise. */
export const SAMPLE_INTERVAL_MS = 1000;

const MS_PER_DAY = 86_400_000;

/** True when the runtime knows this IANA zone name. */
export function isValidZone(zone: string): boolean {
  if (!/^[A-Za-z][A-Za-z0-9_+\-/]{0,63}$/.test(zone) || zone.includes('..')) return false;
  try {
    new Intl.DateTimeFormat('en', { timeZone: zone });
    return true;
  } catch {
    return false;
  }
}

/** "America/Argentina/Buenos_Aires" becomes "Buenos Aires". */
export function zoneCity(zone: string): string {
  const last = zone.split('/').pop() ?? zone;
  return last.replaceAll('_', ' ');
}

export interface ZoneClock {
  readonly zone: string;
  readonly city: string;
  readonly time: string;
  /** "GMT+3", from the zone's rules at that moment, so it changes across a DST switch. */
  readonly offset: string;
  readonly day: 'yesterday' | 'today' | 'tomorrow';
}

function dayKey(nowMs: number, zone: string | undefined): number {
  const parts = new Intl.DateTimeFormat('en-CA', {
    timeZone: zone,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).formatToParts(new Date(nowMs));
  const pick = (type: string): number => Number(parts.find((part) => part.type === type)?.value ?? 0);
  return Date.UTC(pick('year'), pick('month') - 1, pick('day'));
}

/** `locale` is only set by tests, so their output does not depend on the machine. */
export function formatZoneClock(nowMs: number, zone: string, locale?: string): ZoneClock {
  const date = new Date(nowMs);
  const time = new Intl.DateTimeFormat(locale, {
    timeZone: zone,
    hour: '2-digit',
    minute: '2-digit',
    hourCycle: locale === undefined ? undefined : 'h23',
  }).format(date);
  const rawOffset =
    new Intl.DateTimeFormat('en', { timeZone: zone, timeZoneName: 'shortOffset' })
      .formatToParts(date)
      .find((part) => part.type === 'timeZoneName')?.value ?? '';
  // Some ICU versions answer plain "GMT" for zero; one spelling keeps the text the same everywhere.
  const offset = rawOffset === 'GMT' ? 'GMT+0' : rawOffset;
  const difference = Math.round((dayKey(nowMs, zone) - dayKey(nowMs, undefined)) / MS_PER_DAY);
  const day = difference < 0 ? 'yesterday' : difference > 0 ? 'tomorrow' : 'today';
  return { zone, city: zoneCity(zone), time, offset, day };
}

export function dayText(day: ZoneClock['day']): string {
  return day === 'today' ? 'Today' : day === 'tomorrow' ? 'Tomorrow' : 'Yesterday';
}

/** "3 d 4 h", "5 h 12 m", "12 m". */
export function formatUptime(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  const days = Math.floor(minutes / 1440);
  const hours = Math.floor((minutes % 1440) / 60);
  const rest = minutes % 60;
  if (days > 0) return `${days} d ${hours} h`;
  if (hours > 0) return `${hours} h ${rest} m`;
  return `${rest} m`;
}

export function formatMemory(usedMib: number, totalMib: number): string {
  const gib = (mib: number): string => (mib / 1024).toFixed(1);
  return `${gib(usedMib)} of ${gib(totalMib)} GB`;
}

export function formatDisk(freeGib: number, totalGib: number): string {
  return `${freeGib} GB free of ${totalGib} GB`;
}

/** The zones the platform knows, for the Settings suggestions. Empty when the runtime cannot list them. */
export function knownZones(): readonly string[] {
  const list = (Intl as unknown as { supportedValuesOf?: (key: string) => string[] }).supportedValuesOf;
  try {
    return list === undefined ? [] : list('timeZone');
  } catch {
    return [];
  }
}

/** Adds a zone when it is valid, new and there is room. Returns the list unchanged otherwise. */
export function withZone(zones: readonly string[], zone: string): readonly string[] {
  const trimmed = zone.trim();
  if (zones.length >= MAX_WORLD_CLOCKS || zones.includes(trimmed) || !isValidZone(trimmed)) return zones;
  return [...zones, trimmed];
}

export function withoutZone(zones: readonly string[], zone: string): readonly string[] {
  return zones.filter((candidate) => candidate !== zone);
}
