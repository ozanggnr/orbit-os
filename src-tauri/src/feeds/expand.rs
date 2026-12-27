//! Turns a parsed feed into concrete, dated events inside the window (UI-7a, ADR-0036).
//!
//! Recurring events are expanded with their `EXDATE`s and `RECURRENCE-ID` overrides applied, cancelled
//! events are dropped, zones come from the feed's own `VTIMEZONE` blocks, and only one allowlisted meeting
//! link per event is kept. The output is plain data that is cached and later mapped like Google events.

use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::{Date, Duration, OffsetDateTime, PrimitiveDateTime, Time};

use super::ics::{IcsCalendar, IcsEvent, When};
use super::rrule::{expand, parse_rrule, MAX_OCCURRENCES};
use super::zones::{Resolver, ZoneSource};
use crate::google::mapping::{RawConferenceData, RawEntryPoint, RawEvent, RawEventTime};
use crate::providers::ctx::{validate_allowlisted_https_url, MEETING_LINK_HOSTS};

pub const DAYS_BACK: i64 = 30;
pub const DAYS_AHEAD: i64 = 400;
pub const MAX_EVENTS_PER_FEED: usize = MAX_OCCURRENCES;
const DEFAULT_ALL_DAY_DAYS: i64 = 1;
const SLACK_DAYS: i64 = 2;
const MAX_STORED_TEXT_CHARS: usize = 240;

/// One dated event of a feed. Holds no feed URL.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedEvent {
    pub uid: String,
    pub title: Option<String>,
    pub location: Option<String>,
    pub all_day: bool,
    /// `YYYY-MM-DD` for all-day events.
    pub date: Option<String>,
    /// First day an all-day event no longer covers (exclusive, as iCalendar writes it). `None` means one day.
    #[serde(default)]
    pub end_date: Option<String>,
    /// The feed named a zone that could not be resolved; the time is a guess in the viewer's zone.
    #[serde(default)]
    pub zone_unknown: bool,
    pub starts_at: i64,
    pub ends_at: Option<i64>,
    /// An already allowlisted https meeting link.
    pub link: Option<String>,
}

impl FeedEvent {
    /// Key shared with Google events so one event seen through both sources shows once.
    pub fn dedupe_key(&self) -> String {
        dedupe_key(
            &self.uid,
            self.all_day,
            self.date.as_deref(),
            self.starts_at,
        )
    }

    pub fn to_raw(&self) -> RawEvent {
        let (start, end) = if self.all_day {
            (
                RawEventTime {
                    date: self.date.clone(),
                    date_time: None,
                },
                self.end_date.clone().map(|d| RawEventTime {
                    date: Some(d),
                    date_time: None,
                }),
            )
        } else {
            (
                RawEventTime {
                    date: None,
                    date_time: rfc3339(self.starts_at),
                },
                self.ends_at.map(|e| RawEventTime {
                    date: None,
                    date_time: rfc3339(e),
                }),
            )
        };
        RawEvent {
            id: Some(format!("{}-{}", self.uid, self.starts_at)),
            status: None,
            summary: self.title.clone(),
            location: self.location.clone(),
            html_link: None,
            hangout_link: None,
            conference_data: self.link.as_ref().map(|uri| RawConferenceData {
                entry_points: vec![RawEntryPoint {
                    entry_point_type: Some("video".to_owned()),
                    uri: Some(uri.clone()),
                }],
            }),
            start: Some(start),
            end,
            attendees: Vec::new(),
            i_cal_uid: Some(self.uid.clone()),
            zone_unknown: self.zone_unknown,
        }
    }
}

pub fn dedupe_key(uid: &str, all_day: bool, date: Option<&str>, starts_at_ms: i64) -> String {
    if all_day {
        format!("{uid}|{}", date.unwrap_or_default())
    } else {
        format!("{uid}|{starts_at_ms}")
    }
}

fn rfc3339(ms: i64) -> Option<String> {
    OffsetDateTime::from_unix_timestamp(ms.div_euclid(1_000))
        .ok()?
        .format(&Rfc3339)
        .ok()
}

