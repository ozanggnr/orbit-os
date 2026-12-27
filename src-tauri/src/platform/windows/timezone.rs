//! Time-zone rules from the operating system, for calendar feeds (UI-7b, ADR-0037).
//!
//! Windows knows the rules of every zone by its Windows name, and the viewer's own zone. The feeds code turns
//! them into a [`Zone`]. The rules are read for the year of the event being converted, so an event next year
//! or last year follows the daylight-saving dates of its own year. Windows keeps rules for years back to the
//! zone's registry history; a year it has no data for gets the nearest year it does have.
#![deny(clippy::undocumented_unsafe_blocks)]

use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::Time::{
    GetDynamicTimeZoneInformation, GetTimeZoneInformationForYear, DYNAMIC_TIME_ZONE_INFORMATION,
    TIME_ZONE_INFORMATION,
};

use crate::feeds::tz::Zone;
use crate::feeds::zones::{zone_from_windows, Changeover, ZoneSource};

pub struct WindowsZones;

fn changeover(at: &SYSTEMTIME) -> Option<Changeover> {
    // Month 0 means "no changeover"; a year other than 0 means a one-off absolute date, which a yearly rule
    // cannot express, so it is read as "no changeover" too.
    if at.wMonth == 0 || at.wYear != 0 {
        return None;
    }
    Some(Changeover {
        month: u8::try_from(at.wMonth).ok()?,
        week: u8::try_from(at.wDay).ok()?,
        weekday: u8::try_from(at.wDayOfWeek).ok()?,
        hour: u8::try_from(at.wHour).ok()?,
        minute: u8::try_from(at.wMinute).ok()?,
    })
}

fn zone_of(info: &TIME_ZONE_INFORMATION) -> Option<Zone> {
    zone_from_windows(
        info.Bias,
        info.StandardBias,
        info.DaylightBias,
        changeover(&info.StandardDate),
        changeover(&info.DaylightDate),
    )
}

fn for_year(dynamic: &DYNAMIC_TIME_ZONE_INFORMATION, year: i32) -> Option<Zone> {
    let mut info = TIME_ZONE_INFORMATION::default();
    let year = u16::try_from(year.clamp(1601, 30827)).ok()?;
    // SAFETY: both pointers refer to live, properly sized structures owned by this stack frame.
    unsafe { GetTimeZoneInformationForYear(year, Some(dynamic), &mut info) }.ok()?;
    zone_of(&info)
}

impl ZoneSource for WindowsZones {
    fn local(&self, year: i32) -> Option<Zone> {
        let mut dynamic = DYNAMIC_TIME_ZONE_INFORMATION::default();
        // SAFETY: the pointer refers to a live structure owned by this stack frame.
        let kind = unsafe { GetDynamicTimeZoneInformation(&mut dynamic) };
        // TIME_ZONE_ID_INVALID is u32::MAX.
        if kind == u32::MAX {
            return None;
        }
        for_year(&dynamic, year)
    }

    fn windows_zone(&self, windows_name: &str, year: i32) -> Option<Zone> {
        let mut dynamic = DYNAMIC_TIME_ZONE_INFORMATION::default();
        let wide: Vec<u16> = windows_name.encode_utf16().collect();
        if wide.is_empty() || wide.len() >= dynamic.TimeZoneKeyName.len() {
            return None;
        }
        dynamic.TimeZoneKeyName[..wide.len()].copy_from_slice(&wide);
        for_year(&dynamic, year)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feeds::ics::parse_datetime;

    fn at(text: &str) -> time::PrimitiveDateTime {
        parse_datetime(text).expect("test time").0
    }

    #[test]
    fn the_operating_system_resolves_a_named_zone_and_refuses_an_unknown_one() {
        let berlin = WindowsZones
            .windows_zone("W. Europe Standard Time", 2026)
            .expect("W. Europe is built into Windows");
        assert_eq!(berlin.offset_at_local(at("20260115T090000")), 3600);
        assert_eq!(berlin.offset_at_local(at("20260715T090000")), 7200);
        let istanbul = WindowsZones
            .windows_zone("Turkey Standard Time", 2026)
            .expect("Turkey is built into Windows");
        assert_eq!(istanbul.offset_at_local(at("20260715T090000")), 3 * 3600);
        assert!(WindowsZones
            .windows_zone("Mars Standard Time", 2026)
            .is_none());
        assert!(WindowsZones.local(2026).is_some());
    }

    #[test]
    fn the_rules_are_read_for_the_year_asked_not_the_current_year() {
        // Turkey ended daylight saving in 2016 and has kept UTC+3 since; before that it followed the EU
        // calendar. Windows knows both, so the same zone answers differently by year.
        let istanbul_2014 = WindowsZones
            .windows_zone("Turkey Standard Time", 2014)
            .expect("Turkey is built into Windows");
        assert_eq!(
            istanbul_2014.offset_at_local(at("20140715T090000")),
            3 * 3600
        );
        assert_eq!(
            istanbul_2014.offset_at_local(at("20140115T090000")),
            2 * 3600
        );
        let istanbul_2030 = WindowsZones
            .windows_zone("Turkey Standard Time", 2030)
            .expect("Turkey is built into Windows");
        assert_eq!(
            istanbul_2030.offset_at_local(at("20300115T090000")),
            3 * 3600
        );
        // Next year and last year across a daylight-saving change in a zone that has one.
        let next = WindowsZones
            .windows_zone("W. Europe Standard Time", 2027)
            .expect("W. Europe is built into Windows");
        assert_eq!(next.offset_at_local(at("20270327T120000")), 3600);
        assert_eq!(next.offset_at_local(at("20270328T120000")), 7200);
    }
}
