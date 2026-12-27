//! Time-zone rules from the system's own zone files (UI-7b, ADR-0037).
//!
//! Linux keeps every zone as a compiled "TZif" file (RFC 8536) and describes the rules after its last stored
//! change in a POSIX `TZ` string at the end of the file (`CET-1CEST,M3.5.0,M10.5.0/3`). This module turns
//! either of those into a [`Zone`] for one year, so a time next year or last year follows the rules of its
//! own year. It is pure: reading the files is the platform layer's job (`platform::linux::timezone`), and the
//! tests here build the bytes themselves, so they run on every platform.
//!
//! Only the day rule `Mm.w.d` is supported (the form every current zone uses). A `Jn` or `n` day rule is
//! refused, and so is anything malformed: the caller then shows the event in the viewer's zone, flagged.

use time::{Date, Duration, Month, PrimitiveDateTime, Time, Weekday};

use super::tz::{nth_weekday, Zone};

/// Zone files are small (a few kilobytes). A larger input is not one.
pub const MAX_ZONE_FILE_BYTES: usize = 256 * 1024;

const HEADER_LEN: usize = 44;
const MAGIC: &[u8; 4] = b"TZif";

/// One daylight-saving changeover of a POSIX rule: the `week`-th (5 = last) `weekday` (0 = Sunday) of `month`,
/// `time` seconds after local midnight (may be negative or over a day, as the extension allows).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rule {
    month: u8,
    week: u8,
    weekday: u8,
    time: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Dst {
    offset: i32,
    start: Rule,
    end: Rule,
}

/// A parsed POSIX `TZ` string. Offsets are seconds EAST of UTC (POSIX writes them west).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Posix {
    standard: i32,
    dst: Option<Dst>,
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.at += 1;
            return true;
        }
        false
    }

    fn number(&mut self, max_digits: usize) -> Option<i32> {
        let start = self.at;
        while self.at - start < max_digits && self.peek().is_some_and(|b| b.is_ascii_digit()) {
            self.at += 1;
        }
        if self.at == start {
            return None;
        }
        std::str::from_utf8(&self.bytes[start..self.at])
            .ok()?
            .parse()
            .ok()
    }

    /// A zone name: letters (three or more) or anything between `<` and `>`.
    fn name(&mut self) -> Option<()> {
        if self.eat(b'<') {
            while self.peek()? != b'>' {
                self.at += 1;
            }
            self.at += 1;
            return Some(());
        }
        let start = self.at;
        while self.peek().is_some_and(|b| b.is_ascii_alphabetic()) {
            self.at += 1;
        }
        (self.at - start >= 3).then_some(())
    }

    /// `[+-]hh[:mm[:ss]]` in seconds, as written (west-positive for an offset, plain for a rule time).
    fn clock(&mut self) -> Option<i32> {
        let sign = if self.eat(b'-') {
            -1
        } else {
            self.eat(b'+');
            1
        };
        let hours = self.number(3)?;
        let mut seconds = hours * 3600;
        if self.eat(b':') {
            seconds += self.number(2)? * 60;
            if self.eat(b':') {
                seconds += self.number(2)?;
            }
        }
        Some(sign * seconds)
    }

    fn rule(&mut self) -> Option<Rule> {
        if !self.eat(b'M') {
            return None;
        }
        let month = u8::try_from(self.number(2)?).ok()?;
        if !self.eat(b'.') {
            return None;
        }
        let week = u8::try_from(self.number(1)?).ok()?;
        if !self.eat(b'.') {
            return None;
        }
        let weekday = u8::try_from(self.number(1)?).ok()?;
        let time = if self.eat(b'/') {
            self.clock()?
        } else {
            2 * 3600
        };
        ((1..=12).contains(&month) && (1..=5).contains(&week) && weekday <= 6).then_some(Rule {
            month,
            week,
            weekday,
            time,
        })
    }
}