struct Ctx<'a> {
    zones: Resolver<'a>,
}

impl Ctx<'_> {
    /// Epoch ms of a feed time. A floating time and an all-day date are the viewer's local time; a zone that
    /// cannot be resolved is read as the viewer's zone too, and the event is flagged (see `is_unresolved`).
    fn ms(&self, when: &When) -> i64 {
        let (naive, offset_secs) = match when {
            When::Date(d) => {
                let midnight = PrimitiveDateTime::new(*d, Time::MIDNIGHT);
                (midnight, self.zones.local_offset(midnight))
            }
            When::Floating(n) => (*n, self.zones.local_offset(*n)),
            When::Utc(n) => (*n, 0),
            When::Zoned(id, n) => (
                *n,
                self.zones
                    .zone_offset(id, *n)
                    .unwrap_or_else(|| self.zones.local_offset(*n)),
            ),
        };
        naive.assume_utc().unix_timestamp() * 1_000 - i64::from(offset_secs) * 1_000
    }

    /// True when the time names a zone that neither the feed nor the system could resolve.
    fn is_unresolved(&self, when: &When) -> bool {
        matches!(when, When::Zoned(id, n) if self.zones.zone_offset(id, *n).is_none())
    }

    fn naive(when: &When) -> PrimitiveDateTime {
        match when {
            When::Date(d) => PrimitiveDateTime::new(*d, Time::MIDNIGHT),
            When::Floating(n) | When::Utc(n) | When::Zoned(_, n) => *n,
        }
    }

    /// The same kind of time at another wall-clock value.
    fn rebuilt(when: &When, naive: PrimitiveDateTime) -> When {
        match when {
            When::Date(_) => When::Date(naive.date()),
            When::Floating(_) => When::Floating(naive),
            When::Utc(_) => When::Utc(naive),
            When::Zoned(id, _) => When::Zoned(id.clone(), naive),
        }
    }
}

fn is_all_day(when: &When) -> bool {
    matches!(when, When::Date(_))
}

fn first_allowed_link(links: &[String]) -> Option<String> {
    links.iter().find_map(|l| {
        validate_allowlisted_https_url(l, &MEETING_LINK_HOSTS)
            .ok()
            .map(String::from)
    })
}

/// Keeps a stored text short; the display caps are lower still.
fn clip(text: &str) -> String {
    text.chars().take(MAX_STORED_TEXT_CHARS).collect()
}

fn date_string(date: Date) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

/// How long one instance lasts, in ms (all-day: whole days).
fn span_ms(ctx: &Ctx<'_>, e: &IcsEvent, start: &When) -> Option<i64> {
    if let Some(end) = &e.end {
        let span = ctx.ms(end) - ctx.ms(start);
        return (span >= 0).then_some(span);
    }
    if let Some(d) = e.duration {
        return Some(d.whole_milliseconds().try_into().ok()?).filter(|v: &i64| *v >= 0);
    }
    is_all_day(start).then_some(DEFAULT_ALL_DAY_DAYS * 86_400_000)
}

fn make_event(ctx: &Ctx<'_>, e: &IcsEvent, start: &When, span: Option<i64>) -> FeedEvent {
    let starts_at = ctx.ms(start);
    let all_day = is_all_day(start);
    FeedEvent {
        uid: e.uid.clone(),
        title: e.summary.as_deref().map(clip),
        location: e.location.as_deref().map(clip),
        all_day,
        date: match start {
            When::Date(d) => Some(date_string(*d)),
            _ => None,
        },
        end_date: match start {
            When::Date(d) => all_day_end(e, *d),
            _ => None,
        },
        zone_unknown: ctx.is_unresolved(start),
        starts_at,
        ends_at: if all_day {
            None
        } else {
            span.map(|s| starts_at + s)
        },
        link: first_allowed_link(&e.links),
    }
}

/// Longest all-day span kept; a feed that says ten years is read as a year.
const MAX_ALL_DAY_DAYS: i64 = 366;

