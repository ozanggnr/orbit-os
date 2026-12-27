//! Time zones from the feed's own `VTIMEZONE` blocks (UI-7a, ADR-0036).
//!
//! No zone database is bundled. A feed that names a `TZID` without defining it is read as floating time
//! (the viewer's local time); the parser tests cover that. Each zone is a list of observances (STANDARD and
//! DAYLIGHT) with a yearly rule, so DST changes are followed across years.

use time::{Date, Duration, Month, PrimitiveDateTime, Time, Weekday};

use super::ics::{parse_datetime, parse_line};

/// Years of rule onsets looked at either side of a queried local time.
const YEAR_SPAN: i32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Observance {
    onset: PrimitiveDateTime,
    offset_from: i32,
    offset_to: i32,
    rule: Option<YearlyRule>,
    extra_onsets: Vec<PrimitiveDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct YearlyRule {
    month: u8,
    /// 1..=5 or -1 for "last"; `None` means a fixed day of month.
    nth: Option<i8>,
    weekday: Option<Weekday>,
    month_day: Option<i8>,
    until: Option<PrimitiveDateTime>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Zone {
    observances: Vec<Observance>,
}

/// `+0300`, `-0530`, `+013045` to seconds.
fn parse_offset(text: &str) -> Option<i32> {
    let t = text.trim();
    let (sign, digits) = match t.as_bytes().first()? {
        b'+' => (1, &t[1..]),
        b'-' => (-1, &t[1..]),
        _ => return None,
    };
    if !(digits.len() == 4 || digits.len() == 6) || !digits.is_ascii() {
        return None;
    }
    let h: i32 = digits[0..2].parse().ok()?;
    let m: i32 = digits[2..4].parse().ok()?;
    let s: i32 = if digits.len() == 6 {
        digits[4..6].parse().ok()?
    } else {
        0
    };
    Some(sign * (h * 3600 + m * 60 + s))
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

fn parse_yearly(rule: &str) -> Option<YearlyRule> {
    let mut out = YearlyRule {
        month: 0,
        nth: None,
        weekday: None,
        month_day: None,
        until: None,
    };
    let mut yearly = false;
    for part in rule.split(';') {
        let (k, v) = part.split_once('=')?;
        match k.to_ascii_uppercase().as_str() {
            "FREQ" => yearly = v.eq_ignore_ascii_case("YEARLY"),
            "BYMONTH" => out.month = v.split(',').next()?.parse().ok()?,
            "BYDAY" => {
                let first = v.split(',').next()?;
                let (num, day) = first.split_at(first.len().checked_sub(2)?);
                out.weekday = Some(weekday_of(day)?);
                out.nth = Some(if num.is_empty() { 1 } else { num.parse().ok()? });
            }
            "BYMONTHDAY" => out.month_day = Some(v.split(',').next()?.parse().ok()?),
            "UNTIL" => {
                out.until = parse_datetime(v).map(|(d, _)| d).or_else(|| {
                    super::ics::parse_date(v).map(|d| PrimitiveDateTime::new(d, Time::MIDNIGHT))
                })
            }
            _ => {}
        }
    }
    (yearly && (1..=12).contains(&out.month)).then_some(out)
}

/// The `nth` (1..=4) `weekday` of `month` in `year`, or the last one when `nth` is negative. `None` when the month
/// has no such day (a fifth Monday that does not exist).
pub(super) fn nth_weekday(year: i32, month: Month, nth: i8, weekday: Weekday) -> Option<Date> {
    let first = Date::from_calendar_date(year, month, 1).ok()?;
    if nth > 0 {
        let shift = (7 + i64::from(weekday.number_days_from_monday())
            - i64::from(first.weekday().number_days_from_monday()))
            % 7;
        let day = first + Duration::days(shift + 7 * i64::from(nth - 1));
        return (day.month() == month).then_some(day);
    }
    let last = Date::from_calendar_date(year, month, month.length(year)).ok()?;
    let shift = (7 + i64::from(last.weekday().number_days_from_monday())
        - i64::from(weekday.number_days_from_monday()))
        % 7;
    Some(last - Duration::days(shift))
}

/// Date of the rule in `year`, if it exists.
fn rule_date(rule: &YearlyRule, year: i32) -> Option<Date> {
    let month = Month::try_from(rule.month).ok()?;
    if let (Some(nth), Some(weekday)) = (rule.nth, rule.weekday) {
        return nth_weekday(year, month, nth, weekday);
    }
    let day = rule.month_day?;
    let day = if day > 0 {
        u8::try_from(day).ok()?
    } else {
        month
            .length(year)
            .checked_sub(u8::try_from(-day - 1).ok()?)?
    };
    Date::from_calendar_date(year, month, day).ok()
}

/// Reads the lines of one `VTIMEZONE`. Returns its `TZID` and rules.
pub fn parse_zone(lines: &[String]) -> Option<(String, Zone)> {
    let mut tzid = None;
    let mut zone = Zone::default();
    let mut current: Option<Observance> = None;
    for line in lines {
        let Some(prop) = parse_line(line) else {
            continue;
        };
        match (prop.name.as_str(), current.as_mut()) {
            ("TZID", None) => tzid = Some(prop.value.trim().to_owned()),
            ("BEGIN", _)
                if matches!(
                    prop.value.trim().to_ascii_uppercase().as_str(),
                    "STANDARD" | "DAYLIGHT"
                ) =>
            {
                current = Some(Observance {
                    onset: PrimitiveDateTime::MIN,
                    offset_from: 0,
                    offset_to: 0,
                    rule: None,
                    extra_onsets: Vec::new(),
                });
            }
            ("END", Some(_)) => {
                if let Some(done) = current.take() {
                    if done.onset != PrimitiveDateTime::MIN {
                        zone.observances.push(done);
                    }
                }
            }
            ("DTSTART", Some(o)) => o.onset = parse_datetime(&prop.value)?.0,
            ("TZOFFSETFROM", Some(o)) => o.offset_from = parse_offset(&prop.value)?,
            ("TZOFFSETTO", Some(o)) => o.offset_to = parse_offset(&prop.value)?,
            ("RRULE", Some(o)) => o.rule = parse_yearly(&prop.value),
            ("RDATE", Some(o)) => o.extra_onsets.extend(
                prop.value
                    .split(',')
                    .filter_map(|v| parse_datetime(v).map(|(d, _)| d)),
            ),
            _ => {}
        }
    }
    if zone.observances.is_empty() {
        return None;
    }
    Some((tzid.filter(|t| !t.is_empty())?, zone))
}

impl Zone {
    /// A zone whose offset never changes.
    pub fn fixed(offset: i32) -> Zone {
        let since = PrimitiveDateTime::new(
            Date::from_calendar_date(1601, Month::January, 1).unwrap_or(Date::MIN),
            Time::MIDNIGHT,
        );
        Zone {
            observances: vec![Observance {
                onset: since,
                offset_from: offset,
                offset_to: offset,
                rule: None,
                extra_onsets: Vec::new(),
            }],
        }
    }

    /// A zone made of explicit changes: the wall-clock time of the change on the old clock, the offset in
    /// seconds before it and the offset after it. Before the first change the zone has the first change's
    /// "before" offset. An empty list gives a zone at UTC.
    pub fn from_changes(changes: &[(PrimitiveDateTime, i32, i32)]) -> Zone {
        Zone {
            observances: changes
                .iter()
                .map(|&(onset, from, to)| Observance {
                    onset,
                    offset_from: from,
                    offset_to: to,
                    rule: None,
                    extra_onsets: Vec::new(),
                })
                .collect(),
        }
    }

    /// The UTC offset in seconds in force at `local` wall-clock time.
    pub fn offset_at_local(&self, local: PrimitiveDateTime) -> i32 {
        let mut best: Option<(PrimitiveDateTime, i32)> = None;
        for o in &self.observances {
            for onset in self.onsets_near(o, local.year()) {
                if onset <= local && best.is_none_or(|(b, _)| onset > b) {
                    best = Some((onset, o.offset_to));
                }
            }
        }
        if let Some((_, offset)) = best {
            return offset;
        }
        // Before every onset: the offset the earliest observance moved away from.
        self.observances
            .iter()
            .min_by_key(|o| o.onset)
            .map_or(0, |o| o.offset_from)
    }

    fn onsets_near(&self, o: &Observance, year: i32) -> Vec<PrimitiveDateTime> {
        let mut out = vec![o.onset];
        out.extend(o.extra_onsets.iter().copied());
        if let Some(rule) = &o.rule {
            for y in (year - YEAR_SPAN)..=(year + YEAR_SPAN) {
                if y < o.onset.year() {
                    continue;
                }
                let Some(date) = rule_date(rule, y) else {
                    continue;
                };
                let at = PrimitiveDateTime::new(date, o.onset.time());
                if at >= o.onset && rule.until.is_none_or(|u| at <= u) {
                    out.push(at);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(text: &str) -> PrimitiveDateTime {
        parse_datetime(text).unwrap().0
    }

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    fn new_york() -> Zone {
        parse_zone(&lines(
            "TZID:America/New_York\nBEGIN:DAYLIGHT\nTZOFFSETFROM:-0500\nTZOFFSETTO:-0400\nDTSTART:19700308T020000\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\nEND:DAYLIGHT\nBEGIN:STANDARD\nTZOFFSETFROM:-0400\nTZOFFSETTO:-0500\nDTSTART:19701101T020000\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\nEND:STANDARD",
        ))
        .unwrap()
        .1
    }

    #[test]
    fn follows_dst_across_years() {
        let z = new_york();
        assert_eq!(z.offset_at_local(dt("20260115T090000")), -5 * 3600);
        assert_eq!(z.offset_at_local(dt("20260715T090000")), -4 * 3600);
        // 2026: DST starts Sunday 8 March 02:00 and ends Sunday 1 November 02:00.
        assert_eq!(z.offset_at_local(dt("20260307T230000")), -5 * 3600);
        assert_eq!(z.offset_at_local(dt("20260308T030000")), -4 * 3600);
        assert_eq!(z.offset_at_local(dt("20261031T230000")), -4 * 3600);
        assert_eq!(z.offset_at_local(dt("20261101T030000")), -5 * 3600);
        assert_eq!(z.offset_at_local(dt("20310701T120000")), -4 * 3600);
    }

    #[test]
    fn the_rules_of_the_events_own_year_decide_not_the_current_year() {
        let z = new_york();
        // Last year (2025): DST began Sunday 9 March and ended Sunday 2 November.
        assert_eq!(z.offset_at_local(dt("20250308T230000")), -5 * 3600);
        assert_eq!(z.offset_at_local(dt("20250309T030000")), -4 * 3600);
        assert_eq!(z.offset_at_local(dt("20251101T230000")), -4 * 3600);
        assert_eq!(z.offset_at_local(dt("20251102T030000")), -5 * 3600);
        // Next year (2027): DST begins Sunday 14 March and ends Sunday 7 November.
        assert_eq!(z.offset_at_local(dt("20270313T230000")), -5 * 3600);
        assert_eq!(z.offset_at_local(dt("20270314T030000")), -4 * 3600);
        assert_eq!(z.offset_at_local(dt("20271106T230000")), -4 * 3600);
        assert_eq!(z.offset_at_local(dt("20271107T030000")), -5 * 3600);
        // The turn of the year sits in standard time and is not confused by the neighbouring years' onsets.
        assert_eq!(z.offset_at_local(dt("20271231T235900")), -5 * 3600);
        assert_eq!(z.offset_at_local(dt("20280101T000100")), -5 * 3600);
    }

    #[test]
    fn a_zone_without_dst_is_fixed() {
        let (id, z) = parse_zone(&lines(
            "TZID:Turkey Standard Time\nBEGIN:STANDARD\nTZOFFSETFROM:+0300\nTZOFFSETTO:+0300\nDTSTART:16010101T000000\nEND:STANDARD",
        ))
        .unwrap();
        assert_eq!(id, "Turkey Standard Time");
        assert_eq!(z.offset_at_local(dt("20260701T120000")), 3 * 3600);
        assert_eq!(z.offset_at_local(dt("19990701T120000")), 3 * 3600);
    }

    #[test]
    fn last_sunday_rules_and_garbage_are_handled() {
        let z = parse_zone(&lines(
            "TZID:Europe/Berlin\nBEGIN:DAYLIGHT\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nDTSTART:19700329T020000\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\nEND:DAYLIGHT\nBEGIN:STANDARD\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nDTSTART:19701025T030000\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\nEND:STANDARD",
        ))
        .unwrap()
        .1;
        assert_eq!(z.offset_at_local(dt("20260328T120000")), 3600);
        assert_eq!(z.offset_at_local(dt("20260329T120000")), 7200);
        assert_eq!(z.offset_at_local(dt("20261025T120000")), 3600);
        assert!(parse_zone(&lines(
            "TZID:Broken\nBEGIN:STANDARD\nTZOFFSETTO:nope\nEND:STANDARD"
        ))
        .is_none());
        assert!(parse_zone(&lines("BEGIN:STANDARD\nEND:STANDARD")).is_none());
    }
}
