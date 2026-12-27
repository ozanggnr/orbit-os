//! IPC commands for Settings > Connections (UI-7a, ADR-0036): the user's own Google client.
//!
//! Main window only, in the capability file and again by label here. The client secret is write-only:
//! it enters through `google_client_save` and no command returns it. Nothing here logs an argument.

use std::sync::Arc;

use tauri::{Runtime, State, WebviewWindow};

use super::guard;
use super::types::{IpcError, IpcErrorCode};
use crate::feeds::service::FeedsService;
use crate::feeds::types::{FeedErrorKind, FeedResult, RemoveAllResult};
use crate::google::config::ConfigError;
use crate::google::console::ConsolePage;
use crate::google::state::{GoogleClientInfo, GoogleStatusSnapshot};
use crate::google::GoogleService;

type GoogleState<'a> = State<'a, Arc<GoogleService>>;

pub(super) fn config_error(error: ConfigError) -> IpcError {
    match error {
        ConfigError::InvalidClientId | ConfigError::InvalidSecret => IpcErrorCode::InvalidInput,
        ConfigError::NoSecureStorage | ConfigError::Store => IpcErrorCode::Storage,
    }
    .into()
}

/// The saved client for the form: the id and whether a secret exists. Never the secret.
#[tauri::command]
pub async fn google_client_info<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
) -> Result<GoogleClientInfo, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    Ok(google.client_info())
}

/// Saves the user's client id and secret and switches to them at once.
#[tauri::command]
pub async fn google_client_save<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
    client_id: String,
    client_secret: String,
) -> Result<GoogleStatusSnapshot, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    google
        .save_client(&client_id, &client_secret)
        .await
        .map_err(config_error)
}

/// Disconnects Google and deletes the saved client id and secret.
#[tauri::command]
pub async fn google_client_remove<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
) -> Result<GoogleStatusSnapshot, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    google.remove_client().await.map_err(config_error)
}

/// Opens one page of the Google Cloud Console from the setup guide. The page is named, never an address.
#[tauri::command]
pub async fn google_console_open<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
    page: ConsolePage,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    google
        .open_console_page(page)
        .map_err(|_| IpcErrorCode::ProviderFailed.into())
}

type FeedsState<'a> = State<'a, Arc<FeedsService>>;

fn feed_result(feeds: &FeedsService, outcome: Result<(), FeedErrorKind>) -> FeedResult {
    FeedResult {
        feeds: feeds.list(),
        error: outcome.err(),
    }
}

#[tauri::command]
pub async fn feeds_list<R: Runtime>(
    caller: WebviewWindow<R>,
    feeds: FeedsState<'_>,
) -> Result<FeedResult, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    Ok(feed_result(&feeds, Ok(())))
}

/// Adds a calendar feed. The address is stored in the credential store and never returned.
#[tauri::command]
pub async fn feed_add<R: Runtime>(
    caller: WebviewWindow<R>,
    feeds: FeedsState<'_>,
    name: String,
    url: String,
) -> Result<FeedResult, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    let outcome = feeds.add(&name, &url).await.map(|_| ());
    Ok(feed_result(&feeds, outcome))
}

#[tauri::command]
pub async fn feed_rename<R: Runtime>(
    caller: WebviewWindow<R>,
    feeds: FeedsState<'_>,
    id: String,
    name: String,
) -> Result<FeedResult, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    let outcome = feeds.rename(&id, &name);
    Ok(feed_result(&feeds, outcome))
}

#[tauri::command]
pub async fn feed_set_enabled<R: Runtime>(
    caller: WebviewWindow<R>,
    feeds: FeedsState<'_>,
    id: String,
    enabled: bool,
) -> Result<FeedResult, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    let outcome = feeds.set_enabled(&id, enabled).await;
    Ok(feed_result(&feeds, outcome))
}

#[tauri::command]
pub async fn feed_remove<R: Runtime>(
    caller: WebviewWindow<R>,
    feeds: FeedsState<'_>,
    id: String,
) -> Result<FeedResult, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    let outcome = feeds.remove(&id);
    Ok(feed_result(&feeds, outcome))
}

/// The inline "Retry" button: reads one feed again now.
#[tauri::command]
pub async fn feed_retry<R: Runtime>(
    caller: WebviewWindow<R>,
    feeds: FeedsState<'_>,
    id: String,
) -> Result<FeedResult, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    let outcome = feeds.retry(&id).await.map(|_| ());
    Ok(feed_result(&feeds, outcome))
}

/// Settings > Connections > "Remove all connections": signs out of Google, deletes the saved client, every
/// feed, and every Orbit OS entry of the credential store.
#[tauri::command]
pub async fn connections_remove_all<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
    feeds: FeedsState<'_>,
) -> Result<RemoveAllResult, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    let mut failed = usize::from(google.remove_client().await.is_err());
    failed += feeds.remove_all();
    failed += feeds.sweep_credentials();
    Ok(RemoveAllResult {
        failed: u32::try_from(failed).unwrap_or(u32::MAX),
    })
}