fn parse_posix(text: &str) -> Option<Posix> {
    let mut c = Cursor {
        bytes: text.trim().as_bytes(),
        at: 0,
    };
    c.name()?;
    let standard = -c.clock()?;
    if c.peek().is_none() {
        return Some(Posix {
            standard,
            dst: None,
        });
    }
    c.name()?;
    let offset = if matches!(c.peek(), Some(b',') | None) {
        standard + 3600
    } else {
        -c.clock()?
    };
    // A daylight name without rules would mean the C library's built-in US rules; refuse rather than guess.
    if !c.eat(b',') {
        return None;
    }
    let start = c.rule()?;
    if !c.eat(b',') {
        return None;
    }
    let end = c.rule()?;
    c.peek().is_none().then_some(Posix {
        standard,
        dst: Some(Dst { offset, start, end }),
    })
}

fn year_start(year: i32) -> Option<PrimitiveDateTime> {
    Some(PrimitiveDateTime::new(
        Date::from_calendar_date(year, Month::January, 1).ok()?,
        Time::MIDNIGHT,
    ))
}

fn unix_of(local: PrimitiveDateTime) -> i64 {
    local.assume_utc().unix_timestamp()
}

fn local_of(unix: i64, offset: i32) -> Option<PrimitiveDateTime> {
    let shifted = unix.checked_add(i64::from(offset))?;
    let utc = time::OffsetDateTime::from_unix_timestamp(shifted).ok()?;
    Some(PrimitiveDateTime::new(utc.date(), utc.time()))
}

fn weekday_of(index: u8) -> Weekday {
    // POSIX counts from Sunday = 0.
    match index {
        0 => Weekday::Sunday,
        1 => Weekday::Monday,
        2 => Weekday::Tuesday,
        3 => Weekday::Wednesday,
        4 => Weekday::Thursday,
        5 => Weekday::Friday,
        _ => Weekday::Saturday,
    }
}

/// Wall-clock time of `rule` in `year`, on the clock that is running when it happens.
fn rule_time(rule: Rule, year: i32) -> Option<PrimitiveDateTime> {
    let month = Month::try_from(rule.month).ok()?;
    let nth = if rule.week == 5 { -1 } else { rule.week as i8 };
    let date = nth_weekday(year, month, nth, weekday_of(rule.weekday))?;
    Some(PrimitiveDateTime::new(date, Time::MIDNIGHT) + Duration::seconds(i64::from(rule.time)))
}

/// The wall-clock time of a change on the old clock, the offset before it and the offset after it.
type Change = (PrimitiveDateTime, i32, i32);

/// The changes a POSIX rule makes in `year`: into daylight time and back out of it.
fn posix_changes(tz: &Posix, year: i32) -> Vec<Change> {
    let Some(dst) = &tz.dst else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(at) = rule_time(dst.start, year) {
        out.push((at, tz.standard, dst.offset));
    }
    if let Some(at) = rule_time(dst.end, year) {
        out.push((at, dst.offset, tz.standard));
    }
    out
}

/// A zone for `year` from a POSIX `TZ` string alone. `None` when the string is not one this module reads.
pub fn zone_from_posix_tz(text: &str, year: i32) -> Option<Zone> {
    let tz = parse_posix(text)?;
    let mut changes = Vec::new();
    for y in (year - 1)..=(year + 1) {
        changes.extend(posix_changes(&tz, y));
    }
    Some(finish(changes, tz.standard))
}

fn finish(mut changes: Vec<Change>, fixed: i32) -> Zone {
    changes.sort_by_key(|c| c.0);
    changes.dedup();
    if changes.is_empty() {
        return Zone::fixed(fixed);
    }
    Zone::from_changes(&changes)
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    let raw: [u8; 4] = bytes.get(at..at.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_be_bytes(raw))
}

fn be64(bytes: &[u8], at: usize) -> Option<i64> {
    let raw: [u8; 8] = bytes.get(at..at.checked_add(8)?)?.try_into().ok()?;
    Some(i64::from_be_bytes(raw))
}

struct Counts {
    utc_indicators: usize,
    standard_indicators: usize,
    leap: usize,
    times: usize,
    types: usize,
    chars: usize,
}

