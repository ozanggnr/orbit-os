//! The update flow (M11, ADR-0033): check about once a day, download, verify, then wait for a click on "Restart to
//! update". It runs in Rust only; the main window gets the status through `ipc::update_commands`. Nothing is
//! installed without that click. Rules live in `policy`, `manifest` and `health`; this file only connects them to
//! the updater plugin, the clock, and one small state file.
//!
//! Never logged: URLs, notes, titles. Only version numbers and outcomes.

use std::env;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};
use tauri_specta::Event;

use super::health::{step, HealthAction, HealthEvent, HealthState};
use super::manifest::verify_payload;
use super::policy::{
    evaluate_offer, is_allowed_download_url, is_allowed_manifest_url, is_check_due, Refusal,
};
use crate::core::Core;
use crate::ipc::events::UpdateStatusChanged;

/// Where the previous release page lives, for the notice after a blocked version.
pub const RELEASES_URL: &str = "https://github.com/ozanggnr/orbit-os/releases";
const STATE_FILE: &str = "update-state.json";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// How often the scheduler looks at the clock.
const TICK: Duration = Duration::from_secs(5);
/// After a failed check (offline) the next automatic try waits this long.
const RETRY_AFTER_FAILURE_MS: u64 = 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Downloading {
        version: String,
    },
    /// Downloaded and verified. Waiting for "Restart to update".
    Ready {
        version: String,
    },
    /// The network was not reachable. Shown quietly.
    Offline,
    /// The check or the download failed in another way, or the signature did not match.
    Failed,
    /// A newer version exists, but this install cannot update itself (a Linux .deb): it comes from the release page.
    ManualOnly {
        version: String,
    },
    /// The running version failed its health trial twice.
    Blocked {
        version: String,
        #[serde(rename = "previousUrl")]
        previous_url: Option<String>,
    },
}

