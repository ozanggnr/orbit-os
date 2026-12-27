//! Safe mode triggers and the crash-loop detector (the project plan §1.5). The boot state is a small JSON
//! file next to the database, never inside it: a broken database must not disable safe mode.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

pub const BOOT_FILE: &str = "boot.json";
/// This many starts without a ready marker, within `CRASH_LOOP_WINDOW_MS`, are a crash loop. The
/// start that completes the count already runs in safe mode.
pub const CRASH_LOOP_STARTS: usize = 3;
pub const CRASH_LOOP_WINDOW_MS: u64 = 60_000;

const BOOT_VERSION: u32 = 1;
/// The file holds a few numbers. Anything bigger is not ours and is not read into memory.
const MAX_BOOT_FILE_BYTES: u64 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SafeModeReason {
    /// `--safe`, also from a second launch.
    Flag,
    /// Shift was held while the app started.
    ShiftKey,
    Hotkey,
    Tray,
    CrashLoop,
    /// The database could not be opened. Settings live in memory until the next start.
    DatabaseFailed,
    /// The database was written by a newer Orbit OS. It is left untouched; settings live in
    /// memory until the app is updated.
    DatabaseTooNew,
}

impl SafeModeReason {
    /// True when settings cannot be stored, so this safe mode cannot be left from the interface.
    pub fn is_database(self) -> bool {
        matches!(self, Self::DatabaseFailed | Self::DatabaseTooNew)
    }
}

/// Something the interface tells the user once, after this start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum StartupNotice {
    /// The old database could not be read. It was kept aside and a new one was started.
    DatabaseRecovered,
}

