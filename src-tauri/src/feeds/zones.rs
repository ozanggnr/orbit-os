//! Which time zone a feed time belongs to (UI-7b, ADR-0037).
//!
//! The order is fixed: the feed's own `VTIMEZONE` first, then the operating system's rules for a zone the feed
//! only names (a Windows name such as `W. Europe Standard Time`, or an IANA name through the table below), and
//! when neither knows the zone the event is shown in the viewer's zone and flagged. A time without any zone
//! ("floating") is the viewer's local time and follows the viewer's own daylight-saving rules.
//!
//! No zone database is bundled. The Windows build asks the operating system (`platform::windows::timezone`) and
//! the Linux build reads the system's own zone files (`platform::linux::timezone`). Every question carries the
//! year of the time being converted, so an event next year or last year follows the rules of its own year. A
//! build that has neither source knows only what the feed carries and reads floating times as UTC.

use std::cell::RefCell;
use std::collections::HashMap;

use time::PrimitiveDateTime;

use super::ics::IcsCalendar;
use super::tz::{parse_zone, Zone};

/// Zone rules the operating system can supply. Implementations must not block for long and never log a name.
pub trait ZoneSource: Send + Sync {
    /// The viewer's own zone with the rules in force in `year`, for floating times. `None` reads them as UTC.
    fn local(&self, year: i32) -> Option<Zone>;
    /// Rules in force in `year` for a zone the feed did not define, by Windows name (`Turkey Standard Time`).
    fn windows_zone(&self, windows_name: &str, year: i32) -> Option<Zone>;
    /// Rules in force in `year` for a zone the feed did not define, by IANA name (`Europe/Berlin`).
    fn iana_zone(&self, _iana_name: &str, _year: i32) -> Option<Zone> {
        None
    }
}

/// No operating-system rules: only the feed's own zones resolve and floating times read as UTC.
pub struct NoZones;

impl ZoneSource for NoZones {
    fn local(&self, _: i32) -> Option<Zone> {
        None
    }
    fn windows_zone(&self, _: &str, _: i32) -> Option<Zone> {
        None
    }
}

/// The source of the platform this build runs on.
pub fn platform_zones() -> std::sync::Arc<dyn ZoneSource> {
    #[cfg(windows)]
    {
        std::sync::Arc::new(crate::platform::windows::timezone::WindowsZones)
    }
    #[cfg(target_os = "linux")]
    {
        std::sync::Arc::new(crate::platform::linux::timezone::LinuxZones::from_environment())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        std::sync::Arc::new(NoZones)
    }
}

/// One daylight-saving changeover as Windows describes it: the `week`-th (5 = last) `weekday` (0 = Sunday)
/// of `month` at `hour:minute` local time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Changeover {
    pub month: u8,
    pub week: u8,
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
}

/// Builds a zone from the Windows `TIME_ZONE_INFORMATION` numbers. All biases are minutes WEST of UTC, as
/// Windows reports them, so the offset east of UTC is `-(bias + extra)`.
pub fn zone_from_windows(
    bias: i32,
    standard_bias: i32,
    daylight_bias: i32,
    standard: Option<Changeover>,
    daylight: Option<Changeover>,
) -> Option<Zone> {
    let standard_offset = -(bias + standard_bias) * 60;
    let daylight_offset = -(bias + daylight_bias) * 60;
    let mut text = String::from("TZID:os\n");
    match (standard, daylight) {
        (Some(std), Some(dst)) => {
            observance(&mut text, "STANDARD", daylight_offset, standard_offset, std)?;
            observance(&mut text, "DAYLIGHT", standard_offset, daylight_offset, dst)?;
        }
        _ => {
            text.push_str(&format!(
                "BEGIN:STANDARD\nTZOFFSETFROM:{o}\nTZOFFSETTO:{o}\nDTSTART:16010101T000000\nEND:STANDARD\n",
                o = format_offset(standard_offset)
            ));
        }
    }
    let lines: Vec<String> = text.lines().map(str::to_owned).collect();
    parse_zone(&lines).map(|(_, zone)| zone)
}