/// How many days an all-day event covers: from its DTEND (exclusive) or DURATION, at least one.
fn all_day_days(e: &IcsEvent) -> i64 {
    let days = match (&e.start, &e.end, e.duration) {
        (Some(When::Date(s)), Some(When::Date(en)), _) => (*en - *s).whole_days(),
        (Some(When::Date(_)), None, Some(d)) => d.whole_days(),
        _ => 1,
    };
    days.clamp(1, MAX_ALL_DAY_DAYS)
}

/// The exclusive end date of an all-day instance starting on `start`; `None` for a one-day event.
fn all_day_end(e: &IcsEvent, start: Date) -> Option<String> {
    let days = all_day_days(e);
    if days <= 1 {
        return None;
    }
    start.checked_add(Duration::days(days)).map(date_string)
}

fn in_window(ev: &FeedEvent, from_ms: i64, to_ms: i64) -> bool {
    let end = match (ev.ends_at, ev.all_day) {
        (Some(e), _) => e,
        (None, true) => {
            let days = ev.end_date.as_deref().map_or(1, |_| MAX_ALL_DAY_DAYS);
            ev.starts_at + days * 86_400_000
        }
        (None, false) => ev.starts_at,
    };
    ev.starts_at <= to_ms && end >= from_ms
}

/// Expands every event of `cal` that touches the window around `now_ms`. Sorted by start; capped.
/// Series expanded per feed. Real calendars hold far fewer; a hostile one must not buy minutes of CPU.
const MAX_RECURRING_SERIES: usize = 1_000;

pub fn expand_calendar(cal: &IcsCalendar, now_ms: i64, zones: &dyn ZoneSource) -> Vec<FeedEvent> {
    let ctx = Ctx {
        zones: Resolver::new(cal, zones),
    };
    let from_ms = now_ms - DAYS_BACK * 86_400_000;
    let to_ms = now_ms + DAYS_AHEAD * 86_400_000;
    let mut out: Vec<FeedEvent> = Vec::new();
    let mut used_overrides = vec![false; cal.events.len()];

    // One pass instead of one scan per event: a hostile feed must not turn this into n squared.
    let mut overrides_by_uid: std::collections::HashMap<&str, Vec<(usize, &IcsEvent)>> =
        std::collections::HashMap::new();
    for (i, e) in cal.events.iter().enumerate() {
        if e.recurrence_id.is_some() {
            overrides_by_uid
                .entry(e.uid.as_str())
                .or_default()
                .push((i, e));
        }
    }
    let mut recurring_expanded = 0usize;
    for master in cal.events.iter().filter(|e| e.recurrence_id.is_none()) {
        let Some(start) = master.start.as_ref() else {
            continue;
        };
        let span = span_ms(&ctx, master, start);
        let overrides: Vec<(usize, &IcsEvent)> = overrides_by_uid
            .get(master.uid.as_str())
            .cloned()
            .unwrap_or_default();
        let exdates: Vec<i64> = master.exdates.iter().map(|d| ctx.ms(d)).collect();

        let mut starts: Vec<When> = vec![start.clone()];
        recurring_expanded += usize::from(master.rrule.is_some());
        let rule = master
            .rrule
            .as_deref()
            .filter(|_| recurring_expanded <= MAX_RECURRING_SERIES)
            .and_then(parse_rrule);
        if let Some(rule) = rule {
            let slack = Duration::days(SLACK_DAYS);
            let base = Ctx::naive(start);
            let win_from = naive_from_ms(from_ms) - slack;
            let win_to = naive_from_ms(to_ms) + slack;
            let mut rule = rule;
            // UNTIL given in UTC is compared on the same wall clock as the instances.
            if let (Some(until), When::Zoned(id, _)) = (rule.until, start) {
                if let Some(offset) = ctx.zones.zone_offset(id, until) {
                    rule.until = Some(
                        until
                            .checked_add(Duration::seconds(i64::from(offset)))
                            .unwrap_or(until),
                    );
                }
            }
            starts = expand(&rule, base, win_from, win_to)
                .into_iter()
                .map(|n| Ctx::rebuilt(start, n))
                .collect();
        }
        starts.extend(master.rdates.iter().cloned());

        if !master.cancelled {
            for s in &starts {
                let ms = ctx.ms(s);
                if exdates.contains(&ms) {
                    continue;
                }
                if let Some((idx, over)) = overrides
                    .iter()
                    .find(|(_, o)| o.recurrence_id.as_ref().is_some_and(|r| ctx.ms(r) == ms))
                {
                    used_overrides[*idx] = true;
                    if over.cancelled {
                        continue;
                    }
                    if let Some(os) = over.start.as_ref() {
                        let ev = make_event(&ctx, over, os, span_ms(&ctx, over, os).or(span));
                        if in_window(&ev, from_ms, to_ms) {
                            out.push(ev);
                        }
                    }
                    continue;
                }
                let ev = make_event(&ctx, master, s, span);
                if in_window(&ev, from_ms, to_ms) {
                    out.push(ev);
                }
            }
        } else {
            for (idx, _) in &overrides {
                used_overrides[*idx] = true;
            }
        }
        if out.len() >= MAX_EVENTS_PER_FEED * 2 {
            break;
        }
    }

    // Overrides whose series is missing or whose original slot fell outside the expansion.
    for (idx, over) in cal.events.iter().enumerate() {
        if over.recurrence_id.is_none() || used_overrides[idx] || over.cancelled {
            continue;
        }
        if let Some(os) = over.start.as_ref() {
            let ev = make_event(&ctx, over, os, span_ms(&ctx, over, os));
            if in_window(&ev, from_ms, to_ms)
                && !out.iter().any(|o| o.dedupe_key() == ev.dedupe_key())
            {
                out.push(ev);
            }
        }
    }

    out.sort_by(|a, b| {
        a.starts_at
            .cmp(&b.starts_at)
            .then_with(|| a.uid.cmp(&b.uid))
    });
    out.truncate(MAX_EVENTS_PER_FEED);
    out
}

