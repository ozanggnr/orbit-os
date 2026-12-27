//! iCalendar (RFC 5545) reader for calendar feeds (UI-7a, ADR-0036).
//!
//! Reads only what the app shows: `VEVENT` summary, location, start/end/duration, status, recurrence
//! (`RRULE`, `RDATE`, `EXDATE`, `RECURRENCE-ID`), conferencing links, and `VTIMEZONE` rules. Everything else is
//! skipped. The parser never fails on one bad event; it drops that event and goes on. Hard limits keep a
//! hostile 5 MB file from costing much: line length, nesting depth, events and properties per event.

use time::{Date, Duration, Month, PrimitiveDateTime, Time};

use super::tz::{parse_zone, Zone};

pub const MAX_LINE_BYTES: usize = 16 * 1024;
const MAX_DEPTH: usize = 4;
const MAX_VEVENTS_READ: usize = 30_000;
const MAX_PROPS_PER_COMPONENT: usize = 200;
const MAX_ZONES: usize = 40;
const MAX_ZONE_LINES: usize = 400;
const MAX_TEXT_CHARS: usize = 4_096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IcsError {
    /// No `BEGIN:VCALENDAR` was found.
    NotCalendar,
}

/// A point in time as the feed wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum When {
    Date(Date),
    /// No zone: the viewer's local time.
    Floating(PrimitiveDateTime),
    Utc(PrimitiveDateTime),
    Zoned(String, PrimitiveDateTime),
}

#[derive(Debug, Clone, Default)]
pub struct Prop {
    pub name: String,
    pub params: Vec<(String, String)>,
    pub value: String,
}

impl Prop {
    pub fn param(&self, key: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, Default)]
pub struct IcsEvent {
    pub uid: String,
    pub recurrence_id: Option<When>,
    pub summary: Option<String>,
    pub location: Option<String>,
    pub cancelled: bool,
    pub start: Option<When>,
    pub end: Option<When>,
    pub duration: Option<Duration>,
    pub rrule: Option<String>,
    pub rdates: Vec<When>,
    pub exdates: Vec<When>,
    /// Candidate meeting links in priority order. The caller applies the https host allowlist.
    pub links: Vec<String>,
}

#[derive(Debug, Default)]
pub struct IcsCalendar {
    pub events: Vec<IcsEvent>,
    pub zones: Vec<(String, Zone)>,
}

impl IcsCalendar {
    pub fn zone(&self, tzid: &str) -> Option<&Zone> {
        self.zones.iter().find(|(id, _)| id == tzid).map(|(_, z)| z)
    }
}

/// Unfolds lines (a CRLF or LF followed by a space or tab continues the line).
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = line.strip_prefix([' ', '\t']) {
            if let Some(last) = lines.last_mut() {
                if last.len() + rest.len() <= MAX_LINE_BYTES {
                    last.push_str(rest);
                }
                continue;
            }
        }
        lines.push(line.to_owned());
    }
    lines
}

/// Splits `NAME;P=V;P2="v;2":value`. Returns `None` for a line without a value separator.
pub fn parse_line(line: &str) -> Option<Prop> {
    if line.len() > MAX_LINE_BYTES {
        return None;
    }
    let mut in_quotes = false;
    let mut split_at = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                split_at = Some(i);
                break;
            }
            _ => {}
        }
    }
    let at = split_at?;
    let (head, value) = (&line[..at], &line[at + 1..]);
    let mut parts = split_unquoted(head, ';').into_iter();
    let name = parts.next()?.trim().to_ascii_uppercase();
    if name.is_empty() {
        return None;
    }
    let params = parts
        .filter_map(|p| {
            let (k, v) = p.split_once('=')?;
            Some((
                k.trim().to_ascii_uppercase(),
                v.trim().trim_matches('"').to_owned(),
            ))
        })
        .collect();
    Some(Prop {
        name,
        params,
        value: value.to_owned(),
    })
}

fn split_unquoted(text: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_quotes = false;
    for (i, c) in text.char_indices() {
        if c == '"' {
            in_quotes = !in_quotes;
        } else if c == sep && !in_quotes {
            out.push(&text[start..i]);
            start = i + c.len_utf8();
        }
    }
    out.push(&text[start..]);
    out
}