fn observance(out: &mut String, kind: &str, from: i32, to: i32, at: Changeover) -> Option<()> {
    const DAYS: [&str; 7] = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];
    let day = DAYS.get(usize::from(at.weekday))?;
    let nth = match at.week {
        1..=4 => i32::from(at.week),
        5 => -1,
        _ => return None,
    };
    if !(1..=12).contains(&at.month) || at.hour > 23 || at.minute > 59 {
        return None;
    }
    out.push_str(&format!(
        "BEGIN:{kind}\nTZOFFSETFROM:{}\nTZOFFSETTO:{}\nDTSTART:19700101T{:02}{:02}00\nRRULE:FREQ=YEARLY;BYMONTH={};BYDAY={nth}{day}\nEND:{kind}\n",
        format_offset(from),
        format_offset(to),
        at.hour,
        at.minute,
        at.month
    ));
    Some(())
}

fn format_offset(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let abs = seconds.unsigned_abs();
    format!("{sign}{:02}{:02}", abs / 3600, abs % 3600 / 60)
}

/// Resolves the zone of every time of one feed. Not shared between threads; it caches its answers.
pub struct Resolver<'a> {
    cal: &'a IcsCalendar,
    source: &'a dyn ZoneSource,
    local: RefCell<HashMap<i32, Option<Zone>>>,
    cache: RefCell<HashMap<(String, i32), Option<Zone>>>,
}

impl<'a> Resolver<'a> {
    pub fn new(cal: &'a IcsCalendar, source: &'a dyn ZoneSource) -> Self {
        Self {
            cal,
            source,
            local: RefCell::new(HashMap::new()),
            cache: RefCell::new(HashMap::new()),
        }
    }

    /// Offset in seconds east of UTC for a floating time (the viewer's own zone).
    pub fn local_offset(&self, at: PrimitiveDateTime) -> i32 {
        let year = at.year();
        let mut local = self.local.borrow_mut();
        let zone = local.entry(year).or_insert_with(|| self.source.local(year));
        zone.as_ref().map_or(0, |z| z.offset_at_local(at))
    }

    /// Offset for a named zone, or `None` when the zone cannot be resolved.
    pub fn zone_offset(&self, tzid: &str, at: PrimitiveDateTime) -> Option<i32> {
        if let Some(zone) = self.cal.zone(tzid) {
            return Some(zone.offset_at_local(at));
        }
        let year = at.year();
        let mut cache = self.cache.borrow_mut();
        let entry = cache
            .entry((tzid.to_owned(), year))
            .or_insert_with(|| self.zone_from_source(tzid, year));
        entry.as_ref().map(|z| z.offset_at_local(at))
    }

    fn zone_from_source(&self, tzid: &str, year: i32) -> Option<Zone> {
        let name = tzid.trim().trim_start_matches('/');
        if let Some(zone) = self
            .source
            .windows_zone(name, year)
            .or_else(|| self.source.iana_zone(name, year))
        {
            return Some(zone);
        }
        if let Some(windows) = windows_name_for(name) {
            if let Some(zone) = self.source.windows_zone(windows, year) {
                return Some(zone);
            }
        }
        self.source.iana_zone(iana_for(name)?, year)
    }
}

