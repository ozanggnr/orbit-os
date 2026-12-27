//! `RRULE` expansion for calendar feeds (UI-7a, ADR-0036).
//!
//! Works on naive wall-clock datetimes; the caller attaches the zone afterwards, so a weekly 09:00 meeting
//! stays at 09:00 across a DST change. Supports FREQ DAILY/WEEKLY/MONTHLY/YEARLY, INTERVAL, COUNT, UNTIL,
//! BYDAY (with ordinals), BYMONTHDAY, BYMONTH, BYSETPOS and WKST. Anything else in the rule is ignored.
//! Bounded work: at most `MAX_PERIODS` periods are walked and `MAX_OCCURRENCES` instances returned.

use time::{Date, Duration, Month, PrimitiveDateTime, Weekday};

use super::ics::{parse_date, parse_datetime};

pub const MAX_PERIODS: u32 = 60_000;
pub const MAX_OCCURRENCES: usize = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rrule {
    pub freq: Freq,
    pub interval: u32,
    pub count: Option<u32>,
    pub until: Option<PrimitiveDateTime>,
    pub by_day: Vec<(i8, Weekday)>,
    pub by_month_day: Vec<i8>,
    pub by_month: Vec<u8>,
    pub by_set_pos: Vec<i32>,
    pub week_start: Weekday,
}

fn weekday_of(code: &str) -> Option<Weekday> {
    Some(match code {
        "MO" => Weekday::Monday,
        "TU" => Weekday::Tuesday,
        "WE" => Weekday::Wednesday,
        "TH" => Weekday::Thursday,
        "FR" => Weekday::Friday,
        "SA" => Weekday::Saturday,
        "SU" => Weekday::Sunday,
        _ => return None,
    })
}

pub fn parse_rrule(text: &str) -> Option<Rrule> {
    let mut r = Rrule {
        freq: Freq::Daily,
        interval: 1,
        count: None,
        until: None,
        by_day: Vec::new(),
        by_month_day: Vec::new(),
        by_month: Vec::new(),
        by_set_pos: Vec::new(),
        week_start: Weekday::Monday,
    };
    let mut have_freq = false;
    for part in text.split(';') {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        match key.trim().to_ascii_uppercase().as_str() {
            "FREQ" => {
                r.freq = match value.trim().to_ascii_uppercase().as_str() {
                    "DAILY" => Freq::Daily,
                    "WEEKLY" => Freq::Weekly,
                    "MONTHLY" => Freq::Monthly,
                    "YEARLY" => Freq::Yearly,
                    _ => return None,
                };
                have_freq = true;
            }
            "INTERVAL" => r.interval = value.trim().parse::<u32>().ok()?.clamp(1, 1_000),
            "COUNT" => r.count = Some(value.trim().parse().ok()?),
            "UNTIL" => {
                r.until = parse_datetime(value)
                    .map(|(d, _)| d)
                    .or_else(|| parse_date(value).and_then(|d| d.with_hms(23, 59, 59).ok()));
            }
            "BYDAY" => {
                for item in value.split(',') {
                    let item = item.trim().to_ascii_uppercase();
                    let split = item.len().checked_sub(2)?;
                    if !item.is_char_boundary(split) {
                        return None;
                    }
                    let (num, day) = item.split_at(split);
                    let nth: i8 = if num.is_empty() { 0 } else { num.parse().ok()? };
                    r.by_day.push((nth, weekday_of(day)?));
                }
            }
            "BYMONTHDAY" => {
                r.by_month_day = value
                    .split(',')
                    .filter_map(|v| v.trim().parse().ok())
                    .collect()
            }
            "BYMONTH" => {
                r.by_month = value
                    .split(',')
                    .filter_map(|v| v.trim().parse().ok())
                    .collect()
            }
            "BYSETPOS" => {
                r.by_set_pos = value
                    .split(',')
                    .filter_map(|v| v.trim().parse().ok())
                    .collect()
            }
            "WKST" => r.week_start = weekday_of(value.trim())?,
            _ => {}
        }
    }
    have_freq.then_some(r)
}

fn days_in_month(year: i32, month: Month) -> u8 {
    month.length(year)
}

fn monthday(year: i32, month: u8, day: i8) -> Option<Date> {
    let m = Month::try_from(month).ok()?;
    let len = i16::from(days_in_month(year, m));
    let d = if day > 0 {
        i16::from(day)
    } else {
        len + i16::from(day) + 1
    };
    if d < 1 || d > len {
        return None;
    }
    Date::from_calendar_date(year, m, u8::try_from(d).ok()?).ok()
}

/// Dates in `year`-`month` matching a BYDAY entry (`nth` 0 means every such weekday).
fn weekdays_in_month(year: i32, month: u8, nth: i8, weekday: Weekday) -> Vec<Date> {
    let mut all = Vec::new();
    for d in 1..=31 {
        let Some(date) = monthday(year, month, d) else {
            break;
        };
        if date.weekday() == weekday {
            all.push(date);
        }
    }
    match nth {
        0 => all,
        n if n > 0 => all
            .get(usize::try_from(n - 1).unwrap_or(usize::MAX))
            .copied()
            .into_iter()
            .collect(),
        n => {
            let back = usize::try_from(-i16::from(n)).unwrap_or(usize::MAX);
            all.len()
                .checked_sub(back)
                .and_then(|i| all.get(i).copied())
                .into_iter()
                .collect()
        }
    }
}

