//! Time-zone rules from the Linux system, for calendar feeds (UI-7b, ADR-0037).
//!
//! A floating time (no zone) means the viewer's own zone, and an event whose zone the feed names but does not
//! define needs that zone's rules. Both come from the system's zone files, read the way the C library reads
//! them: `TZ` first (a zone name, or a POSIX rule string such as `CET-1CEST,M3.5.0,M10.5.0/3`), then
//! `/etc/localtime`. The files are parsed by `feeds::tzif`, for the year of the time being converted.
//!
//! The only files read are `/etc/localtime` and files below the zone-file folders, by a name checked first: a
//! zone name comes from a calendar feed and is untrusted, so it may not climb out of the folder. Nothing is
//! logged and no file is written.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::feeds::tz::Zone;
use crate::feeds::tzif::{zone_from_posix_tz, zone_from_tzif, MAX_ZONE_FILE_BYTES};
use crate::feeds::zones::ZoneSource;

const LOCALTIME: &str = "/etc/localtime";
const ZONE_DIRS: [&str; 3] = [
    "/usr/share/zoneinfo",
    "/usr/lib/zoneinfo",
    "/usr/share/lib/zoneinfo",
];
const MAX_NAME_LEN: usize = 64;

pub struct LinuxZones {
    /// The value of `TZ`, if it is set.
    tz: Option<String>,
    localtime: PathBuf,
    zone_dirs: Vec<PathBuf>,
}

impl LinuxZones {
    pub fn from_environment() -> Self {
        Self::new(
            std::env::var("TZ").ok(),
            PathBuf::from(LOCALTIME),
            ZONE_DIRS.iter().map(PathBuf::from).collect(),
        )
    }

    pub fn new(tz: Option<String>, localtime: PathBuf, zone_dirs: Vec<PathBuf>) -> Self {
        Self {
            tz,
            localtime,
            zone_dirs,
        }
    }

    fn zone_file(&self, name: &str, year: i32) -> Option<Zone> {
        if !is_safe_name(name) {
            return None;
        }
        self.zone_dirs
            .iter()
            .find_map(|dir| zone_at(&dir.join(name), year))
    }
}

/// A name like `Europe/Berlin` or `America/Port-au-Prince`: letters, digits and `_+-` in segments joined by
/// `/`, with no empty or dot segment and no leading slash.
fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && name.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
        })
}

/// Reads one zone file, refusing anything that is not a regular file of a sensible size.
fn zone_at(path: &Path, year: i32) -> Option<Zone> {
    let file = fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_ZONE_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    zone_from_tzif(&bytes, year)
}

impl ZoneSource for LinuxZones {
    fn local(&self, year: i32) -> Option<Zone> {
        match self.tz.as_deref() {
            // Unset: the system zone. Set but empty means UTC, as the C library reads it.
            None => zone_at(&self.localtime, year),
            Some("") => None,
            Some(value) => {
                let value = value.strip_prefix(':').unwrap_or(value);
                self.zone_file(value, year)
                    .or_else(|| zone_from_posix_tz(value, year))
            }
        }
    }

    /// The zone files are named the IANA way; Windows names reach this source through the table in
    /// `feeds::zones` and `iana_zone`.
    fn windows_zone(&self, _: &str, _: i32) -> Option<Zone> {
        None
    }