/// Undoes TEXT escaping and caps the length.
pub fn unescape_text(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if out.chars().count() >= MAX_TEXT_CHARS {
            break;
        }
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

pub fn parse_date(text: &str) -> Option<Date> {
    let t = text.trim();
    if t.len() < 8 || !t.is_char_boundary(8) {
        return None;
    }
    let year: i32 = t.get(0..4)?.parse().ok()?;
    let month: u8 = t.get(4..6)?.parse().ok()?;
    let day: u8 = t.get(6..8)?.parse().ok()?;
    Date::from_calendar_date(year, Month::try_from(month).ok()?, day).ok()
}

/// `YYYYMMDDTHHMMSS[Z]`. Returns the local value and whether it ended in `Z`.
pub fn parse_datetime(text: &str) -> Option<(PrimitiveDateTime, bool)> {
    let t = text.trim();
    let utc = t.ends_with(['Z', 'z']);
    let body = t.trim_end_matches(['Z', 'z']);
    let (d, tm) = body.split_once(['T', 't'])?;
    let date = parse_date(d)?;
    if tm.len() < 4 || !tm.is_ascii() {
        return None;
    }
    let hour: u8 = tm.get(0..2)?.parse().ok()?;
    let minute: u8 = tm.get(2..4)?.parse().ok()?;
    let second: u8 = tm.get(4..6).map_or(Some(0), |s| s.parse().ok())?;
    // A leap second becomes :59.
    let time = Time::from_hms(hour, minute, second.min(59)).ok()?;
    Some((PrimitiveDateTime::new(date, time), utc))
}

pub fn parse_when(prop: &Prop) -> Option<When> {
    let is_date = prop
        .param("VALUE")
        .is_some_and(|v| v.eq_ignore_ascii_case("DATE"))
        || (prop.value.trim().len() == 8 && !prop.value.contains('T'));
    if is_date {
        return parse_date(&prop.value).map(When::Date);
    }
    let (dt, utc) = parse_datetime(&prop.value)?;
    if utc {
        return Some(When::Utc(dt));
    }
    match prop.param("TZID") {
        Some(tzid) if !tzid.is_empty() => Some(When::Zoned(tzid.to_owned(), dt)),
        _ => Some(When::Floating(dt)),
    }
}

/// `P1W`, `P1DT2H30M`, `-PT15M`, `PT1H`.
pub fn parse_duration(text: &str) -> Option<Duration> {
    let t = text.trim();
    let (negative, t) = match t.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let t = t.strip_prefix('P')?;
    let mut total = Duration::ZERO;
    let mut number = String::new();
    let mut in_time = false;
    for c in t.chars() {
        match c {
            'T' => in_time = true,
            '0'..='9' => number.push(c),
            unit => {
                let n: i64 = number.parse().ok()?;
                number.clear();
                total += match (unit, in_time) {
                    ('W', false) => Duration::weeks(n),
                    ('D', false) => Duration::days(n),
                    ('H', true) => Duration::hours(n),
                    ('M', true) => Duration::minutes(n),
                    ('S', true) => Duration::seconds(n),
                    _ => return None,
                };
            }
        }
    }
    if !number.is_empty() {
        return None;
    }
    Some(if negative { -total } else { total })
}

/// Reads `https://` tokens from free text, trimming trailing punctuation.
pub fn links_in(text: &str, out: &mut Vec<String>) {
    for token in text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '(' | ')'))
    {
        if out.len() >= 8 {
            return;
        }
        if token.len() >= 12
            && token
                .get(..8)
                .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
        {
            let cleaned = token.trim_end_matches(['.', ',', ';', ':', '!', '?']);
            if !out.iter().any(|l| l == cleaned) {
                out.push(cleaned.to_owned());
            }
        }
    }
}