/// Windows installs and Linux AppImages replace themselves. Any other Linux install (a .deb) is updated by hand.
fn can_update_itself(is_linux: bool, appimage: Option<&str>) -> bool {
    !is_linux || appimage.is_some_and(|path| !path.is_empty())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSnapshot {
    pub status: UpdateStatus,
    pub current_version: String,
    /// Unix milliseconds of the last finished check.
    pub last_checked_ms: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct BlockedNotice {
    version: String,
    previous: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Persisted {
    last_checked_ms: Option<u64>,
    health: HealthState,
    blocked_notice: Option<BlockedNotice>,
}

/// Nothing was downloaded, or the installer refused it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("there is no verified update to install")]
pub struct InstallError;

struct Staged {
    update: Update,
    bytes: Vec<u8>,
}

struct Inner {
    status: UpdateStatus,
    persisted: Persisted,
    staged: Option<Staged>,
    busy: bool,
    retry_after_ms: u64,
}

pub struct UpdateRuntime {
    app: AppHandle,
    file: PathBuf,
    current_version: String,
    inner: Mutex<Inner>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

fn read_persisted(file: &PathBuf) -> Persisted {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Write to a sibling file, then rename: a crash leaves the old state, never half of a new one.
fn write_persisted(file: &PathBuf, persisted: &Persisted) {
    let Ok(text) = serde_json::to_string(persisted) else {
        return;
    };
    let temporary = file.with_extension("json.tmp");
    if std::fs::write(&temporary, text).is_ok() && std::fs::rename(&temporary, file).is_err() {
        tracing::warn!("update state could not be saved");
        let _ = std::fs::remove_file(&temporary);
    }
}

impl UpdateRuntime {
    pub fn new(app: AppHandle, data_dir: &std::path::Path) -> Arc<Self> {
        let file = data_dir.join(STATE_FILE);
        let current_version = env!("CARGO_PKG_VERSION").to_owned();
        let persisted = read_persisted(&file);
        let status = match &persisted.blocked_notice {
            Some(notice) if notice.version == current_version => blocked_status(notice),
            _ => UpdateStatus::Idle,
        };
        Arc::new(Self {
            app,
            file,
            current_version,
            inner: Mutex::new(Inner {
                status,
                persisted,
                staged: None,
                busy: false,
                retry_after_ms: 0,
            }),
        })
    }

    pub fn snapshot(&self) -> UpdateSnapshot {
        let Ok(inner) = self.inner.lock() else {
            return UpdateSnapshot {
                status: UpdateStatus::Idle,
                current_version: self.current_version.clone(),
                last_checked_ms: None,
            };
        };
        UpdateSnapshot {
            status: inner.status.clone(),
            current_version: self.current_version.clone(),
            #[allow(clippy::cast_precision_loss)]
            last_checked_ms: inner.persisted.last_checked_ms.map(|ms| ms as f64),
        }
    }

    /// Feeds the health trial and saves the result.
    pub fn record(&self, event: &HealthEvent) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        let (health, actions) = step(inner.persisted.health.clone(), event, now_ms());
        // The tick comes every few seconds; write the file only when something changed.
        let mut is_changed = health != inner.persisted.health;
        inner.persisted.health = health;
        for action in actions {
            match action {
                HealthAction::TrialStarted { version } => {
                    tracing::info!(%version, "update health trial started");
                }
                HealthAction::Healthy { version } => {
                    tracing::info!(%version, "update marked healthy");
                }
                HealthAction::Blocked { version, previous } => {
                    tracing::warn!(%version, "update blocked after two failed runs");
                    let notice = BlockedNotice { version, previous };
                    inner.status = blocked_status(&notice);
                    inner.persisted.blocked_notice = Some(notice);
                    is_changed = true;
                }
            }
        }
        if is_changed {
            write_persisted(&self.file, &inner.persisted);
        }
        let status = inner.status.clone();
        drop(inner);
        if matches!(status, UpdateStatus::Blocked { .. }) {
            self.publish(status);
        }
    }

    fn publish(&self, status: UpdateStatus) {
        let snapshot = UpdateSnapshot {
            status,
            current_version: self.current_version.clone(),
            last_checked_ms: self.snapshot().last_checked_ms,
        };
        let _ = UpdateStatusChanged(snapshot).emit(&self.app);
    }

    fn set_status(&self, status: UpdateStatus) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.status = status.clone();
        }
        self.publish(status);
    }

    fn blocked_versions(&self) -> Vec<String> {
        self.inner
            .lock()
            .map(|inner| inner.persisted.health.blocked.clone())
            .unwrap_or_default()
    }

    fn is_enabled(&self) -> bool {
        self.app
            .try_state::<Arc<Core>>()
            .and_then(|core| core.settings().ok())
            .is_some_and(|snapshot| snapshot.values.update_checks)
    }

    /// The manifest address comes from the build configuration. It must still be HTTPS on `github.com`.
    fn endpoints_are_pinned(&self) -> bool {
        let configured = self
            .app
            .config()
            .plugins
            .0
            .get("updater")
            .and_then(|value| value.get("endpoints"))
            .and_then(|value| value.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|item| item.as_str())
                    .collect::<Vec<_>>()
            });
        configured.is_some_and(|list| {
            !list.is_empty() && list.iter().all(|url| is_allowed_manifest_url(url))
        })
    }

    fn pubkey(&self) -> Option<String> {
        self.app
            .config()
            .plugins
            .0
            .get("updater")
            .and_then(|value| value.get("pubkey"))
            .and_then(|value| value.as_str())
            .map(ToOwned::to_owned)
    }

    /// A check and, when a newer version is offered, its download. `manual` is the "Check now" button.
    pub async fn check(self: &Arc<Self>, manual: bool) {
        {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            let waiting = matches!(
                inner.status,
                UpdateStatus::Downloading { .. } | UpdateStatus::Ready { .. }
            );
            if inner.busy || waiting {
                return;
            }
            inner.busy = true;
        }
        self.set_status(UpdateStatus::Checking);
        let outcome = self.check_inner().await;
        let now = now_ms();
        if let Ok(mut inner) = self.inner.lock() {
            inner.busy = false;
            if outcome != UpdateStatus::Offline || manual {
                inner.persisted.last_checked_ms = Some(now);
            }
            inner.retry_after_ms = if outcome == UpdateStatus::Offline {
                now + RETRY_AFTER_FAILURE_MS
            } else {
                0
            };
            write_persisted(&self.file, &inner.persisted);
        }
        self.set_status(outcome);
    }

    async fn check_inner(&self) -> UpdateStatus {
        if !self.endpoints_are_pinned() {
            tracing::warn!("update refused: the configured endpoint is not on the allowed host");
            return UpdateStatus::Failed;
        }
        let builder = self.app.updater_builder().timeout(REQUEST_TIMEOUT);
        let Ok(updater) = builder.build() else {
            return UpdateStatus::Failed;
        };
        let update = match updater.check().await {
            Ok(Some(update)) => update,
            Ok(None) => return UpdateStatus::UpToDate,
            Err(tauri_plugin_updater::Error::Reqwest(_)) => return UpdateStatus::Offline,
            Err(_) => return UpdateStatus::Failed,
        };
        let version = match evaluate_offer(
            &self.current_version,
            &update.version,
            &self.blocked_versions(),
        ) {
            Ok(version) => version.to_string(),
            Err(Refusal::BadVersion) => return UpdateStatus::Failed,
            // Older, equal or blocked: nothing to offer. The owner sees "up to date".
            Err(_) => return UpdateStatus::UpToDate,
        };
        if !is_allowed_download_url(update.download_url.as_str()) {
            tracing::warn!("update refused: download host not allowed");
            return UpdateStatus::Failed;
        }
        if !can_update_itself(
            cfg!(target_os = "linux"),
            env::var("APPIMAGE").ok().as_deref(),
        ) {
            return UpdateStatus::ManualOnly { version };
        }
        self.set_status(UpdateStatus::Downloading {
            version: version.clone(),
        });
        self.download(update, version).await
    }

    async fn download(&self, update: Update, version: String) -> UpdateStatus {
        let bytes = match update.download(|_, _| {}, || {}).await {
            Ok(bytes) => bytes,
            Err(tauri_plugin_updater::Error::Reqwest(_)) => return UpdateStatus::Offline,
            Err(_) => return UpdateStatus::Failed,
        };
        // The plugin verified while downloading; verify again on the exact bytes that will be installed.
        let verified = self
            .pubkey()
            .is_some_and(|key| verify_payload(&key, &update.signature, &bytes).is_ok());
        if !verified {
            tracing::warn!("update refused: signature does not match");
            return UpdateStatus::Failed;
        }
        if let Ok(mut inner) = self.inner.lock() {
            inner.staged = Some(Staged { update, bytes });
        }
        tracing::info!(%version, "update downloaded and verified");
        UpdateStatus::Ready { version }
    }

    /// "Restart to update": installs the staged, verified bytes and restarts. Nothing else installs.
    pub fn install_and_restart(&self) -> Result<(), InstallError> {
        let staged = self
            .inner
            .lock()
            .map_err(|_| InstallError)?
            .staged
            .take()
            .ok_or(InstallError)?;
        // The installer replaces the program and the app restarts without a normal exit: say it was clean.
        self.record(&HealthEvent::CleanExit);
        staged
            .update
            .install(&staged.bytes)
            .map_err(|_| InstallError)?;
        self.app.restart();
    }

    /// Runs for the life of the app: health ticks, and an automatic check when one is due.
    pub fn spawn_scheduler(self: &Arc<Self>) {
        let runtime = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(TICK).await;
                runtime.record(&HealthEvent::Tick);
                if runtime.is_due() {
                    runtime.check(false).await;
                }
            }
        });
    }

    fn is_due(&self) -> bool {
        // A development build never contacts the release server by itself ("Check now" still works).
        if cfg!(debug_assertions) || !self.is_enabled() || is_switched_off_by_env() {
            return false;
        }
        let now = now_ms();
        self.inner.lock().is_ok_and(|inner| {
            now >= inner.retry_after_ms && is_check_due(inner.persisted.last_checked_ms, now)
        })
    }
}