/// Safe mode at launch, or `None` for a normal start.
pub fn reason_at_launch(
    safe_flag: bool,
    shift_held: bool,
    crash_loop: bool,
) -> Option<SafeModeReason> {
    [
        (safe_flag, SafeModeReason::Flag),
        (shift_held, SafeModeReason::ShiftKey),
        (crash_loop, SafeModeReason::CrashLoop),
    ]
    .into_iter()
    .find_map(|(is_set, reason)| is_set.then_some(reason))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BootState {
    version: u32,
    /// Unix milliseconds of the starts that never became ready.
    starts: Vec<u64>,
}

impl Default for BootState {
    fn default() -> Self {
        Self {
            version: BOOT_VERSION,
            starts: Vec::new(),
        }
    }
}

impl BootState {
    /// Adds a start. Old starts drop out, and so do starts in the future (the clock was set back).
    fn with_start(&self, now_ms: u64) -> Self {
        let oldest = now_ms.saturating_sub(CRASH_LOOP_WINDOW_MS);
        let recent: Vec<u64> = self
            .starts
            .iter()
            .copied()
            .filter(|start| (oldest..=now_ms).contains(start))
            .chain([now_ms])
            .collect();
        let surplus = recent.len().saturating_sub(CRASH_LOOP_STARTS);
        Self {
            version: BOOT_VERSION,
            starts: recent[surplus..].to_vec(),
        }
    }

    fn is_crash_loop(&self) -> bool {
        self.starts.len() >= CRASH_LOOP_STARTS
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BootReport {
    pub crash_loop: bool,
    /// The file could not be read or parsed, and counting started again.
    pub was_reset: bool,
}

/// The boot file. Every write replaces the whole file at once.
#[derive(Debug, Clone)]
pub struct BootFile {
    path: PathBuf,
}

impl BootFile {
    pub fn in_dir(directory: &Path) -> Self {
        Self {
            path: directory.join(BOOT_FILE),
        }
    }

    /// Records a start and says whether the app is in a crash loop. A file that cannot be written
    /// (a full disk, a virus scanner that holds it open) does not change the answer.
    pub fn record_start(&self, now_ms: u64) -> BootReport {
        let (state, was_reset) = match self.read() {
            Ok(state) => (state, false),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (BootState::default(), false),
            Err(_) => (BootState::default(), true),
        };
        let state = state.with_start(now_ms);
        if let Err(error) = self.write(&state) {
            tracing::error!(%error, "this start could not be counted");
        }
        BootReport {
            crash_loop: state.is_crash_loop(),
            was_reset,
        }
    }

    /// The first frame is there: the starts so far were good.
    pub fn mark_ready(&self) -> io::Result<()> {
        self.write(&BootState::default())
    }

    fn read(&self) -> io::Result<BootState> {
        let mut bytes = Vec::new();
        File::open(&self.path)?
            .take(MAX_BOOT_FILE_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BOOT_FILE_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let state: BootState = serde_json::from_slice(&bytes)?;
        if state.version != BOOT_VERSION {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(state)
    }

    fn write(&self, state: &BootState) -> io::Result<()> {
        if let Some(directory) = self.path.parent() {
            fs::create_dir_all(directory)?;
        }
        let temporary = self.path.with_extension("json.tmp");
        let mut file = File::create(&temporary)?;
        file.write_all(&serde_json::to_vec(state)?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: u64 = 1_800_000_000_000;

    fn boot_file() -> (tempfile::TempDir, BootFile) {
        let directory = tempfile::tempdir().unwrap();
        let file = BootFile::in_dir(directory.path());
        (directory, file)
    }

    #[test]
    fn a_file_that_cannot_be_written_does_not_hide_a_crash_loop() {
        let (directory, file) = boot_file();
        file.record_start(T0);
        file.record_start(T0 + 1);
        fs::create_dir(directory.path().join("boot.json.tmp")).unwrap();
        assert!(file.record_start(T0 + 2).crash_loop);
    }

    fn crash_loop_at(file: &BootFile, now_ms: u64) -> bool {
        file.record_start(now_ms).crash_loop
    }

    #[test]
    fn the_third_start_within_a_minute_is_a_crash_loop() {
        let (_directory, file) = boot_file();
        assert!(!crash_loop_at(&file, T0));
        assert!(!crash_loop_at(&file, T0 + 20_000));
        assert!(crash_loop_at(&file, T0 + CRASH_LOOP_WINDOW_MS));
        // Safe mode itself did not become ready either: stay in safe mode.
        assert!(crash_loop_at(&file, T0 + CRASH_LOOP_WINDOW_MS + 1));
    }

    #[test]
    fn slow_restarts_are_not_a_crash_loop() {
        let (_directory, file) = boot_file();
        for start in 0..6 {
            assert!(!crash_loop_at(&file, T0 + start * 31_000));
        }
    }

    #[test]
    fn a_ready_marker_clears_the_count() {
        let (_directory, file) = boot_file();
        crash_loop_at(&file, T0);
        crash_loop_at(&file, T0 + 1);
        file.mark_ready().unwrap();
        assert!(!crash_loop_at(&file, T0 + 2));
        assert!(!crash_loop_at(&file, T0 + 3));
        assert!(crash_loop_at(&file, T0 + 4));
    }

    #[test]
    fn starts_in_the_future_do_not_count() {
        let (_directory, file) = boot_file();
        crash_loop_at(&file, T0 + 1_000_000);
        crash_loop_at(&file, T0 + 1_000_001);
        assert!(!crash_loop_at(&file, T0));
    }

    #[test]
    fn a_corrupt_file_is_reset_and_reported() {
        let huge = format!("{{\"version\":1,\"starts\":[{}1]}}", "1,".repeat(5000));
        for content in [
            "",
            "{",
            "null",
            "{\"version\":9,\"starts\":[]}",
            "{\"version\":1,\"starts\":[-1]}",
            "{\"version\":1,\"starts\":[],\"extra\":1}",
            huge.as_str(),
        ] {
            let (directory, file) = boot_file();
            fs::write(directory.path().join(BOOT_FILE), content).unwrap();
            let report = file.record_start(T0);
            let reset = BootReport {
                crash_loop: false,
                was_reset: true,
            };
            assert_eq!(report, reset, "{content:.40}");
            assert!(!file.record_start(T0 + 1).was_reset);
            assert!(crash_loop_at(&file, T0 + 2));
        }
    }

    #[test]
    fn a_missing_file_or_directory_is_a_normal_first_start() {
        let directory = tempfile::tempdir().unwrap();
        let data = directory.path().join("new");
        let report = BootFile::in_dir(&data).record_start(T0);
        assert!(!report.was_reset && !report.crash_loop);
        let names: Vec<_> = fs::read_dir(&data)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [BOOT_FILE], "no temporary file is left behind");
    }

    #[test]
    fn the_explicit_triggers_win_over_the_detector() {
        use SafeModeReason::*;
        assert_eq!(reason_at_launch(false, false, false), None);
        assert_eq!(reason_at_launch(true, true, true), Some(Flag));
        assert_eq!(reason_at_launch(false, true, true), Some(ShiftKey));
        assert_eq!(reason_at_launch(false, false, true), Some(CrashLoop));
    }
}
