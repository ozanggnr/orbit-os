import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import {
  countDueNow,
  formatReminder,
  isDueNow,
  nextReminderIn,
  parseLocalInput,
  presetTimes,
} from './reminderModel';

const originalZone = process.env['TZ'];

beforeAll(() => {
  process.env['TZ'] = 'Europe/Berlin';
});
afterAll(() => {
  if (originalZone === undefined) delete process.env['TZ'];
  else process.env['TZ'] = originalZone;
});

const at = (iso: string): number => Date.parse(iso);

describe('presetTimes', () => {
  it('offers the four choices in the morning and leaves out "This evening" late in the day', () => {
    const morning = presetTimes(at('2026-03-10T07:00:00Z'));
    expect(morning.map((p) => p.id)).toEqual(['in10', 'in1h', 'evening', 'tomorrow']);
    const night = presetTimes(at('2026-03-10T17:30:00Z'));
    expect(night.map((p) => p.id)).toEqual(['in10', 'in1h', 'tomorrow']);
  });

  it('puts "In 10 minutes" and "In 1 hour" at exact distances', () => {
    const now = at('2026-03-10T07:00:00Z');
    const [ten, hour] = presetTimes(now);
    expect([ten?.at, hour?.at]).toEqual([now + 600_000, now + 3_600_000]);
  });

  it('keeps tomorrow morning at 09:00 on the wall clock when daylight saving starts overnight', () => {
    // Berlin 2026-03-28 23:00 CET. The next day is 23 hours long; 09:00 CEST is 07:00 UTC.
    const [, , tomorrow] = presetTimes(at('2026-03-28T22:00:00Z')).slice(-3);
    expect(new Date(tomorrow?.at ?? 0).toISOString()).toBe('2026-03-29T07:00:00.000Z');
  });

  it('keeps tomorrow morning at 09:00 when daylight saving ends overnight', () => {
    const list = presetTimes(at('2026-10-24T20:00:00Z'));
    const tomorrow = list[list.length - 1];
    // 2026-10-25 09:00 CET is 08:00 UTC.
    expect(new Date(tomorrow?.at ?? 0).toISOString()).toBe('2026-10-25T08:00:00.000Z');
  });
});

describe('parseLocalInput', () => {
  const now = at('2026-03-10T07:00:00Z');

  it('accepts a future local time', () => {
    const result = parseLocalInput('2026-03-10T18:30', now);
    expect(result).toEqual({ ok: true, at: at('2026-03-10T17:30:00Z') });
  });

  it('refuses a time that has passed, the current minute and empty or broken input', () => {
    expect(parseLocalInput('2026-03-10T07:00', now)).toEqual({ ok: false, reason: 'past' });
    expect(parseLocalInput('2026-03-09T09:00', now)).toEqual({ ok: false, reason: 'past' });
    expect(parseLocalInput('', now)).toEqual({ ok: false, reason: 'empty' });
    expect(parseLocalInput('tomorrow', now)).toEqual({ ok: false, reason: 'invalid' });
    expect(parseLocalInput('2026-02-30T10:00', now)).toEqual({ ok: false, reason: 'invalid' });
  });

  it('refuses a time inside the hour that does not exist when the clocks go forward', () => {
    expect(parseLocalInput('2026-03-29T02:30', now)).toEqual({ ok: false, reason: 'invalid' });
  });

  it('accepts the repeated hour when the clocks go back, as its first occurrence', () => {
    const result = parseLocalInput('2026-10-25T02:30', now);
    expect(result.ok).toBe(true);
  });
});

describe('formatReminder', () => {
  const now = at('2026-03-10T07:00:00Z');
  it('shows only the time today, "Tomorrow" with a time, and a date after that', () => {
    expect(formatReminder(at('2026-03-10T17:00:00Z'), now, 'en-GB')).toBe('18:00');
    expect(formatReminder(at('2026-03-11T08:00:00Z'), now, 'en-GB')).toBe('Tomorrow 09:00');
    expect(formatReminder(at('2026-03-14T08:00:00Z'), now, 'en-GB')).toMatch(/^Sat,? 14 Mar,? 09:00$/);
  });
});

describe('due now', () => {
  const now = 1_000_000;
  const rows = [
    { done: false, remindAt: now - 1 },
    { done: false, remindAt: now },
    { done: true, remindAt: now - 5 },
    { done: false, remindAt: now + 5_000 },
    { done: false, remindAt: null },
  ];
  it('counts open tasks whose time has come, including the exact moment', () => {
    expect(isDueNow(rows[0]!, now)).toBe(true);
    expect(isDueNow(rows[1]!, now)).toBe(true);
    expect(isDueNow(rows[2]!, now)).toBe(false);
    expect(countDueNow(rows, now)).toBe(2);
  });
  it('finds the wait for the soonest reminder still to come', () => {
    expect(nextReminderIn(rows, now)).toBe(5_000);
    expect(nextReminderIn([{ done: false, remindAt: null }], now)).toBeNull();
  });
});