/// CLDR primary mapping (`windowsZones.xml`, territory 001) of Windows zone names to IANA names.
/// Data: Unicode CLDR, Unicode License v3 (see THIRD_PARTY_NOTICES.md).
pub const WINDOWS_TO_IANA: &[(&str, &str)] = &[
    ("Dateline Standard Time", "Etc/GMT+12"),
    ("UTC-11", "Etc/GMT+11"),
    ("Aleutian Standard Time", "America/Adak"),
    ("Hawaiian Standard Time", "Pacific/Honolulu"),
    ("Marquesas Standard Time", "Pacific/Marquesas"),
    ("Alaskan Standard Time", "America/Anchorage"),
    ("UTC-09", "Etc/GMT+9"),
    ("Pacific Standard Time (Mexico)", "America/Tijuana"),
    ("UTC-08", "Etc/GMT+8"),
    ("Pacific Standard Time", "America/Los_Angeles"),
    ("US Mountain Standard Time", "America/Phoenix"),
    ("Mountain Standard Time (Mexico)", "America/Mazatlan"),
    ("Mountain Standard Time", "America/Denver"),
    ("Yukon Standard Time", "America/Whitehorse"),
    ("Central America Standard Time", "America/Guatemala"),
    ("Central Standard Time", "America/Chicago"),
    ("Easter Island Standard Time", "Pacific/Easter"),
    ("Central Standard Time (Mexico)", "America/Mexico_City"),
    ("Canada Central Standard Time", "America/Regina"),
    ("SA Pacific Standard Time", "America/Bogota"),
    ("Eastern Standard Time (Mexico)", "America/Cancun"),
    ("Eastern Standard Time", "America/New_York"),
    ("Haiti Standard Time", "America/Port-au-Prince"),
    ("Cuba Standard Time", "America/Havana"),
    ("US Eastern Standard Time", "America/Indianapolis"),
    ("Turks And Caicos Standard Time", "America/Grand_Turk"),
    ("Paraguay Standard Time", "America/Asuncion"),
    ("Atlantic Standard Time", "America/Halifax"),
    ("Venezuela Standard Time", "America/Caracas"),
    ("Central Brazilian Standard Time", "America/Cuiaba"),
    ("SA Western Standard Time", "America/La_Paz"),
    ("Pacific SA Standard Time", "America/Santiago"),
    ("Newfoundland Standard Time", "America/St_Johns"),
    ("Tocantins Standard Time", "America/Araguaina"),
    ("E. South America Standard Time", "America/Sao_Paulo"),
    ("SA Eastern Standard Time", "America/Cayenne"),
    ("Argentina Standard Time", "America/Buenos_Aires"),
    ("Greenland Standard Time", "America/Godthab"),
    ("Montevideo Standard Time", "America/Montevideo"),
    ("Magallanes Standard Time", "America/Punta_Arenas"),
    ("Saint Pierre Standard Time", "America/Miquelon"),
    ("Bahia Standard Time", "America/Bahia"),
    ("UTC-02", "Etc/GMT+2"),
    ("Azores Standard Time", "Atlantic/Azores"),
    ("Cape Verde Standard Time", "Atlantic/Cape_Verde"),
    ("UTC", "Etc/UTC"),
    ("GMT Standard Time", "Europe/London"),
    ("Greenwich Standard Time", "Atlantic/Reykjavik"),
    ("Sao Tome Standard Time", "Africa/Sao_Tome"),
    ("Morocco Standard Time", "Africa/Casablanca"),
    ("W. Europe Standard Time", "Europe/Berlin"),
    ("Central Europe Standard Time", "Europe/Budapest"),
    ("Romance Standard Time", "Europe/Paris"),
    ("Central European Standard Time", "Europe/Warsaw"),
    ("W. Central Africa Standard Time", "Africa/Lagos"),
    ("GTB Standard Time", "Europe/Bucharest"),
    ("Middle East Standard Time", "Asia/Beirut"),
    ("Egypt Standard Time", "Africa/Cairo"),
    ("E. Europe Standard Time", "Europe/Chisinau"),
    ("Syria Standard Time", "Asia/Damascus"),
    ("West Bank Standard Time", "Asia/Hebron"),
    ("South Africa Standard Time", "Africa/Johannesburg"),
    ("FLE Standard Time", "Europe/Kiev"),
    ("Israel Standard Time", "Asia/Jerusalem"),
    ("South Sudan Standard Time", "Africa/Juba"),
    ("Kaliningrad Standard Time", "Europe/Kaliningrad"),
    ("Sudan Standard Time", "Africa/Khartoum"),
    ("Libya Standard Time", "Africa/Tripoli"),
    ("Namibia Standard Time", "Africa/Windhoek"),
    ("Jordan Standard Time", "Asia/Amman"),
    ("Arabic Standard Time", "Asia/Baghdad"),
    ("Turkey Standard Time", "Europe/Istanbul"),
    ("Arab Standard Time", "Asia/Riyadh"),
    ("Belarus Standard Time", "Europe/Minsk"),
    ("Russian Standard Time", "Europe/Moscow"),
    ("E. Africa Standard Time", "Africa/Nairobi"),
    ("Iran Standard Time", "Asia/Tehran"),
    ("Arabian Standard Time", "Asia/Dubai"),
    ("Astrakhan Standard Time", "Europe/Astrakhan"),
    ("Azerbaijan Standard Time", "Asia/Baku"),
    ("Russia Time Zone 3", "Europe/Samara"),
    ("Mauritius Standard Time", "Indian/Mauritius"),
    ("Saratov Standard Time", "Europe/Saratov"),
    ("Georgian Standard Time", "Asia/Tbilisi"),
    ("Volgograd Standard Time", "Europe/Volgograd"),
    ("Caucasus Standard Time", "Asia/Yerevan"),
    ("Afghanistan Standard Time", "Asia/Kabul"),
    ("West Asia Standard Time", "Asia/Tashkent"),
    ("Ekaterinburg Standard Time", "Asia/Yekaterinburg"),
    ("Pakistan Standard Time", "Asia/Karachi"),
    ("Qyzylorda Standard Time", "Asia/Qyzylorda"),
    ("India Standard Time", "Asia/Calcutta"),
    ("Sri Lanka Standard Time", "Asia/Colombo"),
    ("Nepal Standard Time", "Asia/Katmandu"),
    ("Central Asia Standard Time", "Asia/Almaty"),
    ("Bangladesh Standard Time", "Asia/Dhaka"),
    ("Omsk Standard Time", "Asia/Omsk"),
    ("Myanmar Standard Time", "Asia/Rangoon"),
    ("SE Asia Standard Time", "Asia/Bangkok"),
    ("Altai Standard Time", "Asia/Barnaul"),
    ("W. Mongolia Standard Time", "Asia/Hovd"),
    ("North Asia Standard Time", "Asia/Krasnoyarsk"),
    ("N. Central Asia Standard Time", "Asia/Novosibirsk"),
    ("Tomsk Standard Time", "Asia/Tomsk"),
    ("China Standard Time", "Asia/Shanghai"),
    ("North Asia East Standard Time", "Asia/Irkutsk"),
    ("Singapore Standard Time", "Asia/Singapore"),
    ("W. Australia Standard Time", "Australia/Perth"),
    ("Taipei Standard Time", "Asia/Taipei"),
    ("Ulaanbaatar Standard Time", "Asia/Ulaanbaatar"),
    ("Aus Central W. Standard Time", "Australia/Eucla"),
    ("Transbaikal Standard Time", "Asia/Chita"),
    ("Tokyo Standard Time", "Asia/Tokyo"),
    ("North Korea Standard Time", "Asia/Pyongyang"),
    ("Korea Standard Time", "Asia/Seoul"),
    ("Yakutsk Standard Time", "Asia/Yakutsk"),
    ("Cen. Australia Standard Time", "Australia/Adelaide"),
    ("AUS Central Standard Time", "Australia/Darwin"),
    ("E. Australia Standard Time", "Australia/Brisbane"),
    ("AUS Eastern Standard Time", "Australia/Sydney"),
    ("West Pacific Standard Time", "Pacific/Port_Moresby"),
    ("Tasmania Standard Time", "Australia/Hobart"),
    ("Vladivostok Standard Time", "Asia/Vladivostok"),
    ("Lord Howe Standard Time", "Australia/Lord_Howe"),
    ("Bougainville Standard Time", "Pacific/Bougainville"),
    ("Russia Time Zone 10", "Asia/Srednekolymsk"),
    ("Magadan Standard Time", "Asia/Magadan"),
    ("Norfolk Standard Time", "Pacific/Norfolk"),
    ("Sakhalin Standard Time", "Asia/Sakhalin"),
    ("Central Pacific Standard Time", "Pacific/Guadalcanal"),
    ("Russia Time Zone 11", "Asia/Kamchatka"),
    ("New Zealand Standard Time", "Pacific/Auckland"),
    ("UTC+12", "Etc/GMT-12"),
    ("Fiji Standard Time", "Pacific/Fiji"),
    ("Kamchatka Standard Time", "Asia/Kamchatka"),
    ("Chatham Islands Standard Time", "Pacific/Chatham"),
    ("UTC+13", "Etc/GMT-13"),
    ("Tonga Standard Time", "Pacific/Tongatapu"),
    ("Samoa Standard Time", "Pacific/Apia"),
    ("Line Islands Standard Time", "Pacific/Kiritimati"),
];

