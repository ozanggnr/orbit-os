import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import {
  MAX_WORLD_CLOCKS,
  dayText,
  formatDisk,
  formatMemory,
  formatUptime,
  formatZoneClock,
  isValidZone,
  withZone,
  withoutZone,
  zoneCity,
} from './widgetsModel';

const at = (iso: string): number => Date.parse(iso);

describe('world clocks across DST (fixed dates, en-GB 24 h)', () => {
  const previousZone = process.env['TZ'];
  beforeAll(() => {
    process.env['TZ'] = 'UTC';
  });
  afterAll(() => {
    if (previousZone === undefined) delete process.env['TZ'];
    else process.env['TZ'] = previousZone;
  });

  it('skips the hour when New York springs forward', () => {
    const before = formatZoneClock(at('2026-03-08T06:59:00Z'), 'America/New_York', 'en-GB');
    const after = formatZoneClock(at('2026-03-08T07:00:00Z'), 'America/New_York', 'en-GB');
    expect([before.time, before.offset]).toEqual(['01:59', 'GMT-5']);
    expect([after.time, after.offset]).toEqual(['03:00', 'GMT-4']);
  });

  it('repeats the hour when London falls back', () => {
    const summer = formatZoneClock(at('2026-10-25T00:59:00Z'), 'Europe/London', 'en-GB');
    const winter = formatZoneClock(at('2026-10-25T01:00:00Z'), 'Europe/London', 'en-GB');
    expect([summer.time, summer.offset]).toEqual(['01:59', 'GMT+1']);
    expect([winter.time, winter.offset]).toEqual(['01:00', 'GMT+0']);
  });

  it('keeps a zone without DST steady', () => {
    const winter = formatZoneClock(at('2026-01-15T12:00:00Z'), 'Europe/Istanbul', 'en-GB');
    const summer = formatZoneClock(at('2026-07-15T12:00:00Z'), 'Europe/Istanbul', 'en-GB');
    expect([winter.time, winter.offset]).toEqual(['15:00', 'GMT+3']);
    expect([summer.time, summer.offset]).toEqual(['15:00', 'GMT+3']);
  });

  it('says whether the zone is on yesterday, today or tomorrow compared with here', () => {
    const lateEvening = at('2026-06-15T23:30:00Z');
    expect(formatZoneClock(lateEvening, 'Asia/Tokyo', 'en-GB').day).toBe('tomorrow');
    expect(formatZoneClock(lateEvening, 'Pacific/Honolulu', 'en-GB').day).toBe('today');
    expect(formatZoneClock(at('2026-06-15T02:00:00Z'), 'America/Los_Angeles', 'en-GB').day).toBe('yesterday');
  });
});

describe('zone names', () => {
  it('accepts real IANA names and rejects everything else', () => {
    expect(isValidZone('Europe/Istanbul')).toBe(true);
    expect(isValidZone('America/Argentina/Buenos_Aires')).toBe(true);
    expect(isValidZone('UTC')).toBe(true);
    expect(isValidZone('Mars/Olympus')).toBe(false);
    expect(isValidZone('')).toBe(false);
    expect(isValidZone('../etc/passwd')).toBe(false);
    expect(isValidZone('Europe/Istanbul; drop')).toBe(false);
  });

  it('shows the city part', () => {
    expect(zoneCity('America/Argentina/Buenos_Aires')).toBe('Buenos Aires');
    expect(zoneCity('UTC')).toBe('UTC');
  });

  it('adds up to four unique valid zones', () => {
    let zones: readonly string[] = [];
    zones = withZone(zones, 'Europe/Istanbul');
    zones = withZone(zones, 'Europe/Istanbul');
    zones = withZone(zones, 'Nowhere/Land');
    zones = withZone(zones, ' Asia/Tokyo ');
    expect(zones).toEqual(['Europe/Istanbul', 'Asia/Tokyo']);
    zones = withZone(withZone(withZone(zones, 'America/New_York'), 'Europe/London'), 'Asia/Dubai');
    expect(zones).toHaveLength(MAX_WORLD_CLOCKS);
  });

  it('removes a zone', () => {
    expect(withoutZone(['a', 'b'], 'a')).toEqual(['b']);
  });
});

describe('wording', () => {
  it('words uptime in the two largest units', () => {
    expect(formatUptime(59)).toBe('0 m');
    expect(formatUptime(12 * 60)).toBe('12 m');
    expect(formatUptime(5 * 3600 + 12 * 60)).toBe('5 h 12 m');
    expect(formatUptime(3 * 86_400 + 4 * 3600 + 59)).toBe('3 d 4 h');
  });

  it('words memory and disk in gigabytes', () => {
    expect(formatMemory(12 * 1024, 16 * 1024)).toBe('12.0 of 16.0 GB');
    expect(formatDisk(51, 475)).toBe('51 GB free of 475 GB');
    expect(dayText('tomorrow')).toBe('Tomorrow');
  });
});
