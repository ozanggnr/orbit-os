//! IPC commands of the Tasks tab for Google Tasks (UI-7b, ADR-0037).
//!
//! The island window calls the list, create, update, complete and delete commands; the main window
//! alone turns "Allow editing tasks" on or off (it opens Google's consent screen). No command accepts
//! or returns a token, a secret, a code or a URL. Errors cross the boundary as the fixed `IpcError`
//! shapes, never as Google text.

use std::sync::Arc;

use tauri::{Runtime, State, WebviewWindow};

use super::guard;
use super::types::{IpcError, IpcErrorCode};
use crate::google::state::{GoogleStatusSnapshot, GoogleTaskList, GoogleTaskRow};
use crate::google::tasks_write::TaskOpError;
use crate::google::GoogleService;

type GoogleState<'a> = State<'a, Arc<GoogleService>>;

impl From<TaskOpError> for IpcError {
    fn from(error: TaskOpError) -> Self {
        let code = match error {
            TaskOpError::NotConnected | TaskOpError::NeedsReconnect => IpcErrorCode::NeedsAuth,
            TaskOpError::EditingOff | TaskOpError::NeedsScope => IpcErrorCode::NeedsScope,
            TaskOpError::NotFound => IpcErrorCode::NotFound,
            TaskOpError::RateLimited => IpcErrorCode::RateLimited,
            TaskOpError::Server => IpcErrorCode::ProviderFailed,
            TaskOpError::Network => IpcErrorCode::Timeout,
            TaskOpError::Invalid => IpcErrorCode::InvalidInput,
        };
        code.into()
    }
}

#[tauri::command]
pub async fn google_task_lists<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
) -> Result<Vec<GoogleTaskList>, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    Ok(google.task_lists().await?)
}

#[tauri::command]
pub async fn google_tasks_list<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
    list_id: String,
    show_completed: bool,
) -> Result<Vec<GoogleTaskRow>, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    Ok(google.tasks_in_list(&list_id, show_completed).await?)
}

#[tauri::command]
pub async fn google_task_create<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
    list_id: String,
    title: String,
    due: Option<String>,
    notes: Option<String>,
) -> Result<GoogleTaskRow, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    Ok(google
        .task_create(&list_id, &title, due.as_deref(), notes.as_deref())
        .await?)
}

#[tauri::command]
pub async fn google_task_update<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
    list_id: String,
    task_id: String,
    title: String,
    due: Option<String>,
) -> Result<GoogleTaskRow, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    Ok(google
        .task_update(&list_id, &task_id, &title, due.as_deref())
        .await?)
}

#[tauri::command]
pub async fn google_task_set_done<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
    list_id: String,
    task_id: String,
    done: bool,
) -> Result<GoogleTaskRow, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    Ok(google.task_set_done(&list_id, &task_id, done).await?)
}

#[tauri::command]
pub async fn google_task_delete<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
    list_id: String,
    task_id: String,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    Ok(google.task_delete(&list_id, &task_id).await?)
}

/// Turns "Allow editing tasks" on (asks Google for the Tasks write scope) or off (stops writes at once).
#[tauri::command]
pub async fn google_set_task_editing<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
    enabled: bool,
) -> Result<GoogleStatusSnapshot, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    google
        .set_task_editing(enabled)
        .await
        .map_err(|_| IpcErrorCode::ProviderFailed.into())
}