fn naive_from_ms(ms: i64) -> PrimitiveDateTime {
    let dt = OffsetDateTime::from_unix_timestamp(ms.div_euclid(1_000))
        .unwrap_or(OffsetDateTime::UNIX_EPOCH);
    PrimitiveDateTime::new(dt.date(), dt.time())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feeds::ics::parse_calendar;
    use crate::feeds::tz::Zone;
    use crate::feeds::zones::{zone_from_windows, Changeover, NoZones};

    // 2026-03-02 12:00 UTC.
    const NOW: i64 = 1_772_452_800_000;

    /// A stand-in for the operating system: one local zone and a few named Windows zones.
    struct FakeZones {
        local: Option<Zone>,
        named: Vec<(&'static str, Zone)>,
    }

    impl ZoneSource for FakeZones {
        fn local(&self, _: i32) -> Option<Zone> {
            self.local.clone()
        }
        fn windows_zone(&self, name: &str, _: i32) -> Option<Zone> {
            self.named
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, z)| z.clone())
        }
    }

    fn fixed(seconds: i32) -> Zone {
        zone_from_windows(-(seconds / 60), 0, 0, None, None).unwrap()
    }

    fn berlin() -> Zone {
        zone_from_windows(
            -60,
            0,
            -60,
            Some(Changeover {
                month: 10,
                week: 5,
                weekday: 0,
                hour: 3,
                minute: 0,
            }),
            Some(Changeover {
                month: 3,
                week: 5,
                weekday: 0,
                hour: 2,
                minute: 0,
            }),
        )
        .unwrap()
    }

    fn run_with(body: &str, zones: &dyn ZoneSource) -> Vec<FeedEvent> {
        let text = format!("BEGIN:VCALENDAR\nVERSION:2.0\n{body}\nEND:VCALENDAR\n");
        expand_calendar(&parse_calendar(text.as_bytes()).unwrap(), NOW, zones)
    }

    fn run(body: &str) -> Vec<FeedEvent> {
        run_with(body, &NoZones)
    }

    fn day(ms: i64) -> String {
        rfc3339(ms).unwrap()[..16].to_owned()
    }

    #[test]
    fn hostile_input_never_panics_and_stays_cheap() {
        // Non-ASCII in BYDAY and in a link, UNTIL at the end of time with a zone offset.
        let _ = run("BEGIN:VEVENT\nUID:h1\nDTSTART:20260303T090000Z\nRRULE:FREQ=WEEKLY;BYDAY=a\u{e9}\nDESCRIPTION:abcdefg\u{20ac}xxxxx\nEND:VEVENT");
        let _ = run("BEGIN:VEVENT\nUID:h2\nDTSTART;TZID=X:20260303T090000\nRRULE:FREQ=DAILY;UNTIL=99991231T235959Z\nEND:VEVENT");
        // Thousands of series that ended long ago expand to nothing and return at once.
        let mut body = String::new();
        for i in 0..5_000 {
            body.push_str(&format!("BEGIN:VEVENT\nUID:old{i}\nDTSTART:00010101T000000Z\nRRULE:FREQ=DAILY;UNTIL=00010201T000000Z\nEND:VEVENT\n"));
        }
        let started = std::time::Instant::now();
        assert!(run(&body).is_empty());
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn a_plain_event_maps_times_and_keeps_only_an_allowlisted_link() {
        let got = run("BEGIN:VEVENT\nUID:p1\nSUMMARY:Sync\nDTSTART:20260303T090000Z\nDTEND:20260303T100000Z\nLOCATION:https://meet.google.com/abc-defg-hij https://evil.example.com/x\nEND:VEVENT");
        assert_eq!(got.len(), 1);
        assert_eq!(day(got[0].starts_at), "2026-03-03T09:00");
        assert_eq!(got[0].ends_at.map(day).as_deref(), Some("2026-03-03T10:00"));
        assert_eq!(
            got[0].link.as_deref(),
            Some("https://meet.google.com/abc-defg-hij")
        );
        let only_bad = run("BEGIN:VEVENT\nUID:p2\nDTSTART:20260303T090000Z\nLOCATION:https://evil.example.com/x\nEND:VEVENT");
        assert_eq!(only_bad[0].link, None);
    }

    #[test]
    fn weekly_series_with_exdate_and_a_moved_instance() {
        let got = run("BEGIN:VEVENT\nUID:w\nSUMMARY:Standup\nDTSTART:20260105T090000Z\nDTEND:20260105T093000Z\nRRULE:FREQ=WEEKLY;COUNT=20\nEXDATE:20260316T090000Z\nEND:VEVENT\nBEGIN:VEVENT\nUID:w\nSUMMARY:Standup (moved)\nRECURRENCE-ID:20260309T090000Z\nDTSTART:20260310T140000Z\nDTEND:20260310T143000Z\nEND:VEVENT");
        let days: Vec<String> = got.iter().map(|e| day(e.starts_at)).collect();
        // Weekly Mondays from 5 Jan: window opens 30 days before 2 Mar.
        assert!(days.contains(&"2026-03-02T09:00".to_owned()));
        assert!(!days.contains(&"2026-03-09T09:00".to_owned()), "moved away");
        assert!(days.contains(&"2026-03-10T14:00".to_owned()), "moved to");
        assert!(!days.contains(&"2026-03-16T09:00".to_owned()), "excluded");
        assert!(days.contains(&"2026-03-23T09:00".to_owned()));
        let moved = got
            .iter()
            .find(|e| day(e.starts_at) == "2026-03-10T14:00")
            .unwrap();
        assert_eq!(moved.title.as_deref(), Some("Standup (moved)"));
    }

    #[test]
    fn cancelled_events_and_cancelled_instances_are_skipped() {
        let got = run("BEGIN:VEVENT\nUID:c\nDTSTART:20260304T090000Z\nSTATUS:CANCELLED\nEND:VEVENT\nBEGIN:VEVENT\nUID:d\nDTSTART:20260302T090000Z\nRRULE:FREQ=DAILY;COUNT=3\nEND:VEVENT\nBEGIN:VEVENT\nUID:d\nRECURRENCE-ID:20260303T090000Z\nDTSTART:20260303T090000Z\nSTATUS:CANCELLED\nEND:VEVENT");
        let days: Vec<String> = got.iter().map(|e| day(e.starts_at)).collect();
        assert_eq!(days, ["2026-03-02T09:00", "2026-03-04T09:00"]);
    }

    #[test]
    fn all_day_events_keep_their_date() {
        let got = run("BEGIN:VEVENT\nUID:a\nSUMMARY:Holiday\nDTSTART;VALUE=DATE:20260310\nDTEND;VALUE=DATE:20260311\nEND:VEVENT");
        assert!(got[0].all_day);
        assert_eq!(got[0].date.as_deref(), Some("2026-03-10"));
        let raw = got[0].to_raw();
        assert_eq!(raw.start.unwrap().date.as_deref(), Some("2026-03-10"));
    }

    #[test]
    fn floating_time_is_the_viewers_local_time_and_follows_their_dst() {
        let local = FakeZones {
            local: Some(berlin()),
            named: Vec::new(),
        };
        let got = run_with(
            "BEGIN:VEVENT\nUID:f\nDTSTART:20260327T090000\nDTEND:20260327T100000\nRRULE:FREQ=DAILY;COUNT=4\nEND:VEVENT",
            &local,
        );
        let starts: Vec<String> = got.iter().map(|e| day(e.starts_at)).collect();
        // 09:00 on the wall clock every day; Berlin moves to summer time on Sunday 29 March.
        assert_eq!(
            starts,
            [
                "2026-03-27T08:00",
                "2026-03-28T08:00",
                "2026-03-29T07:00",
                "2026-03-30T07:00"
            ]
        );
        assert!(got.iter().all(|e| !e.zone_unknown));
        // With no system rules the time reads as UTC.
        let utc = run("BEGIN:VEVENT\nUID:u\nDTSTART:20260303T090000\nEND:VEVENT");
        assert_eq!(day(utc[0].starts_at), "2026-03-03T09:00");
    }

    #[test]
    fn an_unresolvable_tzid_is_flagged_and_shown_in_the_viewers_zone() {
        let local = FakeZones {
            local: Some(fixed(3 * 3600)),
            named: Vec::new(),
        };
        let got = run_with(
            "BEGIN:VEVENT\nUID:g\nDTSTART;TZID=Mars/Olympus:20260303T090000\nEND:VEVENT",
            &local,
        );
        assert_eq!(day(got[0].starts_at), "2026-03-03T06:00");
        assert!(got[0].zone_unknown);
        assert!(got[0].to_raw().zone_unknown);
    }

    #[test]
    fn windows_zone_names_resolve_with_and_without_a_vtimezone() {
        let source = FakeZones {
            local: Some(fixed(0)),
            named: vec![
                ("W. Europe Standard Time", berlin()),
                ("Turkey Standard Time", fixed(3 * 3600)),
            ],
        };
        // Outlook-style: the feed names a Windows zone and defines it.
        let defined = run_with(
            "BEGIN:VTIMEZONE\nTZID:W. Europe Standard Time\nBEGIN:STANDARD\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nDTSTART:16011028T030000\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\nEND:STANDARD\nBEGIN:DAYLIGHT\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nDTSTART:16010325T020000\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3\nEND:DAYLIGHT\nEND:VTIMEZONE\nBEGIN:VEVENT\nUID:o1\nDTSTART;TZID=W. Europe Standard Time:20260702T090000\nEND:VEVENT",
            &NoZones,
        );
        assert_eq!(day(defined[0].starts_at), "2026-07-02T07:00");
        assert!(!defined[0].zone_unknown);
        // Not defined: the system knows the Windows name.
        let named = run_with(
            "BEGIN:VEVENT\nUID:o2\nDTSTART;TZID=W. Europe Standard Time:20260702T090000\nEND:VEVENT\nBEGIN:VEVENT\nUID:o3\nDTSTART;TZID=Turkey Standard Time:20260702T090000\nEND:VEVENT\nBEGIN:VEVENT\nUID:o4\nDTSTART;TZID=Europe/Berlin:20260215T090000\nEND:VEVENT",
            &source,
        );
        let by_uid = |u: &str| named.iter().find(|e| e.uid == u).unwrap();
        assert_eq!(day(by_uid("o2").starts_at), "2026-07-02T07:00");
        assert_eq!(day(by_uid("o3").starts_at), "2026-07-02T06:00");
        // An IANA name goes through the table to the Windows name.
        assert_eq!(day(by_uid("o4").starts_at), "2026-02-15T08:00");
        assert!(named.iter().all(|e| !e.zone_unknown));
        // The feed's own definition beats the system.
        let both = run_with(
            "BEGIN:VTIMEZONE\nTZID:Turkey Standard Time\nBEGIN:STANDARD\nTZOFFSETFROM:+0000\nTZOFFSETTO:+0000\nDTSTART:16010101T000000\nEND:STANDARD\nEND:VTIMEZONE\nBEGIN:VEVENT\nUID:o5\nDTSTART;TZID=Turkey Standard Time:20260702T090000\nEND:VEVENT",
            &source,
        );
        assert_eq!(day(both[0].starts_at), "2026-07-02T09:00");
    }

    #[test]
    fn an_event_next_year_across_a_clock_change_uses_that_years_dates() {
        let source = FakeZones {
            local: Some(berlin()),
            named: vec![],
        };
        // 2027: Europe moves its clocks on Sunday 28 March at 02:00 (01:00 UTC). A floating time before the
        // change is UTC+1 and after it UTC+2; the same wall time a day apart differs by two hours in UTC.
        let got = run_with(
            "BEGIN:VEVENT\nUID:a\nDTSTART:20270327T120000\nEND:VEVENT\nBEGIN:VEVENT\nUID:b\nDTSTART:20270329T120000\nEND:VEVENT\nBEGIN:VTIMEZONE\nTZID:Europe/Berlin\nBEGIN:DAYLIGHT\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nDTSTART:19700329T020000\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\nEND:DAYLIGHT\nBEGIN:STANDARD\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nDTSTART:19701025T030000\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\nEND:STANDARD\nEND:VTIMEZONE\nBEGIN:VEVENT\nUID:c\nDTSTART;TZID=Europe/Berlin:20270327T120000\nEND:VEVENT\nBEGIN:VEVENT\nUID:d\nDTSTART;TZID=Europe/Berlin:20270329T120000\nEND:VEVENT",
            &source,
        );
        let find = |u: &str| got.iter().find(|e| e.uid == u).unwrap();
        assert_eq!(day(find("a").starts_at), "2027-03-27T11:00");
        assert_eq!(day(find("b").starts_at), "2027-03-29T10:00");
        assert_eq!(day(find("c").starts_at), "2027-03-27T11:00");
        assert_eq!(day(find("d").starts_at), "2027-03-29T10:00");
    }

    #[test]
    fn multi_day_all_day_events_carry_an_exclusive_end_date() {
        let got = run("BEGIN:VEVENT\nUID:trip\nSUMMARY:Trip\nDTSTART;VALUE=DATE:20260326\nDTEND;VALUE=DATE:20260401\nEND:VEVENT\nBEGIN:VEVENT\nUID:one\nDTSTART;VALUE=DATE:20260310\nDTEND;VALUE=DATE:20260311\nEND:VEVENT\nBEGIN:VEVENT\nUID:dur\nDTSTART;VALUE=DATE:20260320\nDURATION:P3D\nEND:VEVENT");
        let find = |u: &str| got.iter().find(|e| e.uid == u).unwrap();
        // 26 March to 31 March inclusive: across the European and the US clock changes of March.
        assert_eq!(find("trip").date.as_deref(), Some("2026-03-26"));
        assert_eq!(find("trip").end_date.as_deref(), Some("2026-04-01"));
        assert_eq!(find("one").end_date, None);
        assert_eq!(find("dur").end_date.as_deref(), Some("2026-03-23"));
        let raw = find("trip").to_raw();
        assert_eq!(raw.end.unwrap().date.as_deref(), Some("2026-04-01"));
        // A series keeps the length on every instance.
        let weekly = run("BEGIN:VEVENT\nUID:w\nDTSTART;VALUE=DATE:20260302\nDTEND;VALUE=DATE:20260304\nRRULE:FREQ=WEEKLY;COUNT=3\nEND:VEVENT");
        let ends: Vec<_> = weekly.iter().map(|e| e.end_date.clone().unwrap()).collect();
        assert_eq!(ends, ["2026-03-04", "2026-03-11", "2026-03-18"]);
    }

    #[test]
    fn a_timed_event_across_a_dst_change_keeps_its_real_length() {
        let local = FakeZones {
            local: Some(berlin()),
            named: Vec::new(),
        };
        let got = run_with(
            "BEGIN:VEVENT\nUID:night\nDTSTART:20260328T230000\nDTEND:20260329T040000\nEND:VEVENT",
            &local,
        );
        // 23:00 CET to 04:00 CEST is four real hours: the clock jumps from 02:00 to 03:00.
        assert_eq!(got[0].ends_at.unwrap() - got[0].starts_at, 4 * 3_600_000);
    }

    #[test]
    fn a_tzid_series_keeps_its_wall_clock_across_dst() {
        let body = "BEGIN:VTIMEZONE\nTZID:America/New_York\nBEGIN:DAYLIGHT\nTZOFFSETFROM:-0500\nTZOFFSETTO:-0400\nDTSTART:19700308T020000\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\nEND:DAYLIGHT\nBEGIN:STANDARD\nTZOFFSETFROM:-0400\nTZOFFSETTO:-0500\nDTSTART:19701101T020000\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\nEND:STANDARD\nEND:VTIMEZONE\nBEGIN:VEVENT\nUID:ny\nDTSTART;TZID=America/New_York:20260302T090000\nDTEND;TZID=America/New_York:20260302T100000\nRRULE:FREQ=WEEKLY;COUNT=3\nEND:VEVENT";
        let got = run(body);
        let days: Vec<String> = got.iter().map(|e| day(e.starts_at)).collect();
        // 2 Mar is EST (UTC-5); 9 and 16 Mar are EDT (UTC-4) because DST began on 8 Mar.
        assert_eq!(
            days,
            ["2026-03-02T14:00", "2026-03-09T13:00", "2026-03-16T13:00"]
        );
    }

    #[test]
    fn events_outside_the_window_and_endless_series_are_bounded() {
        let got = run("BEGIN:VEVENT\nUID:old\nDTSTART:20200101T090000Z\nEND:VEVENT\nBEGIN:VEVENT\nUID:far\nDTSTART:20300101T090000Z\nEND:VEVENT\nBEGIN:VEVENT\nUID:e\nDTSTART:20200101T090000Z\nRRULE:FREQ=DAILY\nEND:VEVENT");
        assert!(got.iter().all(|e| e.uid == "e"));
        let first = got.first().unwrap().starts_at;
        let last = got.last().unwrap().starts_at;
        assert!(first >= NOW - 31 * 86_400_000 && last <= NOW + 402 * 86_400_000);
        assert!(got.len() <= MAX_EVENTS_PER_FEED);
    }

    #[test]
    fn a_huge_feed_is_capped() {
        let mut body = String::new();
        for i in 0..6_000 {
            body.push_str(&format!(
                "BEGIN:VEVENT\nUID:u{i}\nDTSTART:20260305T090000Z\nEND:VEVENT\n"
            ));
        }
        let got = run(&body);
        assert_eq!(got.len(), MAX_EVENTS_PER_FEED);
    }
}