fn event_from_props(props: &[Prop]) -> Option<IcsEvent> {
    let mut e = IcsEvent::default();
    let mut description = String::new();
    for p in props {
        match p.name.as_str() {
            "UID" => e.uid = unescape_text(&p.value).chars().take(256).collect(),
            "SUMMARY" => e.summary = Some(unescape_text(&p.value)),
            "LOCATION" => e.location = Some(unescape_text(&p.value)),
            "DESCRIPTION" => description = unescape_text(&p.value),
            "STATUS" => e.cancelled = p.value.trim().eq_ignore_ascii_case("CANCELLED"),
            "DTSTART" => e.start = parse_when(p),
            "DTEND" => e.end = parse_when(p),
            "DURATION" => e.duration = parse_duration(&p.value),
            "RRULE" => e.rrule = Some(p.value.clone()),
            "RECURRENCE-ID" => e.recurrence_id = parse_when(p),
            "RDATE" => e.rdates.extend(p.value.split(',').filter_map(|v| {
                parse_when(&Prop {
                    value: v.to_owned(),
                    ..p.clone()
                })
            })),
            "EXDATE" => e.exdates.extend(p.value.split(',').filter_map(|v| {
                parse_when(&Prop {
                    value: v.to_owned(),
                    ..p.clone()
                })
            })),
            "URL" | "X-GOOGLE-CONFERENCE" | "X-MICROSOFT-SKYPETEAMSMEETINGURL" | "CONFERENCE" => {
                links_in(p.value.trim(), &mut e.links)
            }
            _ => {}
        }
    }
    if let Some(location) = e.location.clone() {
        links_in(&location, &mut e.links);
    }
    links_in(&description, &mut e.links);
    if e.uid.is_empty() || e.start.is_none() {
        return None;
    }
    Some(e)
}

