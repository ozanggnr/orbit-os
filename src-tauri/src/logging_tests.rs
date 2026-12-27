use std::fs;
use std::path::Path;

use tracing_subscriber::layer::SubscriberExt;

use super::*;
use crate::core::tests::core_with;
use crate::providers::fake::{Behavior, FakeProvider};
use crate::providers::ProviderId;
use crate::store::open::{open_safely, OpenPolicy};
use crate::store::Db;

fn log_text(directory: &Path) -> String {
    let mut names: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
        .iter()
        .map(|name| fs::read_to_string(directory.join(name)).unwrap())
        .collect()
}

fn names(directory: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn own_info_lines_reach_the_file_and_library_info_lines_do_not() {
    let directory = tempfile::tempdir().unwrap();
    let subscriber =
        tracing_subscriber::registry().with(file_layer(directory.path(), MAX_FILE_BYTES));
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!("own line");
        tracing::info!(target: "some_library", "library line");
        tracing::warn!(target: "some_library", "library warning");
    });

    let text = log_text(directory.path());
    assert!(text.contains("own line"));
    assert!(text.contains("library warning"));
    assert!(!text.contains("library line"));
}

#[test]
fn the_log_rolls_over_at_the_size_limit_and_keeps_three_files() {
    let directory = tempfile::tempdir().unwrap();
    let mut log = RotatingLog::new(directory.path(), 100, 3);
    for round in 0..12_u8 {
        log.write_all(&[b'a' + round; 60]).unwrap();
    }

    assert_eq!(
        names(directory.path()),
        ["orbit.log", "orbit.log.1", "orbit.log.2"]
    );
    for name in names(directory.path()) {
        let size = fs::metadata(directory.path().join(name)).unwrap().len();
        assert!(size <= 100, "{size} bytes is over the limit");
    }
    // The newest lines are in the current file, and the oldest are gone.
    assert_eq!(
        fs::read(directory.path().join("orbit.log")).unwrap(),
        vec![b'l'; 60]
    );
    let all = log_text(directory.path());
    assert!(!all.contains('a'));
}

#[test]
fn a_restart_appends_to_the_current_file_and_counts_its_size() {
    let directory = tempfile::tempdir().unwrap();
    RotatingLog::new(directory.path(), 100, 3)
        .write_all(&[b'x'; 80])
        .unwrap();
    RotatingLog::new(directory.path(), 100, 3)
        .write_all(&[b'y'; 80])
        .unwrap();

    assert_eq!(
        fs::read(directory.path().join("orbit.log.1")).unwrap(),
        vec![b'x'; 80]
    );
    assert_eq!(
        fs::read(directory.path().join("orbit.log")).unwrap(),
        vec![b'y'; 80]
    );
}

#[test]
fn old_daily_files_are_removed_and_other_files_stay() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("orbit.2026-12-01.log"), "old").unwrap();
    fs::write(directory.path().join("orbit.log"), "current").unwrap();
    fs::write(directory.path().join("orbit.notes.log"), "mine").unwrap();

    remove_daily_logs(directory.path());

    assert_eq!(names(directory.path()), ["orbit.log", "orbit.notes.log"]);
}

const SECRETS: [&str; 7] = [
    "SENTINEL_ACCESS_TOKEN_1111",
    "SENTINEL_REFRESH_TOKEN_2222",
    "SENTINEL_AUTH_CODE_3333",
    "SENTINEL_EVENT_TITLE_4444",
    "SENTINEL_NOTE_BODY_5555",
    "SENTINEL_TODO_TEXT_6666",
    "SENTINEL_WINDOW_TITLE_7777",
];

/// A scripted session through the real code paths that log: the core with a provider that fails and
/// panics, notes and todos with secret text, a corrupt database file with a secret in
/// its name, and a failed activation. Nothing secret may reach the file.
#[test]
fn a_scripted_session_with_fake_secrets_leaves_none_in_the_log() {
    let directory = tempfile::tempdir().unwrap();
    let logs = directory.path().join("logs");
    fs::create_dir_all(&logs).unwrap();
    let subscriber = tracing_subscriber::registry().with(file_layer(&logs, MAX_FILE_BYTES));

    tracing::subscriber::with_default(subscriber, || {
        let provider = FakeProvider::new("apps");
        provider.set(Behavior::Fail);
        let (core, _events) = core_with(Db::open_in_memory().unwrap(), &provider);
        let _ = tauri::async_runtime::block_on(core.refresh(&ProviderId::from("apps")));
        provider.set(Behavior::Panic);
        let _ = tauri::async_runtime::block_on(core.refresh(&ProviderId::from("apps")));
        let _ = core.create_note(&format!("{} {}", SECRETS[4], SECRETS[0]));
        let _ = core.create_todo(SECRETS[5], None, None);
        let _ = tauri::async_runtime::block_on(
            core.activate(&crate::providers::PlanetId::from("apps:missing"), None),
        );

        // A broken database file whose name carries a secret; it is moved aside and logged.
        let broken = directory.path().join(format!("{}.db", SECRETS[1]));
        fs::write(&broken, vec![0xAB_u8; 3000]).unwrap();
        let _ = open_safely(&broken, 1, &OpenPolicy::default());

        // Own lines of the kinds the app writes, with no payload fields.
        tracing::warn!(window = "island", "a webview process failed");
        tracing::info!("safe mode off");
        tracing::error!(error = %"the provider failed", "a refresh failed");
    });

    let text = log_text(&logs);
    assert!(!text.is_empty(), "the session wrote no log at all");
    for secret in SECRETS {
        assert!(!text.contains(secret), "{secret} reached the log");
    }
}