fn counts(bytes: &[u8], header: usize) -> Option<Counts> {
    if bytes.get(header..header.checked_add(4)?)? != MAGIC {
        return None;
    }
    let at = |i: usize| be32(bytes, header + 20 + 4 * i).map(|v| v as usize);
    Some(Counts {
        utc_indicators: at(0)?,
        standard_indicators: at(1)?,
        leap: at(2)?,
        times: at(3)?,
        types: at(4)?,
        chars: at(5)?,
    })
}

impl Counts {
    fn data_len(&self, time_size: usize) -> Option<usize> {
        self.times
            .checked_mul(time_size + 1)?
            .checked_add(self.types.checked_mul(6)?)?
            .checked_add(self.chars)?
            .checked_add(self.leap.checked_mul(time_size + 4)?)?
            .checked_add(self.standard_indicators)?
            .checked_add(self.utc_indicators)
    }
}

/// What is read from a zone file: the stored changes, the clock offsets of its types and the footer.
struct Table {
    times: Vec<i64>,
    type_of: Vec<usize>,
    offsets: Vec<i32>,
    footer: Option<Posix>,
}

fn parse_table(bytes: &[u8]) -> Option<Table> {
    if bytes.len() > MAX_ZONE_FILE_BYTES {
        return None;
    }
    let first = counts(bytes, 0)?;
    let version = *bytes.get(4)?;
    let (header, time_size, c) = if version >= b'2' {
        let second = HEADER_LEN.checked_add(first.data_len(4)?)?;
        (second, 8, counts(bytes, second)?)
    } else {
        (0, 4, first)
    };
    let data = header + HEADER_LEN;
    let end = data.checked_add(c.data_len(time_size)?)?;
    if end > bytes.len() || c.types == 0 || c.types > 256 {
        return None;
    }
    let mut times = Vec::with_capacity(c.times);
    for i in 0..c.times {
        let at = data + i * time_size;
        times.push(if time_size == 8 {
            be64(bytes, at)?
        } else {
            i64::from(be32(bytes, at)? as i32)
        });
    }
    let types_at = data + c.times * time_size;
    let type_of: Vec<usize> = bytes
        .get(types_at..types_at + c.times)?
        .iter()
        .map(|&b| usize::from(b))
        .collect();
    let infos_at = types_at + c.times;
    let mut offsets = Vec::with_capacity(c.types);
    for i in 0..c.types {
        offsets.push(be32(bytes, infos_at + i * 6)? as i32);
    }
    if type_of.iter().any(|&t| t >= offsets.len()) {
        return None;
    }
    let footer = (version >= b'2')
        .then(|| footer_of(&bytes[end..]))
        .flatten()
        .and_then(|text| parse_posix(&text));
    Some(Table {
        times,
        type_of,
        offsets,
        footer,
    })
}

/// The text between the two newlines after the version 2 data block.
fn footer_of(rest: &[u8]) -> Option<String> {
    let body = rest.strip_prefix(b"\n")?;
    let line = &body[..body.iter().position(|&b| b == b'\n')?];
    std::str::from_utf8(line).ok().map(str::to_owned)
}