/// Parses a feed body. Bad events are dropped silently; only "this is not a calendar" is an error.
pub fn parse_calendar(bytes: &[u8]) -> Result<IcsCalendar, IcsError> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut calendar = IcsCalendar::default();
    let mut saw_calendar = false;
    // Stack of component names; props gather for the innermost event or zone.
    let mut stack: Vec<String> = Vec::new();
    let mut props: Vec<Prop> = Vec::new();
    let mut zone_lines: Vec<String> = Vec::new();
    let mut events_read = 0usize;

    for line in unfold(text) {
        if line.is_empty() {
            continue;
        }
        let upper_head = line
            .get(..line.len().min(16))
            .unwrap_or("")
            .to_ascii_uppercase();
        // A zone keeps its nested STANDARD/DAYLIGHT markers; its own END closes it below.
        if stack.iter().any(|s| s == "VTIMEZONE")
            && !upper_head.starts_with("END:VTIMEZONE")
            && zone_lines.len() < MAX_ZONE_LINES
        {
            zone_lines.push(line.clone());
        }
        if upper_head.starts_with("BEGIN:") {
            let name = line[6..].trim().to_ascii_uppercase();
            if stack.len() >= MAX_DEPTH {
                // Too deep: treat as an unknown component and skip its content.
                stack.push("SKIP".to_owned());
                continue;
            }
            saw_calendar |= name == "VCALENDAR";
            if name == "VEVENT" && stack.last().is_some_and(|s| s == "VCALENDAR") {
                props.clear();
            }
            if name == "VTIMEZONE" {
                zone_lines.clear();
            }
            stack.push(name);
            continue;
        }
        if upper_head.starts_with("END:") {
            let name = line[4..].trim().to_ascii_uppercase();
            if stack.last().is_some_and(|s| *s == name || s == "SKIP") {
                let closed = stack.pop().unwrap_or_default();
                if closed == "VEVENT" && stack.last().is_some_and(|s| s == "VCALENDAR") {
                    events_read += 1;
                    if let Some(event) = event_from_props(&props) {
                        calendar.events.push(event);
                    }
                    props.clear();
                }
                if closed == "VTIMEZONE" && calendar.zones.len() < MAX_ZONES {
                    if let Some(parsed) = parse_zone(&zone_lines) {
                        calendar.zones.push(parsed);
                    }
                    zone_lines.clear();
                }
            }
            if events_read >= MAX_VEVENTS_READ {
                break;
            }
            continue;
        }
        match stack.as_slice() {
            [.., top] if top == "SKIP" => {}
            [_, vevent] if vevent == "VEVENT" && props.len() < MAX_PROPS_PER_COMPONENT => {
                if let Some(prop) = parse_line(&line) {
                    props.push(prop);
                }
            }
            _ => {}
        }
    }
    if saw_calendar {
        Ok(calendar)
    } else {
        Err(IcsError::NotCalendar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASIC: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:a1@example.com\r\nSUMMARY:Planning\\, weekly\r\nDTSTART:20260105T090000Z\r\nDTEND:20260105T100000Z\r\nLOCATION:Room 4 https://meet.google.com/abc-defg-hij.\r\nBEGIN:VALARM\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn reads_a_basic_event_and_ignores_nested_alarms() {
        let cal = parse_calendar(BASIC.as_bytes()).unwrap();
        assert_eq!(cal.events.len(), 1);
        let e = &cal.events[0];
        assert_eq!(e.uid, "a1@example.com");
        assert_eq!(e.summary.as_deref(), Some("Planning, weekly"));
        assert_eq!(e.links, ["https://meet.google.com/abc-defg-hij"]);
        assert!(matches!(e.start, Some(When::Utc(_))));
    }

    #[test]
    fn unfolds_lines_params_with_quotes_and_dates() {
        let text = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:b\nSUMMARY:Long\n  title\nDTSTART;VALUE=DATE:20260301\nDTEND;VALUE=DATE:20260302\nEND:VEVENT\nEND:VCALENDAR\n";
        let cal = parse_calendar(text.as_bytes()).unwrap();
        assert_eq!(cal.events[0].summary.as_deref(), Some("Long title"));
        assert!(matches!(cal.events[0].start, Some(When::Date(_))));
        let prop = parse_line("DTSTART;TZID=\"Europe/Istanbul:odd\":20260105T090000").unwrap();
        assert_eq!(prop.param("TZID"), Some("Europe/Istanbul:odd"));
        assert!(matches!(parse_when(&prop), Some(When::Zoned(_, _))));
    }

    #[test]
    fn durations_parse_and_bad_ones_do_not() {
        assert_eq!(parse_duration("PT1H30M"), Some(Duration::minutes(90)));
        assert_eq!(parse_duration("P1W"), Some(Duration::weeks(1)));
        assert_eq!(parse_duration("P1DT2H"), Some(Duration::hours(26)));
        assert_eq!(parse_duration("-PT15M"), Some(Duration::minutes(-15)));
        assert_eq!(parse_duration("1H"), None);
        assert_eq!(parse_duration("PT5"), None);
    }

    #[test]
    fn malformed_input_is_contained() {
        assert_eq!(
            parse_calendar(b"hello world").unwrap_err(),
            IcsError::NotCalendar
        );
        assert_eq!(
            parse_calendar(&[0xff, 0xfe, 0x00, 0x01]).unwrap_err(),
            IcsError::NotCalendar
        );
        // One broken event does not hide the next.
        let text = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:x\nDTSTART:not-a-date\nEND:VEVENT\nBEGIN:VEVENT\nUID:y\nDTSTART:20260105T090000\nEND:VEVENT\nEND:VCALENDAR";
        let cal = parse_calendar(text.as_bytes()).unwrap();
        assert_eq!(cal.events.len(), 1);
        assert_eq!(cal.events[0].uid, "y");
        assert!(matches!(cal.events[0].start, Some(When::Floating(_))));
        // Truncated file: the open event is simply lost.
        let cut = parse_calendar(b"BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:z\nDTSTART:20260105T090000")
            .unwrap();
        assert!(cut.events.is_empty());
    }

    #[test]
    fn deep_nesting_and_giant_lines_are_skipped() {
        let mut text = String::from("BEGIN:VCALENDAR\n");
        for _ in 0..50 {
            text.push_str("BEGIN:X-DEEP\n");
        }
        text.push_str(&"END:X-DEEP\n".repeat(50));
        text.push_str("BEGIN:VEVENT\nUID:q\nDTSTART:20260105T090000Z\nSUMMARY:");
        text.push_str(&"a".repeat(MAX_LINE_BYTES * 2));
        text.push_str("\nEND:VEVENT\nEND:VCALENDAR\n");
        let cal = parse_calendar(text.as_bytes()).unwrap();
        assert_eq!(cal.events.len(), 1);
        assert!(
            cal.events[0].summary.is_none(),
            "an over-long line is dropped"
        );
    }
}