/// IANA names that CLDR lists under a Windows zone besides the primary one above (the common ones).
const IANA_ALIASES: &[(&str, &str)] = &[
    ("Europe/Amsterdam", "W. Europe Standard Time"),
    ("Europe/Rome", "W. Europe Standard Time"),
    ("Europe/Stockholm", "W. Europe Standard Time"),
    ("Europe/Vienna", "W. Europe Standard Time"),
    ("Europe/Zurich", "W. Europe Standard Time"),
    ("Europe/Oslo", "W. Europe Standard Time"),
    ("Europe/Copenhagen", "Romance Standard Time"),
    ("Europe/Brussels", "Romance Standard Time"),
    ("Europe/Madrid", "Romance Standard Time"),
    ("Europe/Prague", "Central Europe Standard Time"),
    ("Europe/Belgrade", "Central Europe Standard Time"),
    ("Europe/Athens", "GTB Standard Time"),
    ("Europe/Helsinki", "FLE Standard Time"),
    ("Europe/Kyiv", "FLE Standard Time"),
    ("Europe/Dublin", "GMT Standard Time"),
    ("Europe/Lisbon", "GMT Standard Time"),
    ("Europe/Kirov", "Russian Standard Time"),
    ("America/Toronto", "Eastern Standard Time"),
    ("America/Detroit", "Eastern Standard Time"),
    ("America/Indiana/Indianapolis", "US Eastern Standard Time"),
    ("America/Vancouver", "Pacific Standard Time"),
    ("America/Edmonton", "Mountain Standard Time"),
    ("America/Winnipeg", "Central Standard Time"),
    ("America/Argentina/Buenos_Aires", "Argentina Standard Time"),
    ("America/Nuuk", "Greenland Standard Time"),
    ("America/Montreal", "Eastern Standard Time"),
    ("Asia/Kolkata", "India Standard Time"),
    ("Asia/Kathmandu", "Nepal Standard Time"),
    ("Asia/Yangon", "Myanmar Standard Time"),
    ("Asia/Hong_Kong", "China Standard Time"),
    ("Asia/Macau", "China Standard Time"),
    ("Asia/Kuala_Lumpur", "Singapore Standard Time"),
    ("Asia/Manila", "Singapore Standard Time"),
    ("Asia/Jakarta", "SE Asia Standard Time"),
    ("Asia/Ho_Chi_Minh", "SE Asia Standard Time"),
    ("Asia/Muscat", "Arabian Standard Time"),
    ("Asia/Kuwait", "Arab Standard Time"),
    ("Asia/Qatar", "Arab Standard Time"),
    ("Asia/Istanbul", "Turkey Standard Time"),
    ("Australia/Melbourne", "AUS Eastern Standard Time"),
    ("Australia/Canberra", "AUS Eastern Standard Time"),
    ("Pacific/Fiji", "Fiji Standard Time"),
    ("Atlantic/Reykjavik", "Greenwich Standard Time"),
    ("Africa/Abidjan", "Greenwich Standard Time"),
    ("Africa/Accra", "Greenwich Standard Time"),
    ("GMT", "UTC"),
    ("Etc/UTC", "UTC"),
    ("Etc/GMT", "UTC"),
    ("UTC", "UTC"),
];

