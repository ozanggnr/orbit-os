//! Windows counters for the island's Widgets tab: cumulative CPU ticks, physical memory, free space of the
//! system drive, uptime and the battery. Every call is a plain read; nothing is changed and nothing is logged.
#![deny(clippy::undocumented_unsafe_blocks)]

use windows::core::PCWSTR;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;

use crate::widgets::{RawBattery, RawStats, StatsSource, WidgetsError};

pub struct SystemStats;

const BATTERY_FLAG_CHARGING: u8 = 8;
const BATTERY_FLAG_NONE: u8 = 128;
const BATTERY_FLAG_UNKNOWN: u8 = 255;
const PERCENT_UNKNOWN: u8 = 255;
const AC_ONLINE: u8 = 1;

fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

fn cpu_ticks() -> Result<(u64, u64), WidgetsError> {
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: the three out parameters are locals that live for the call.
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }
        .map_err(|_| WidgetsError::ReadFailed)?;
    // Kernel time already contains the idle time.
    Ok((ticks(idle), ticks(kernel) + ticks(user)))
}

fn memory() -> Result<(u64, u64), WidgetsError> {
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..MEMORYSTATUSEX::default()
    };
    // SAFETY: `status` is a local with its length field set, as the call requires.
    unsafe { GlobalMemoryStatusEx(&mut status) }.map_err(|_| WidgetsError::ReadFailed)?;
    Ok((status.ullTotalPhys, status.ullAvailPhys))
}

/// Free and total bytes of the drive Windows runs from. Failure leaves both at zero.
fn system_drive() -> (u64, u64) {
    let root = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
    let wide: Vec<u16> = format!("{root}\\")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: `wide` is NUL-terminated and outlives the call; the out parameters are locals.
    let read = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free),
            Some(&mut total),
            None,
        )
    };
    if read.is_ok() {
        (free, total)
    } else {
        (0, 0)
    }
}

fn battery() -> Option<RawBattery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a local that lives for the call.
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    if status.BatteryFlag == BATTERY_FLAG_NONE || status.BatteryFlag == BATTERY_FLAG_UNKNOWN {
        return None;
    }
    Some(RawBattery {
        percent: (status.BatteryLifePercent != PERCENT_UNKNOWN)
            .then_some(status.BatteryLifePercent.min(100)),
        on_ac: status.ACLineStatus == AC_ONLINE,
        charging: status.BatteryFlag & BATTERY_FLAG_CHARGING != 0,
    })
}

impl StatsSource for SystemStats {
    fn available(&self) -> bool {
        true
    }

    fn read(&self) -> Result<RawStats, WidgetsError> {
        let (cpu_idle, cpu_total) = cpu_ticks()?;
        let (mem_total, mem_available) = memory()?;
        let (disk_free, disk_total) = system_drive();
        Ok(RawStats {
            cpu_idle,
            cpu_total,
            mem_total,
            mem_available,
            disk_total,
            disk_free,
            // SAFETY: no arguments.
            uptime_secs: unsafe { GetTickCount64() } / 1000,
            battery: battery(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read-only check on the real machine, run by hand: prints rounded numbers and nothing else.
    #[test]
    #[ignore = "reads the real system; run by hand"]
    fn real_read_is_plausible() {
        let raw = SystemStats.read().expect("read");
        assert!(raw.mem_total > 0 && raw.mem_available <= raw.mem_total);
        assert!(raw.cpu_total >= raw.cpu_idle);
        println!(
            "memory {} MiB, disk free {} GiB of {} GiB, uptime {} s, battery {}",
            raw.mem_total >> 20,
            raw.disk_free >> 30,
            raw.disk_total >> 30,
            raw.uptime_secs,
            raw.battery.is_some()
        );
    }
}
