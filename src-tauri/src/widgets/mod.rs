//! System numbers for the island's Widgets tab (UI-3b, ADR-0035): CPU, memory, free disk space, uptime and the
//! battery. Nothing here runs on its own. The island asks for a sample once a second while the tab is on screen,
//! and every question is answered from a fresh read, so a hidden tab costs nothing. The system source sits
//! behind a trait; tests use a fake.
//!
//! No network, no weather, no process or file names: only counters.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;

#[cfg(any(not(windows), test))]
mod unsupported;

/// A gap longer than this between two samples means the tab was away, so the CPU figure starts over.
const CPU_STALE_AFTER: Duration = Duration::from_secs(5);
const BYTES_PER_MIB: u64 = 1 << 20;
const BYTES_PER_GIB: u64 = 1 << 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WidgetsError {
    #[error("system numbers are not available here")]
    Unavailable,
    #[error("the system did not answer")]
    ReadFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawBattery {
    /// `None` when Windows does not know the charge.
    pub percent: Option<u8>,
    pub on_ac: bool,
    pub charging: bool,
}

/// Counters as the system reports them. CPU times are cumulative ticks, so a percentage needs two reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawStats {
    pub cpu_idle: u64,
    pub cpu_total: u64,
    pub mem_total: u64,
    pub mem_available: u64,
    pub disk_total: u64,
    pub disk_free: u64,
    pub uptime_secs: u64,
    pub battery: Option<RawBattery>,
}