/// The IANA name CLDR gives a Windows zone name, if the table knows it.
pub fn iana_for(windows_name: &str) -> Option<&'static str> {
    WINDOWS_TO_IANA
        .iter()
        .find(|(w, _)| w.eq_ignore_ascii_case(windows_name))
        .map(|(_, i)| *i)
}

/// The Windows zone name of an IANA name, if the table knows it.
pub fn windows_name_for(iana: &str) -> Option<&'static str> {
    WINDOWS_TO_IANA
        .iter()
        .find(|(_, i)| i.eq_ignore_ascii_case(iana))
        .map(|(w, _)| *w)
        .or_else(|| {
            IANA_ALIASES
                .iter()
                .find(|(i, _)| i.eq_ignore_ascii_case(iana))
                .map(|(_, w)| *w)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> PrimitiveDateTime {
        super::super::ics::parse_datetime(text).unwrap().0
    }

    #[test]
    fn every_windows_name_is_unique_and_maps_to_an_iana_name_back() {
        for (w, i) in WINDOWS_TO_IANA {
            assert_eq!(WINDOWS_TO_IANA.iter().filter(|(x, _)| x == w).count(), 1);
            assert_eq!(iana_for(w), Some(*i));
            assert!(windows_name_for(i).is_some(), "no way back for {i}");
        }
        assert_eq!(iana_for("turkey standard time"), Some("Europe/Istanbul"));
        assert_eq!(
            windows_name_for("Europe/Madrid"),
            Some("Romance Standard Time")
        );
        assert_eq!(iana_for("Mars Standard Time"), None);
    }

    #[test]
    fn a_windows_description_becomes_a_zone_that_follows_dst() {
        // W. Europe: bias -60, standard bias 0, daylight bias -60; last Sunday of March 02:00 to October 03:00.
        let zone = zone_from_windows(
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
        .unwrap();
        assert_eq!(zone.offset_at_local(at("20260115T090000")), 3600);
        assert_eq!(zone.offset_at_local(at("20260715T090000")), 7200);
        assert_eq!(zone.offset_at_local(at("20260328T120000")), 3600);
        assert_eq!(zone.offset_at_local(at("20260329T120000")), 7200);
        assert_eq!(zone.offset_at_local(at("20261025T120000")), 3600);
    }

    /// A source that records the years it is asked about and answers with a zone that differs by year.
    struct YearProbe {
        asked: std::sync::Mutex<Vec<i32>>,
    }

    impl ZoneSource for YearProbe {
        fn local(&self, year: i32) -> Option<Zone> {
            self.asked.lock().unwrap().push(year);
            Some(Zone::fixed(year * 10))
        }
        fn windows_zone(&self, _: &str, year: i32) -> Option<Zone> {
            self.asked.lock().unwrap().push(year);
            Some(Zone::fixed(year * 100))
        }
        fn iana_zone(&self, _: &str, year: i32) -> Option<Zone> {
            self.asked.lock().unwrap().push(year);
            Some(Zone::fixed(year * 1000))
        }
    }

    #[test]
    fn the_source_is_asked_for_the_year_of_each_time_not_the_current_year() {
        let cal =
            super::super::ics::parse_calendar(b"BEGIN:VCALENDAR\nVERSION:2.0\nEND:VCALENDAR\n")
                .unwrap();
        let probe = YearProbe {
            asked: std::sync::Mutex::new(Vec::new()),
        };
        let resolver = Resolver::new(&cal, &probe);
        assert_eq!(resolver.local_offset(at("20270601T090000")), 20270);
        assert_eq!(resolver.local_offset(at("20250601T090000")), 20250);
        assert_eq!(
            resolver.zone_offset("Turkey Standard Time", at("20270601T090000")),
            Some(202_700)
        );
        assert_eq!(
            resolver.zone_offset("Turkey Standard Time", at("20250601T090000")),
            Some(202_500)
        );
        // Asking again for a year already seen does not ask the system again.
        let before = probe.asked.lock().unwrap().len();
        assert_eq!(resolver.local_offset(at("20270901T090000")), 20270);
        assert_eq!(probe.asked.lock().unwrap().len(), before);
        let years = probe.asked.lock().unwrap().clone();
        assert!(years.contains(&2027) && years.contains(&2025));
    }

    #[test]
    fn an_iana_name_is_tried_directly_and_a_windows_name_through_the_table() {
        let cal =
            super::super::ics::parse_calendar(b"BEGIN:VCALENDAR\nVERSION:2.0\nEND:VCALENDAR\n")
                .unwrap();
        struct IanaOnly;
        impl ZoneSource for IanaOnly {
            fn local(&self, _: i32) -> Option<Zone> {
                None
            }
            fn windows_zone(&self, _: &str, _: i32) -> Option<Zone> {
                None
            }
            fn iana_zone(&self, name: &str, _: i32) -> Option<Zone> {
                (name == "Europe/Istanbul").then(|| Zone::fixed(3 * 3600))
            }
        }
        let resolver = Resolver::new(&cal, &IanaOnly);
        let when = at("20270601T090000");
        assert_eq!(
            resolver.zone_offset("Europe/Istanbul", when),
            Some(3 * 3600)
        );
        assert_eq!(
            resolver.zone_offset("Turkey Standard Time", when),
            Some(3 * 3600)
        );
        assert_eq!(resolver.zone_offset("Mars/Base", when), None);
    }

    #[test]
    fn a_windows_zone_without_dst_is_fixed_and_garbage_is_refused() {
        let turkey = zone_from_windows(-180, 0, -60, None, None).unwrap();
        assert_eq!(turkey.offset_at_local(at("20260715T090000")), 3 * 3600);
        let broken = Changeover {
            month: 13,
            week: 1,
            weekday: 0,
            hour: 2,
            minute: 0,
        };
        assert!(zone_from_windows(0, 0, -60, Some(broken), Some(broken)).is_none());
        let bad_week = Changeover {
            month: 3,
            week: 9,
            weekday: 0,
            hour: 2,
            minute: 0,
        };
        assert!(zone_from_windows(0, 0, -60, Some(bad_week), Some(bad_week)).is_none());
    }
}