/// `ORBIT_UPDATE_CHECK=off` stops the automatic check (measurements and offline setups). "Check now" still works.
fn is_switched_off_by_env() -> bool {
    std::env::var("ORBIT_UPDATE_CHECK").is_ok_and(|value| value.eq_ignore_ascii_case("off"))
}

fn blocked_status(notice: &BlockedNotice) -> UpdateStatus {
    UpdateStatus::Blocked {
        version: notice.version.clone(),
        previous_url: notice
            .previous
            .as_ref()
            .map(|previous| format!("{RELEASES_URL}/tag/v{previous}")),
    }
}

impl UpdateRuntime {
    /// Opens the releases page (for the previous version) in the default browser.
    pub fn open_releases_page(&self) -> bool {
        #[cfg(windows)]
        let opened = {
            use crate::platform::windows::Explorer;
            use crate::platform::Opener;
            Explorer.open_https_url(RELEASES_URL).is_ok()
        };
        #[cfg(not(windows))]
        let opened = false;
        opened
    }
}

#[cfg(test)]
mod tests {
    use super::can_update_itself;

    #[test]
    fn only_a_linux_install_without_an_appimage_updates_by_hand() {
        assert!(can_update_itself(false, None), "Windows");
        assert!(
            can_update_itself(true, Some("/home/me/Orbit-OS.AppImage")),
            "AppImage"
        );
        assert!(!can_update_itself(true, None), ".deb");
        assert!(!can_update_itself(true, Some("")), "empty variable");
    }
}