/// A zone for `year` from the bytes of a TZif file. `None` when the file is not one this module reads.
pub fn zone_from_tzif(bytes: &[u8], year: i32) -> Option<Zone> {
    let table = parse_table(bytes)?;
    let from = unix_of(year_start(year - 1)?);
    let to = unix_of(year_start(year + 2)?);
    let mut changes: Vec<Change> = Vec::new();
    // Before the first stored change a zone has its first type.
    let mut before = table.offsets[0];
    for (&at, &kind) in table.times.iter().zip(&table.type_of) {
        if at >= to {
            break;
        }
        let after = table.offsets[kind];
        if (from..to).contains(&at) && after != before {
            changes.push((local_of(at, before)?, before, after));
        }
        before = after;
    }
    // After the last stored change the footer rules apply.
    let last_year = table
        .times
        .last()
        .and_then(|&t| local_of(t, 0))
        .map(|d| d.year());
    let mut fixed = before;
    if let Some(footer) = &table.footer {
        let first_rule_year = last_year.map_or(i32::MIN, |y| y + 1);
        for y in (year - 1)..=(year + 1) {
            if y >= first_rule_year {
                changes.extend(posix_changes(footer, y));
            }
        }
        if year > last_year.unwrap_or(i32::MIN) {
            fixed = footer.standard;
        }
    }
    Some(finish(changes, fixed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feeds::ics::parse_datetime;

    fn at(text: &str) -> PrimitiveDateTime {
        parse_datetime(text).unwrap().0
    }

    fn unix(text: &str) -> i64 {
        unix_of(at(text))
    }

    /// Builds a version 2 zone file: a minimal first block, then the 64-bit block and the footer.
    fn tzif(types: &[i32], transitions: &[(i64, u8)], footer: &str) -> Vec<u8> {
        let header = |times: usize, kinds: usize, chars: usize| {
            let mut h = b"TZif2".to_vec();
            h.extend([0u8; 15]);
            for n in [0, 0, 0, times, kinds, chars] {
                h.extend((n as u32).to_be_bytes());
            }
            h
        };
        let mut out = header(0, 1, 1);
        out.extend(0i32.to_be_bytes());
        out.extend([0, 0]);
        out.push(0);
        out.extend(header(transitions.len(), types.len(), 1));
        for (t, _) in transitions {
            out.extend(t.to_be_bytes());
        }
        for (_, k) in transitions {
            out.push(*k);
        }
        for off in types {
            out.extend(off.to_be_bytes());
            out.extend([0, 0]);
        }
        out.push(0);
        out.extend(format!("\n{footer}\n").bytes());
        out
    }

    const BERLIN: &str = "CET-1CEST,M3.5.0,M10.5.0/3";

    #[test]
    fn a_footer_rule_follows_the_days_of_next_year_and_last_year() {
        // A "slim" file: stored changes stop in 1996, everything later comes from the footer.
        let bytes = tzif(
            &[3600, 7200],
            &[(unix("19960331T010000"), 1), (unix("19961027T010000"), 0)],
            BERLIN,
        );
        // Next year, 2027: last Sunday of March is the 28th, of October the 31st.
        let next = zone_from_tzif(&bytes, 2027).unwrap();
        assert_eq!(next.offset_at_local(at("20270327T120000")), 3600);
        assert_eq!(next.offset_at_local(at("20270328T120000")), 7200);
        assert_eq!(next.offset_at_local(at("20271030T120000")), 7200);
        assert_eq!(next.offset_at_local(at("20271031T120000")), 3600);
        // Last year, 2025: the 30th of March and the 26th of October.
        let last = zone_from_tzif(&bytes, 2025).unwrap();
        assert_eq!(last.offset_at_local(at("20250329T120000")), 3600);
        assert_eq!(last.offset_at_local(at("20250330T120000")), 7200);
        assert_eq!(last.offset_at_local(at("20251026T120000")), 3600);
        assert_eq!(last.offset_at_local(at("20250101T000000")), 3600);
    }

    #[test]
    fn stored_changes_win_in_the_years_the_file_lists() {
        let bytes = tzif(
            &[3600, 7200],
            &[
                (unix("20260329T010000"), 1),
                (unix("20261025T010000"), 0),
                (unix("20270328T010000"), 1),
                (unix("20271031T010000"), 0),
            ],
            BERLIN,
        );
        let zone = zone_from_tzif(&bytes, 2026).unwrap();
        assert_eq!(zone.offset_at_local(at("20260328T120000")), 3600);
        assert_eq!(zone.offset_at_local(at("20260329T120000")), 7200);
        assert_eq!(zone.offset_at_local(at("20261025T120000")), 3600);
    }

    #[test]
    fn a_southern_zone_is_in_daylight_time_over_new_year() {
        let bytes = tzif(&[36000, 39600], &[], "AEST-10AEDT,M10.1.0,M4.1.0/3");
        let zone = zone_from_tzif(&bytes, 2027).unwrap();
        assert_eq!(zone.offset_at_local(at("20270115T120000")), 39600);
        assert_eq!(zone.offset_at_local(at("20270715T120000")), 36000);
        // First Sunday of October 2027 is the 3rd, 02:00 standard time.
        assert_eq!(zone.offset_at_local(at("20271003T010000")), 36000);
        assert_eq!(zone.offset_at_local(at("20271003T030000")), 39600);
        let last = zone_from_tzif(&bytes, 2025).unwrap();
        assert_eq!(last.offset_at_local(at("20250105T120000")), 39600);
        assert_eq!(last.offset_at_local(at("20251231T120000")), 39600);
    }

    #[test]
    fn a_zone_without_daylight_time_is_fixed() {
        let bytes = tzif(&[10800], &[], "<+03>-3");
        let zone = zone_from_tzif(&bytes, 2027).unwrap();
        assert_eq!(zone.offset_at_local(at("20270115T120000")), 10800);
        assert_eq!(zone.offset_at_local(at("20270715T120000")), 10800);
    }

    #[test]
    fn a_zone_that_changed_its_rules_uses_the_rules_of_each_year() {
        // Offset 2 h until the stored change in 2016, 3 h after it, no daylight time in the footer.
        let bytes = tzif(&[7200, 10800], &[(unix("20160907T000000"), 1)], "<+03>-3");
        let old = zone_from_tzif(&bytes, 2014).unwrap();
        assert_eq!(old.offset_at_local(at("20140715T120000")), 7200);
        let new = zone_from_tzif(&bytes, 2027).unwrap();
        assert_eq!(new.offset_at_local(at("20270715T120000")), 10800);
    }

    #[test]
    fn posix_strings_are_read_in_their_usual_forms() {
        let zone = zone_from_posix_tz("EST5EDT,M3.2.0,M11.1.0", 2027).unwrap();
        assert_eq!(zone.offset_at_local(at("20270314T120000")), -4 * 3600);
        assert_eq!(zone.offset_at_local(at("20270301T120000")), -5 * 3600);
        assert_eq!(zone.offset_at_local(at("20271107T120000")), -5 * 3600);
        let fixed = zone_from_posix_tz("UTC0", 2027).unwrap();
        assert_eq!(fixed.offset_at_local(at("20270301T120000")), 0);
        let odd = zone_from_posix_tz("<+0530>-5:30", 2027).unwrap();
        assert_eq!(odd.offset_at_local(at("20270301T120000")), 19800);
        // A rule time past midnight (the extension) is accepted.
        assert!(zone_from_posix_tz("XXX3YYY,M3.2.0/26,M11.1.0/-1", 2027).is_some());
    }

    #[test]
    fn anything_unreadable_is_refused_without_a_panic() {
        assert!(zone_from_posix_tz("", 2027).is_none());
        assert!(zone_from_posix_tz("EST5EDT", 2027).is_none());
        assert!(zone_from_posix_tz("EST5EDT,J60,J300", 2027).is_none());
        assert!(zone_from_posix_tz("EST5EDT,M13.1.0,M11.1.0", 2027).is_none());
        assert!(zone_from_posix_tz("EST5EDT,M3.2.0,M11.1.0,extra", 2027).is_none());
        assert!(zone_from_tzif(b"", 2027).is_none());
        assert!(zone_from_tzif(&[b'x'; 80], 2027).is_none());
        let good = tzif(&[3600], &[], "CET-1");
        for cut in 0..good.len() {
            let _ = zone_from_tzif(&good[..cut], 2027);
        }
        // A transition that names a type the file does not have.
        let bad = tzif(&[3600], &[(0, 5)], "CET-1");
        assert!(zone_from_tzif(&bad, 2027).is_none());
        // Counts that claim more data than the file holds.
        let mut lying = good.clone();
        // The second header starts after the 7-byte first block; the transition count is its fourth count.
        let times_count = HEADER_LEN + 7 + 20 + 12;
        lying[times_count..times_count + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(zone_from_tzif(&lying, 2027).is_none());
        assert!(zone_from_tzif(&vec![0u8; MAX_ZONE_FILE_BYTES + 1], 2027).is_none());
    }
}