fn week_start_of(date: Date, wkst: Weekday) -> Date {
    let back = (7 + i64::from(date.weekday().number_days_from_monday())
        - i64::from(wkst.number_days_from_monday()))
        % 7;
    date - Duration::days(back)
}

fn period_candidates(r: &Rrule, start: Date, k: u32) -> Vec<Date> {
    let step = i64::from(k) * i64::from(r.interval);
    let mut out: Vec<Date> = Vec::new();
    match r.freq {
        Freq::Daily => {
            if let Some(d) = start.checked_add(Duration::days(step)) {
                out.push(d);
            }
        }
        Freq::Weekly => {
            let Some(base) = week_start_of(start, r.week_start).checked_add(Duration::weeks(step))
            else {
                return out;
            };
            let days: Vec<Weekday> = if r.by_day.is_empty() {
                vec![start.weekday()]
            } else {
                r.by_day.iter().map(|(_, w)| *w).collect()
            };
            for w in days {
                let off = (7 + i64::from(w.number_days_from_monday())
                    - i64::from(r.week_start.number_days_from_monday()))
                    % 7;
                out.push(base + Duration::days(off));
            }
        }
        Freq::Monthly | Freq::Yearly => {
            let (year, months): (i32, Vec<u8>) = if r.freq == Freq::Monthly {
                let index =
                    i64::from(start.year()) * 12 + i64::from(u8::from(start.month())) - 1 + step;
                let year = i32::try_from(index.div_euclid(12)).unwrap_or(9999);
                let month = u8::try_from(index.rem_euclid(12) + 1).unwrap_or(1);
                (year, vec![month])
            } else {
                let year = start
                    .year()
                    .saturating_add(i32::try_from(step).unwrap_or(0));
                let months = if r.by_month.is_empty() {
                    vec![u8::from(start.month())]
                } else {
                    r.by_month.clone()
                };
                (year, months)
            };
            for month in months {
                if !r.by_day.is_empty() {
                    for (nth, w) in &r.by_day {
                        out.extend(weekdays_in_month(year, month, *nth, *w));
                    }
                } else if !r.by_month_day.is_empty() {
                    out.extend(
                        r.by_month_day
                            .iter()
                            .filter_map(|d| monthday(year, month, *d)),
                    );
                } else if let Some(d) =
                    monthday(year, month, i8::try_from(start.day()).unwrap_or(1))
                {
                    out.push(d);
                }
            }
        }
    }
    // Narrowing filters for the finer frequencies.
    if r.freq != Freq::Yearly && !r.by_month.is_empty() {
        out.retain(|d| r.by_month.contains(&u8::from(d.month())));
    }
    if matches!(r.freq, Freq::Daily) {
        if !r.by_day.is_empty() {
            out.retain(|d| r.by_day.iter().any(|(_, w)| *w == d.weekday()));
        }
        if !r.by_month_day.is_empty() {
            out.retain(|d| {
                r.by_month_day
                    .iter()
                    .any(|m| monthday(d.year(), u8::from(d.month()), *m) == Some(*d))
            });
        }
    }
    out.sort();
    out.dedup();
    if !r.by_set_pos.is_empty() {
        let n = i32::try_from(out.len()).unwrap_or(0);
        let picked: Vec<Date> = r
            .by_set_pos
            .iter()
            .filter_map(|p| {
                let i = if *p > 0 { p - 1 } else { n + p };
                usize::try_from(i).ok().and_then(|i| out.get(i).copied())
            })
            .collect();
        out = picked;
        out.sort();
    }
    out
}

/// Expands `rule` from `start`. Returns every instance (counted from `start`, COUNT included) whose start is at
/// or before `window_end`, keeping only those at or after `window_start`.
pub fn expand(
    rule: &Rrule,
    start: PrimitiveDateTime,
    window_start: PrimitiveDateTime,
    window_end: PrimitiveDateTime,
) -> Vec<PrimitiveDateTime> {
    let mut out = Vec::new();
    let mut produced: u32 = 0;
    // Nothing at or after the window start can come out of a rule that ended before it.
    if rule.until.is_some_and(|u| u < window_start) {
        return out;
    }
    for k in 0..MAX_PERIODS {
        let candidates = period_candidates(rule, start.date(), k);
        if candidates.is_empty() && period_is_past(rule, start.date(), k, window_end.date()) {
            break;
        }
        let mut any_in_range = false;
        for date in candidates {
            let at = PrimitiveDateTime::new(date, start.time());
            if at < start {
                continue;
            }
            if at > window_end || rule.until.is_some_and(|u| at > u) {
                continue;
            }
            any_in_range = true;
            produced += 1;
            if rule.count.is_some_and(|c| produced > c) {
                return out;
            }
            if at >= window_start {
                out.push(at);
                if out.len() >= MAX_OCCURRENCES {
                    return out;
                }
            }
        }
        if !any_in_range && period_is_past(rule, start.date(), k, window_end.date()) {
            break;
        }
    }
    out
}