pub trait StatsSource: Send + Sync {
    fn available(&self) -> bool;
    fn read(&self) -> Result<RawStats, WidgetsError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WidgetBattery {
    pub percent: Option<u8>,
    pub charging: bool,
    pub on_ac: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WidgetStats {
    /// `false` on platforms without system numbers; every other field is then zero or empty.
    pub available: bool,
    /// `None` on the first sample after the tab opened, because a percentage needs two reads.
    pub cpu_percent: Option<u8>,
    pub memory_percent: u8,
    pub memory_used_mib: u32,
    pub memory_total_mib: u32,
    pub disk_free_gib: u32,
    pub disk_total_gib: u32,
    pub uptime_secs: u32,
    /// `None` on a machine without a battery.
    pub battery: Option<WidgetBattery>,
}

impl WidgetStats {
    pub const fn unavailable() -> Self {
        Self {
            available: false,
            cpu_percent: None,
            memory_percent: 0,
            memory_used_mib: 0,
            memory_total_mib: 0,
            disk_free_gib: 0,
            disk_total_gib: 0,
            uptime_secs: 0,
            battery: None,
        }
    }
}

/// Share of busy time between two reads of the cumulative idle and total ticks.
pub fn cpu_percent(previous: (u64, u64), now: (u64, u64)) -> Option<u8> {
    let idle = now.0.checked_sub(previous.0)?;
    let total = now.1.checked_sub(previous.1)?;
    if total == 0 || idle > total {
        return None;
    }
    let busy = total - idle;
    Some(((busy * 100 + total / 2) / total).min(100) as u8)
}

fn percent_of(part: u64, whole: u64) -> u8 {
    if whole == 0 {
        return 0;
    }
    ((part * 100 + whole / 2) / whole).min(100) as u8
}

fn clamp_u32(value: u64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

struct Previous {
    ticks: (u64, u64),
    at: Instant,
}

pub struct WidgetsSampler {
    source: Arc<dyn StatsSource>,
    previous: Mutex<Option<Previous>>,
}

impl WidgetsSampler {
    pub fn new(source: Arc<dyn StatsSource>) -> Self {
        Self {
            source,
            previous: Mutex::new(None),
        }
    }

    /// The real source of this platform.
    pub fn system() -> Self {
        #[cfg(windows)]
        let source: Arc<dyn StatsSource> = Arc::new(crate::platform::windows::stats::SystemStats);
        #[cfg(not(windows))]
        let source: Arc<dyn StatsSource> = Arc::new(unsupported::NoStats);
        Self::new(source)
    }

    /// One fresh read. The only state kept is the last CPU tick pair, to turn ticks into a percentage.
    pub fn sample(&self, now: Instant) -> Result<WidgetStats, WidgetsError> {
        if !self.source.available() {
            return Ok(WidgetStats::unavailable());
        }
        let raw = self.source.read()?;
        let ticks = (raw.cpu_idle, raw.cpu_total);
        let mut guard = self.previous.lock().unwrap_or_else(PoisonError::into_inner);
        let cpu = guard
            .as_ref()
            .filter(|earlier| now.saturating_duration_since(earlier.at) <= CPU_STALE_AFTER)
            .and_then(|earlier| cpu_percent(earlier.ticks, ticks));
        *guard = Some(Previous { ticks, at: now });
        drop(guard);
        let used = raw.mem_total.saturating_sub(raw.mem_available);
        Ok(WidgetStats {
            available: true,
            cpu_percent: cpu,
            memory_percent: percent_of(used, raw.mem_total),
            memory_used_mib: clamp_u32(used / BYTES_PER_MIB),
            memory_total_mib: clamp_u32(raw.mem_total / BYTES_PER_MIB),
            disk_free_gib: clamp_u32(raw.disk_free / BYTES_PER_GIB),
            disk_total_gib: clamp_u32(raw.disk_total / BYTES_PER_GIB),
            uptime_secs: clamp_u32(raw.uptime_secs),
            battery: raw.battery.map(|b| WidgetBattery {
                percent: b.percent,
                charging: b.charging,
                on_ac: b.on_ac,
            }),
        })
    }

    /// Forgets the CPU baseline. The island calls it when the tab goes away.
    pub fn reset(&self) {
        *self.previous.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// Returns the queued reads one by one and counts how often it was asked.
    struct FakeStats {
        reads: Mutex<Vec<RawStats>>,
        asked: AtomicUsize,
    }

    impl FakeStats {
        fn new(reads: Vec<RawStats>) -> Arc<Self> {
            Arc::new(Self {
                reads: Mutex::new(reads),
                asked: AtomicUsize::new(0),
            })
        }
    }

    impl StatsSource for FakeStats {
        fn available(&self) -> bool {
            true
        }
        fn read(&self) -> Result<RawStats, WidgetsError> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            let mut reads = self.reads.lock().unwrap();
            if reads.len() > 1 {
                Ok(reads.remove(0))
            } else {
                reads.first().copied().ok_or(WidgetsError::ReadFailed)
            }
        }
    }

    fn raw(idle: u64, total: u64) -> RawStats {
        RawStats {
            cpu_idle: idle,
            cpu_total: total,
            mem_total: 16 * BYTES_PER_GIB,
            mem_available: 4 * BYTES_PER_GIB,
            disk_total: 500 * BYTES_PER_GIB,
            disk_free: 125 * BYTES_PER_GIB,
            uptime_secs: 3_700,
            battery: Some(RawBattery {
                percent: Some(81),
                on_ac: false,
                charging: false,
            }),
        }
    }

    #[test]
    fn cpu_is_the_busy_share_between_two_reads() {
        assert_eq!(cpu_percent((100, 200), (150, 300)), Some(50));
        assert_eq!(cpu_percent((0, 0), (0, 100)), Some(100));
        assert_eq!(cpu_percent((0, 0), (100, 100)), Some(0));
    }

    #[test]
    fn cpu_gives_no_number_for_a_zero_or_backwards_interval() {
        assert_eq!(cpu_percent((100, 200), (100, 200)), None);
        assert_eq!(cpu_percent((100, 200), (90, 300)), None);
        assert_eq!(cpu_percent((100, 200), (400, 300)), None);
    }

    #[test]
    fn the_first_sample_has_no_cpu_figure_and_the_second_has() {
        let sampler = WidgetsSampler::new(FakeStats::new(vec![raw(0, 0), raw(50, 100)]));
        let start = Instant::now();
        let first = sampler.sample(start).unwrap();
        assert_eq!(first.cpu_percent, None);
        let second = sampler.sample(start + Duration::from_secs(1)).unwrap();
        assert_eq!(second.cpu_percent, Some(50));
    }

    #[test]
    fn memory_disk_uptime_and_battery_are_reported() {
        let sampler = WidgetsSampler::new(FakeStats::new(vec![raw(0, 0)]));
        let stats = sampler.sample(Instant::now()).unwrap();
        assert_eq!(stats.memory_percent, 75);
        assert_eq!(stats.memory_used_mib, 12 * 1024);
        assert_eq!(stats.memory_total_mib, 16 * 1024);
        assert_eq!((stats.disk_free_gib, stats.disk_total_gib), (125, 500));
        assert_eq!(stats.uptime_secs, 3_700);
        assert_eq!(stats.battery.and_then(|b| b.percent), Some(81));
    }

    #[test]
    fn a_machine_without_a_battery_reports_none() {
        let mut desktop = raw(0, 0);
        desktop.battery = None;
        let sampler = WidgetsSampler::new(FakeStats::new(vec![desktop]));
        assert_eq!(sampler.sample(Instant::now()).unwrap().battery, None);
    }

    #[test]
    fn a_long_gap_starts_the_cpu_figure_over() {
        let sampler = WidgetsSampler::new(FakeStats::new(vec![raw(0, 0), raw(50, 100)]));
        let start = Instant::now();
        sampler.sample(start).unwrap();
        let later = sampler
            .sample(start + CPU_STALE_AFTER + Duration::from_secs(1))
            .unwrap();
        assert_eq!(
            later.cpu_percent, None,
            "the tab was away; the old baseline is not used"
        );
    }

    #[test]
    fn reset_forgets_the_baseline() {
        let sampler = WidgetsSampler::new(FakeStats::new(vec![raw(0, 0), raw(50, 100)]));
        let start = Instant::now();
        sampler.sample(start).unwrap();
        sampler.reset();
        assert_eq!(
            sampler
                .sample(start + Duration::from_secs(1))
                .unwrap()
                .cpu_percent,
            None
        );
    }

    #[test]
    fn nothing_is_read_on_its_own_only_when_asked() {
        let fake = FakeStats::new(vec![raw(0, 0)]);
        let _sampler = WidgetsSampler::new(Arc::clone(&fake) as Arc<dyn StatsSource>);
        assert_eq!(fake.asked.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn an_unsupported_platform_answers_unavailable_without_reading() {
        let sampler = WidgetsSampler::new(Arc::new(unsupported::NoStats));
        assert_eq!(
            sampler.sample(Instant::now()).unwrap(),
            WidgetStats::unavailable()
        );
    }

    #[test]
    fn a_failed_read_is_an_error_not_zeroes() {
        let sampler = WidgetsSampler::new(FakeStats::new(vec![]));
        assert_eq!(
            sampler.sample(Instant::now()),
            Err(WidgetsError::ReadFailed)
        );
    }
}
