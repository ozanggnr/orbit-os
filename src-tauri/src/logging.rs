//! Log file: `orbit.log` in the app data directory, at most 1 MB, with the two previous files
//! kept as `orbit.log.1` and `orbit.log.2`. So the logs never take more than 3 MB. INFO and above
//! for the app's own lines, WARN and above for libraries.
//! Never log secrets, file contents, message contents or user text.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use tracing::Level;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::Layer;

pub const LOG_DIRECTORY: &str = "logs";
const LOG_FILE: &str = "orbit.log";
/// One file never grows past this (checked before each line).
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// The current file plus its predecessors.
pub const FILES_KEPT: usize = 3;

struct Files {
    directory: PathBuf,
    max_bytes: u64,
    kept: usize,
    file: Option<File>,
    written: u64,
}

impl Files {
    fn path(&self, index: usize) -> PathBuf {
        if index == 0 {
            self.directory.join(LOG_FILE)
        } else {
            self.directory.join(format!("{LOG_FILE}.{index}"))
        }
    }

    fn open(&mut self) -> io::Result<&mut File> {
        if self.file.is_none() {
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.path(0))?;
            self.written = file.metadata().map_or(0, |meta| meta.len());
            self.file = Some(file);
        }
        self.file
            .as_mut()
            .ok_or_else(|| io::Error::other("the log file is not open"))
    }

    /// `orbit.log` becomes `.1`, `.1` becomes `.2`, and the oldest goes. A failure is not fatal:
    /// the current file just keeps growing until the next try.
    fn rotate(&mut self) {
        self.file = None;
        let _ = fs::remove_file(self.path(self.kept - 1));
        for index in (0..self.kept - 1).rev() {
            if self.path(index).exists() {
                if let Err(error) = fs::rename(self.path(index), self.path(index + 1)) {
                    tracing::warn!(%error, "the log could not be rotated");
                    return;
                }
            }
        }
        self.written = 0;
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.open()?;
        if self.written > 0 && self.written + bytes.len() as u64 > self.max_bytes {
            self.rotate();
        }
        let file = self.open()?;
        file.write_all(bytes)?;
        self.written += bytes.len() as u64;
        Ok(bytes.len())
    }
}

/// A size-limited log file that tracing writes through.
#[derive(Clone)]
pub struct RotatingLog {
    files: Arc<Mutex<Files>>,
}

impl RotatingLog {
    pub fn new(directory: &Path, max_bytes: u64, kept: usize) -> Self {
        Self {
            files: Arc::new(Mutex::new(Files {
                directory: directory.to_owned(),
                max_bytes,
                kept: kept.max(2),
                file: None,
                written: 0,
            })),
        }
    }
}

impl Write for RotatingLog {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for RotatingLog {
    type Writer = Self;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// The layer that writes to `directory`, with the filter described at the top of this file.
pub fn file_layer<S>(directory: &Path, max_bytes: u64) -> impl Layer<S>
where
    S: tracing::Subscriber + for<'span> tracing_subscriber::registry::LookupSpan<'span>,
{
    // Libraries only report problems. Their INFO lines could contain anything.
    let filter = Targets::new()
        .with_default(Level::WARN)
        .with_target(env!("CARGO_CRATE_NAME"), Level::INFO);
    tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(RotatingLog::new(directory, max_bytes, FILES_KEPT))
        .with_filter(filter)
}

/// Removes the daily files (`orbit.2026-12-01.log`) of the builds before size rotation.
fn remove_daily_logs(directory: &Path) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_daily = name
            .strip_prefix("orbit.")
            .and_then(|rest| rest.strip_suffix(".log"))
            .is_some_and(|date| {
                date.len() == 10 && date.bytes().all(|b| b.is_ascii_digit() || b == b'-')
            });
        if is_daily {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Never fails: an app without a log is better than no app.
pub fn start(directory: &Path) {
    if fs::create_dir_all(directory).is_err() {
        return;
    }
    remove_daily_logs(directory);
    if tracing_subscriber::registry()
        .with(file_layer(directory, MAX_FILE_BYTES))
        .try_init()
        .is_ok()
    {
        log_panics();
    }
}

/// Logs where a panic happened, but not its message, which can contain data.
fn log_panics() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info.location().map(ToString::to_string);
        tracing::error!(location, "panic");
        default_hook(info);
    }));
}

#[cfg(test)]
#[path = "logging_tests.rs"]
mod tests;