/// True once the period `k` begins after `limit`, so later periods cannot produce anything in range.
fn period_is_past(rule: &Rrule, start: Date, k: u32, limit: Date) -> bool {
    let step = i64::from(k) * i64::from(rule.interval);
    let begins = match rule.freq {
        Freq::Daily => start.checked_add(Duration::days(step)),
        Freq::Weekly => week_start_of(start, rule.week_start).checked_add(Duration::weeks(step)),
        Freq::Monthly => start.checked_add(Duration::days(step * 28)),
        Freq::Yearly => start.checked_add(Duration::days(step * 365)),
    };
    // Monthly and yearly estimates run early, so only stop a clear margin past the limit.
    begins.is_none_or(|b| b > limit + Duration::days(40))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(text: &str) -> PrimitiveDateTime {
        parse_datetime(text).unwrap().0
    }

    fn run(rule: &str, start: &str, from: &str, to: &str) -> Vec<String> {
        expand(&parse_rrule(rule).unwrap(), dt(start), dt(from), dt(to))
            .iter()
            .map(|d| format!("{}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day()))
            .collect()
    }

    #[test]
    fn weekly_with_count_and_interval() {
        let got = run(
            "FREQ=WEEKLY;COUNT=3",
            "20260105T090000",
            "20260101T000000",
            "20261231T000000",
        );
        assert_eq!(got, ["2026-01-05", "2026-01-12", "2026-01-19"]);
        let biweekly = run(
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=4",
            "20260105T090000",
            "20260101T000000",
            "20261231T000000",
        );
        assert_eq!(
            biweekly,
            ["2026-01-05", "2026-01-07", "2026-01-19", "2026-01-21"]
        );
    }

    #[test]
    fn until_and_window_bound_the_result() {
        let got = run(
            "FREQ=DAILY;UNTIL=20260110T235959Z",
            "20260105T090000",
            "20260108T000000",
            "20261231T000000",
        );
        assert_eq!(got, ["2026-01-08", "2026-01-09", "2026-01-10"]);
        let none = run(
            "FREQ=DAILY",
            "20260105T090000",
            "20260201T000000",
            "20260203T235959",
        );
        assert_eq!(none, ["2026-02-01", "2026-02-02", "2026-02-03"]);
    }

    #[test]
    fn monthly_by_ordinal_weekday_and_last_day() {
        let second_tue = run(
            "FREQ=MONTHLY;BYDAY=2TU;COUNT=3",
            "20260113T100000",
            "20260101T000000",
            "20261231T000000",
        );
        assert_eq!(second_tue, ["2026-01-13", "2026-02-10", "2026-03-10"]);
        let last_day = run(
            "FREQ=MONTHLY;BYMONTHDAY=-1;COUNT=3",
            "20260131T100000",
            "20260101T000000",
            "20261231T000000",
        );
        assert_eq!(last_day, ["2026-01-31", "2026-02-28", "2026-03-31"]);
        let last_weekday = run(
            "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=2",
            "20260130T100000",
            "20260101T000000",
            "20261231T000000",
        );
        assert_eq!(last_weekday, ["2026-01-30", "2026-02-27"]);
        // The 31st does not exist in short months: those months are skipped.
        let thirty_first = run(
            "FREQ=MONTHLY;COUNT=3",
            "20260131T100000",
            "20260101T000000",
            "20261231T000000",
        );
        assert_eq!(thirty_first, ["2026-01-31", "2026-03-31", "2026-05-31"]);
    }

    #[test]
    fn yearly_and_bad_rules() {
        let yearly = run(
            "FREQ=YEARLY;COUNT=3",
            "20240229T120000",
            "20240101T000000",
            "20400101T000000",
        );
        assert_eq!(yearly, ["2024-02-29", "2028-02-29", "2032-02-29"]);
        let nov = run(
            "FREQ=YEARLY;BYMONTH=11;BYDAY=4TH;COUNT=2",
            "20251127T120000",
            "20250101T000000",
            "20300101T000000",
        );
        assert_eq!(nov, ["2025-11-27", "2026-11-26"]);
        assert!(parse_rrule("COUNT=3").is_none());
        assert!(parse_rrule("FREQ=SECONDLY").is_none());
        assert!(parse_rrule("FREQ=WEEKLY;BYDAY=XX").is_none());
    }

    #[test]
    fn an_endless_old_rule_is_cheap_and_capped() {
        let got = run(
            "FREQ=DAILY",
            "20050101T090000",
            "20260101T000000",
            "20270301T000000",
        );
        assert!(got.len() > 400 && got.len() <= MAX_OCCURRENCES);
        let many = run(
            "FREQ=DAILY",
            "20100101T090000",
            "20100101T000000",
            "20400101T000000",
        );
        assert_eq!(many.len(), MAX_OCCURRENCES);
    }
}