    fn iana_zone(&self, iana_name: &str, year: i32) -> Option<Zone> {
        self.zone_file(iana_name, year)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feeds::ics::parse_datetime;

    fn at(text: &str) -> time::PrimitiveDateTime {
        parse_datetime(text).expect("test time").0
    }

    /// A version 2 zone file with no stored changes: one fixed type and a footer rule.
    fn zone_file_bytes(offset: i32, footer: &str) -> Vec<u8> {
        let header = |kinds: usize| {
            let mut h = b"TZif2".to_vec();
            h.extend([0u8; 15]);
            for n in [0usize, 0, 0, 0, kinds, 1] {
                h.extend((n as u32).to_be_bytes());
            }
            h
        };
        let mut out = header(1);
        out.extend(offset.to_be_bytes());
        out.extend([0, 0, 0]);
        out.extend(header(1));
        out.extend(offset.to_be_bytes());
        out.extend([0, 0, 0]);
        out.extend(format!("\n{footer}\n").bytes());
        out
    }

    struct Fixture {
        dir: tempfile::TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir_all(dir.path().join("zoneinfo/Europe")).unwrap();
            fs::write(
                dir.path().join("zoneinfo/Europe/Berlin"),
                zone_file_bytes(3600, "CET-1CEST,M3.5.0,M10.5.0/3"),
            )
            .unwrap();
            fs::write(
                dir.path().join("localtime"),
                zone_file_bytes(-18000, "EST5EDT,M3.2.0,M11.1.0"),
            )
            .unwrap();
            // A file outside the zone folder that a hostile name must not reach.
            fs::write(
                dir.path().join("secret"),
                zone_file_bytes(7 * 3600, "<+07>-7"),
            )
            .unwrap();
            Self { dir }
        }

        fn zones(&self, tz: Option<&str>) -> LinuxZones {
            LinuxZones::new(
                tz.map(str::to_owned),
                self.dir.path().join("localtime"),
                vec![self.dir.path().join("zoneinfo")],
            )
        }
    }

    #[test]
    fn a_floating_time_is_in_the_system_zone_not_utc() {
        let fx = Fixture::new();
        let zone = fx.zones(None).local(2027).expect("/etc/localtime is read");
        assert_eq!(zone.offset_at_local(at("20270115T090000")), -5 * 3600);
        assert_eq!(zone.offset_at_local(at("20270715T090000")), -4 * 3600);
    }

    #[test]
    fn tz_wins_over_the_system_zone_as_a_name_or_as_rules() {
        let fx = Fixture::new();
        let named = fx.zones(Some("Europe/Berlin")).local(2027).unwrap();
        assert_eq!(named.offset_at_local(at("20270115T090000")), 3600);
        assert_eq!(named.offset_at_local(at("20270715T090000")), 7200);
        let colon = fx.zones(Some(":Europe/Berlin")).local(2027).unwrap();
        assert_eq!(colon.offset_at_local(at("20270715T090000")), 7200);
        let rules = fx
            .zones(Some("EET-2EEST,M3.5.0/3,M10.5.0/4"))
            .local(2027)
            .unwrap();
        assert_eq!(rules.offset_at_local(at("20270115T090000")), 7200);
        assert_eq!(rules.offset_at_local(at("20270715T090000")), 10800);
    }

    #[test]
    fn an_empty_or_unreadable_tz_reads_as_utc_and_a_missing_file_is_none() {
        let fx = Fixture::new();
        assert!(fx.zones(Some("")).local(2027).is_none());
        assert!(fx.zones(Some("No/Such_Zone")).local(2027).is_none());
        let gone = LinuxZones::new(None, fx.dir.path().join("absent"), vec![]);
        assert!(gone.local(2027).is_none());
    }

    #[test]
    fn a_named_feed_zone_is_found_but_a_hostile_name_is_refused() {
        let fx = Fixture::new();
        let zones = fx.zones(None);
        let berlin = zones.iana_zone("Europe/Berlin", 2027).unwrap();
        assert_eq!(berlin.offset_at_local(at("20270715T090000")), 7200);
        for hostile in [
            "../secret",
            "Europe/../../secret",
            "/etc/passwd",
            "Europe//Berlin",
            ".hidden",
            "Europe/Berlin\0",
            "",
        ] {
            assert!(zones.iana_zone(hostile, 2027).is_none(), "{hostile:?}");
        }
        assert!(zones.iana_zone(&"A".repeat(200), 2027).is_none());
        // A directory is not a zone file.
        assert!(zones.iana_zone("Europe", 2027).is_none());
    }
}
